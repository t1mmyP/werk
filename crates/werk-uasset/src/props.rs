//! Tagged properties: the `Name/Type/Size/Value` list at the start of every
//! object's serialized data, ended by a property named `None`.
//!
//! Two tag formats exist:
//! - before UE 5.4 (`UE5 < PROPERTY_TAG_COMPLETE_TYPE_NAME`): `Type` is a single
//!   name, followed by type-specific extras (struct name, inner type, …);
//! - since UE 5.4: the full type is a tree of names (`FPropertyTypeName`),
//!   followed by a flag byte.
//!
//! Every tag carries the byte size of its value, so values we cannot decode
//! are kept as [`Value::Raw`] and the next tag is still found.

use crate::objects::{Names, Resolver};
use crate::package::{ue5, Summary};
use crate::reader::Reader;
use crate::{Error, Result};

/// A property type such as `ArrayProperty(StructProperty(LinearColor))`.
#[derive(Debug, Clone, PartialEq)]
pub struct TypeName {
    pub name: String,
    pub params: Vec<TypeName>,
}

impl TypeName {
    fn simple(name: String) -> Self {
        Self { name, params: Vec::new() }
    }

    fn param(&self, i: usize) -> Option<&TypeName> {
        self.params.get(i)
    }

    /// Struct name of a `StructProperty`, enum name of an enum property.
    fn param_name(&self) -> &str {
        self.params.first().map_or("", |p| p.name.as_str())
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    UInt(u64),
    Float(f64),
    Str(String),
    Name(String),
    /// Object path, `None` for a null reference.
    Object(Option<String>),
    /// A struct written with the engine's native serializer, already formatted.
    Native(String),
    Struct(Vec<Property>),
    Array(Vec<Value>),
    Map(Vec<(Value, Value)>),
    /// A material graph link (`FExpressionInput`), or a material output that
    /// is not connected but may use a constant (`FMaterialInput<T>`).
    Input(Input),
    /// Could not be decoded: length and a hash of the bytes, to still detect changes.
    Raw { len: usize, hash: u64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Input {
    /// Path of the source expression; `None` when not connected.
    pub expression: Option<String>,
    pub output: i32,
    /// Selected channels (`RGB`, `R`, …); empty for the whole output.
    pub mask: String,
    /// Constant used when not connected, if enabled.
    pub constant: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Property {
    pub name: String,
    /// Index into a fixed-size C array property (`int32 Foo[4]`), usually 0.
    pub index: i32,
    pub value: Value,
}

/// Everything value decoding needs to resolve names and object references.
pub(crate) struct Ctx<'a> {
    pub names: &'a Names,
    pub res: &'a Resolver<'a>,
    pub soft_paths: &'a [String],
    pub ue5: i32,
}

impl Ctx<'_> {
    fn complete_type_names(&self) -> bool {
        self.ue5 >= ue5::PROPERTY_TAG_COMPLETE_TYPE_NAME
    }
}

// EPropertyTagFlags (UE 5.4+)
const HAS_ARRAY_INDEX: u8 = 0x01;
const HAS_PROPERTY_GUID: u8 = 0x02;
const HAS_PROPERTY_EXTENSIONS: u8 = 0x04;
const HAS_BINARY_OR_NATIVE_SERIALIZE: u8 = 0x08;
const BOOL_TRUE: u8 = 0x10;
const SKIPPED_SERIALIZE: u8 = 0x20;

// EPropertyTagExtension / EClassSerializationControlExtension
const OVERRIDABLE_INFORMATION: u8 = 0x02;

struct Tag {
    name: String,
    ty: TypeName,
    size: usize,
    index: i32,
    /// Value of a bool property (stored in the tag, not the value).
    bool_val: bool,
    /// The struct value uses the struct's native serializer.
    native: bool,
    skipped: bool,
}

/// Classes whose objects are written entirely by native code, without tagged
/// properties. Failing to read them is expected and not worth a warning.
pub(crate) fn fully_native(class: &str) -> bool {
    class.starts_with("RigVM") || class == "RigHierarchy"
}

/// Reads the tagged properties of an object of class `class`, skipping native
/// data some classes write before them.
pub(crate) fn read_object_of_class(r: &mut Reader, class: &str, ctx: &Ctx) -> Result<Vec<Property>> {
    if class.ends_with("ImportData") {
        // UAssetImportData::Serialize writes its source files as JSON first.
        r.fstring()?;
    }
    read_object(r, ctx)
}

/// Reads the tagged property list of one object (starting at its serial offset).
pub(crate) fn read_object(r: &mut Reader, ctx: &Ctx) -> Result<Vec<Property>> {
    if ctx.ue5 >= ue5::PROPERTY_TAG_EXTENSION_AND_OVERRIDABLE_SERIALIZATION {
        // EClassSerializationControlExtension
        if r.bytes(1)?[0] & OVERRIDABLE_INFORMATION != 0 {
            r.skip(1)?; // EOverriddenPropertyOperation
        }
    }
    read_list(r, ctx)
}

/// Reads tags until `None`.
fn read_list(r: &mut Reader, ctx: &Ctx) -> Result<Vec<Property>> {
    let mut out = Vec::new();
    loop {
        let Some(tag) = read_tag(r, ctx)? else { return Ok(out) };
        let bytes = r.bytes(tag.size)?;
        let value = if tag.ty.name == "BoolProperty" {
            Value::Bool(tag.bool_val)
        } else if tag.skipped {
            continue;
        } else {
            decode_bounded(bytes, |r| read_value(r, ctx, &tag.ty, tag.native))
        };
        out.push(Property { name: tag.name, index: tag.index, value });
        if out.len() > 100_000 {
            return Err(Error::Malformed("too many properties".into()));
        }
    }
}

/// Decodes a value that must use exactly `bytes`; anything else becomes [`Value::Raw`].
fn decode_bounded(bytes: &[u8], f: impl FnOnce(&mut Reader) -> Result<Value>) -> Value {
    let mut r = Reader::new(bytes);
    match f(&mut r) {
        Ok(v) if r.remaining() == 0 => v,
        _ => raw(bytes),
    }
}

fn raw(bytes: &[u8]) -> Value {
    // FNV-1a: stable across runs, good enough to tell "same" from "different".
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash = (hash ^ b as u64).wrapping_mul(0x100000001b3);
    }
    Value::Raw { len: bytes.len(), hash }
}

fn read_tag(r: &mut Reader, ctx: &Ctx) -> Result<Option<Tag>> {
    let name = ctx.names.read_fname(r)?;
    if name == "None" {
        return Ok(None);
    }
    if ctx.complete_type_names() {
        let ty = read_type_name(r, ctx, 0)?;
        let size = r.count(1).or_else(|_| Err(Error::Malformed(format!("bad size for {name}"))))?;
        let flags = r.bytes(1)?[0];
        let index = if flags & HAS_ARRAY_INDEX != 0 { r.i32()? } else { 0 };
        if flags & HAS_PROPERTY_GUID != 0 {
            r.guid()?;
        }
        if flags & HAS_PROPERTY_EXTENSIONS != 0 {
            skip_tag_extensions(r)?;
        }
        Ok(Some(Tag {
            name,
            ty,
            size,
            index,
            bool_val: flags & BOOL_TRUE != 0,
            native: flags & HAS_BINARY_OR_NATIVE_SERIALIZE != 0,
            skipped: flags & SKIPPED_SERIALIZE != 0,
        }))
    } else {
        let ty_name = ctx.names.read_fname(r)?;
        let size = r.count(1).or_else(|_| Err(Error::Malformed(format!("bad size for {name}"))))?;
        let index = r.i32()?;
        let mut ty = TypeName::simple(ty_name);
        let mut bool_val = false;
        match ty.name.as_str() {
            "StructProperty" => {
                ty.params.push(TypeName::simple(ctx.names.read_fname(r)?));
                r.guid()?; // StructGuid
            }
            "BoolProperty" => bool_val = r.bytes(1)?[0] != 0,
            "ByteProperty" | "EnumProperty" => ty.params.push(TypeName::simple(ctx.names.read_fname(r)?)),
            "ArrayProperty" | "SetProperty" | "OptionalProperty" => {
                ty.params.push(TypeName::simple(ctx.names.read_fname(r)?))
            }
            "MapProperty" => {
                ty.params.push(TypeName::simple(ctx.names.read_fname(r)?));
                ty.params.push(TypeName::simple(ctx.names.read_fname(r)?));
            }
            _ => {}
        }
        if r.bytes(1)?[0] != 0 {
            r.guid()?; // PropertyGuid
        }
        if ctx.ue5 >= ue5::PROPERTY_TAG_EXTENSION_AND_OVERRIDABLE_SERIALIZATION {
            skip_tag_extensions(r)?;
        }
        // Before 5.4 a struct is native exactly when its type is one of the
        // engine's natively serialized structs.
        let native = ty.name == "StructProperty" && native_struct(ty.param_name());
        Ok(Some(Tag { name, ty, size, index, bool_val, native, skipped: false }))
    }
}

fn skip_tag_extensions(r: &mut Reader) -> Result<()> {
    if r.bytes(1)?[0] & OVERRIDABLE_INFORMATION != 0 {
        r.skip(1)?; // EOverriddenPropertyOperation
        r.skip(4)?; // bExperimentalOverridableLogic (bool as uint32)
    }
    Ok(())
}

/// `FPropertyTypeName`: a pre-order list of `(Name, InnerCount)` nodes.
fn read_type_name(r: &mut Reader, ctx: &Ctx, depth: usize) -> Result<TypeName> {
    if depth > 16 {
        return Err(Error::Malformed("property type nested too deeply".into()));
    }
    let name = ctx.names.read_fname(r)?;
    let n = r.count(12)?;
    let mut params = Vec::with_capacity(n);
    for _ in 0..n {
        params.push(read_type_name(r, ctx, depth + 1)?);
    }
    Ok(TypeName { name, params })
}

/// Structs the engine always writes with a native serializer. Before 5.4 the tag
/// does not say so, so we need the list; since 5.4 it only matters for struct
/// elements inside containers.
fn native_struct(name: &str) -> bool {
    matches!(
        name,
        "Vector" | "Vector3f" | "Vector3d" | "Vector2D" | "Vector2f" | "Vector4" | "Vector4f" | "Vector4d"
            | "IntPoint" | "IntVector" | "IntVector4" | "Int32Point" | "LinearColor" | "Color" | "Rotator"
            | "Rotator3f" | "Rotator3d" | "Quat" | "Quat4f" | "Quat4d" | "Guid" | "Box" | "Box2D" | "Box2f"
            | "Plane" | "Matrix" | "DateTime" | "Timespan" | "FrameNumber" | "SoftObjectPath"
            | "SoftClassPath" | "TopLevelAssetPath" | "PerPlatformFloat" | "PerPlatformInt"
            | "PerPlatformBool" | "PerQualityLevelInt" | "PerQualityLevelFloat" | "GameplayTagContainer"
            | "UniqueNetIdRepl" | "NavAgentSelector" | "FontData" | "RichCurveKey" | "Vector_NetQuantize"
            | "Vector_NetQuantize10" | "Vector_NetQuantize100" | "Vector_NetQuantizeNormal" | "ColorMaterialInput"
            | "ScalarMaterialInput" | "VectorMaterialInput" | "Vector2MaterialInput" | "ExpressionInput"
            | "ShadingModelMaterialInput" | "MaterialAttributesInput" | "SubstrateMaterialInput"
    )
}

fn read_value(r: &mut Reader, ctx: &Ctx, ty: &TypeName, native: bool) -> Result<Value> {
    Ok(match ty.name.as_str() {
        "BoolProperty" => Value::Bool(r.bytes(1)?[0] != 0),
        "Int8Property" => Value::Int(r.bytes(1)?[0] as i8 as i64),
        "Int16Property" => Value::Int(r.u16()? as i16 as i64),
        "IntProperty" => Value::Int(r.i32()? as i64),
        "Int64Property" => Value::Int(r.i64()?),
        "UInt16Property" => Value::UInt(r.u16()? as u64),
        "UInt32Property" => Value::UInt(r.u32()? as u64),
        "UInt64Property" => Value::UInt(r.i64()? as u64),
        "FloatProperty" => Value::Float(f32_from(r)? as f64),
        "DoubleProperty" => Value::Float(f64::from_bits(r.i64()? as u64)),
        "StrProperty" => Value::Str(r.fstring()?),
        "NameProperty" => Value::Name(ctx.names.read_fname(r)?),
        "TextProperty" => Value::Str(read_text(r)?),
        "ByteProperty" => {
            // Plain byte, or an enum stored by name.
            if r.remaining() == 1 || ty.param_name().is_empty() || ty.param_name() == "None" {
                Value::UInt(r.bytes(1)?[0] as u64)
            } else {
                Value::Name(ctx.names.read_fname(r)?)
            }
        }
        "EnumProperty" => Value::Name(ctx.names.read_fname(r)?),
        "ObjectProperty" | "ClassProperty" | "WeakObjectProperty" | "InterfaceProperty" => {
            let v = object(r, ctx)?;
            if ty.name == "InterfaceProperty" && r.remaining() >= 4 {
                r.i32()?; // interface pointer (always null on disk)
            }
            v
        }
        "LazyObjectProperty" => Value::Native(format!("Guid {}", guid(r)?)),
        "SoftObjectProperty" | "SoftClassProperty" => Value::Object(soft_path(r, ctx)?),
        "StructProperty" => read_struct(r, ctx, ty.param_name(), native)?,
        "ArrayProperty" => {
            let inner = ty.param(0).ok_or_else(|| Error::Malformed("array without inner type".into()))?;
            Value::Array(read_elements(r, ctx, inner)?)
        }
        "SetProperty" => {
            let inner = ty.param(0).ok_or_else(|| Error::Malformed("set without inner type".into()))?;
            let removed = r.count(1)?;
            for _ in 0..removed {
                read_item(r, ctx, inner)?;
            }
            Value::Array(read_elements(r, ctx, inner)?)
        }
        "MapProperty" => {
            let (k, v) = match (ty.param(0), ty.param(1)) {
                (Some(k), Some(v)) => (k, v),
                _ => return Err(Error::Malformed("map without key/value type".into())),
            };
            let removed = r.count(1)?;
            for _ in 0..removed {
                read_item(r, ctx, k)?;
            }
            let n = r.count(1)?;
            let mut out = Vec::with_capacity(n);
            for _ in 0..n {
                out.push((read_item(r, ctx, k)?, read_item(r, ctx, v)?));
            }
            Value::Map(out)
        }
        "OptionalProperty" => {
            let inner = ty.param(0).ok_or_else(|| Error::Malformed("optional without inner type".into()))?;
            if r.bool32()? {
                read_item(r, ctx, inner)?
            } else {
                Value::Native("unset".into())
            }
        }
        other => return Err(Error::Unsupported(format!("property type {other}"))),
    })
}

/// Container elements: no tags, except one shared tag before struct arrays
/// in the pre-5.4 format.
fn read_elements(r: &mut Reader, ctx: &Ctx, inner: &TypeName) -> Result<Vec<Value>> {
    let n = r.count(1)?;
    let mut inner = inner.clone();
    if inner.name == "StructProperty" && !ctx.complete_type_names() && n > 0 {
        // Pre-5.4 struct arrays repeat a full tag naming the struct.
        let tag = read_tag(r, ctx)?.ok_or_else(|| Error::Malformed("missing inner struct tag".into()))?;
        inner = tag.ty;
    }
    let mut out = Vec::with_capacity(n);
    for _ in 0..n {
        out.push(read_item(r, ctx, &inner)?);
    }
    Ok(out)
}

/// One untagged value inside a container.
fn read_item(r: &mut Reader, ctx: &Ctx, ty: &TypeName) -> Result<Value> {
    match ty.name.as_str() {
        "StructProperty" => {
            let name = ty.param_name();
            read_struct(r, ctx, name, native_struct(name))
        }
        // Inside containers, bools take one byte and enums are names.
        "BoolProperty" => Ok(Value::Bool(r.bytes(1)?[0] != 0)),
        "ByteProperty" if !ty.param_name().is_empty() && ty.param_name() != "None" => {
            Ok(Value::Name(ctx.names.read_fname(r)?))
        }
        _ => read_value(r, ctx, ty, false),
    }
}

fn read_struct(r: &mut Reader, ctx: &Ctx, name: &str, native: bool) -> Result<Value> {
    if !native {
        return Ok(Value::Struct(read_list(r, ctx)?));
    }
    // Large-world-coordinate types are doubles since UE5, but some properties
    // still declare float variants; a too-small value cannot hold doubles.
    let doubles = |n: usize| ctx.ue5 >= 1004 && r.remaining() >= n * 8;
    let lwc2 = doubles(2);
    let lwc3 = doubles(3);
    let lwc4 = doubles(4);
    Ok(Value::Native(match name {
        "Vector" | "Vector3d" if lwc3 => vec_d(r, &["X", "Y", "Z"])?,
        "Vector" | "Vector3f" => vec_f(r, &["X", "Y", "Z"])?,
        "Vector3d" => vec_d(r, &["X", "Y", "Z"])?,
        "Vector2D" if lwc2 => vec_d(r, &["X", "Y"])?,
        "Vector2D" | "Vector2f" => vec_f(r, &["X", "Y"])?,
        "Vector4" | "Vector4d" if lwc4 || name == "Vector4d" => vec_d(r, &["X", "Y", "Z", "W"])?,
        "Vector4" | "Vector4f" => vec_f(r, &["X", "Y", "Z", "W"])?,
        "Rotator" | "Rotator3d" if lwc3 || name == "Rotator3d" => vec_d(r, &["Pitch", "Yaw", "Roll"])?,
        "Rotator" | "Rotator3f" => vec_f(r, &["Pitch", "Yaw", "Roll"])?,
        "Quat" | "Quat4d" if lwc4 || name == "Quat4d" => vec_d(r, &["X", "Y", "Z", "W"])?,
        "Quat" | "Quat4f" => vec_f(r, &["X", "Y", "Z", "W"])?,
        "LinearColor" => vec_f(r, &["R", "G", "B", "A"])?,
        "Color" => {
            let b = r.bytes(4)?; // stored as B, G, R, A
            format!("(R={},G={},B={},A={})", b[2], b[1], b[0], b[3])
        }
        "IntPoint" | "Int32Point" => format!("(X={},Y={})", r.i32()?, r.i32()?),
        "IntVector" => format!("(X={},Y={},Z={})", r.i32()?, r.i32()?, r.i32()?),
        "Guid" => guid(r)?,
        "FrameNumber" => r.i32()?.to_string(),
        "DateTime" | "Timespan" => r.i64()?.to_string(),
        "SoftObjectPath" | "SoftClassPath" => soft_path(r, ctx)?.unwrap_or_else(|| "None".into()),
        "ExpressionInput" | "ColorMaterialInput" | "ScalarMaterialInput" | "VectorMaterialInput"
        | "Vector2MaterialInput" | "ShadingModelMaterialInput" | "MaterialAttributesInput"
        | "SubstrateMaterialInput" => return Ok(Value::Input(expression_input(r, ctx)?)),
        "TopLevelAssetPath" => {
            let pkg = ctx.names.read_fname(r)?;
            let asset = ctx.names.read_fname(r)?;
            asset_path(&pkg, &asset, "")
        }
        // Unknown native layout: let the caller keep it as raw bytes.
        _ => return Err(Error::Unsupported(format!("native struct {name}"))),
    }))
}

/// `FExpressionInput` (a material graph link) and `FMaterialInput<T>`, which adds
/// a constant used when nothing is connected:
/// `Expression: i32, OutputIndex: i32, InputName: FName, Mask, MaskR, MaskG, MaskB, MaskA: i32`
/// `[UseConstant: bool32, Constant: T]`.
/// Shown as `<source expression> #<output>` or `Constant <value>` / `None`.
fn expression_input(r: &mut Reader, ctx: &Ctx) -> Result<Input> {
    let expression = r.i32()?;
    let output = r.i32()?;
    ctx.names.read_fname(r)?; // InputName (editor display only)
    let mask = [r.i32()?, r.i32()?, r.i32()?, r.i32()?, r.i32()?];
    let constant = if r.remaining() >= 4 {
        let use_constant = r.bool32()?;
        let value = match r.remaining() {
            16 => vec_f(r, &["R", "G", "B", "A"])?,
            12 => vec_f(r, &["X", "Y", "Z"])?,
            8 => vec_f(r, &["X", "Y"])?,
            4 => fmt_f(f32_from(r)? as f64),
            0 => String::new(),
            n => return Err(Error::Unsupported(format!("material input constant of {n} bytes"))),
        };
        use_constant.then_some(value)
    } else {
        None
    };
    let mask = if mask[0] != 0 {
        ["R", "G", "B", "A"].iter().zip(&mask[1..]).filter(|(_, &m)| m != 0).map(|(c, _)| *c).collect()
    } else {
        String::new()
    };
    Ok(Input { expression: (expression != 0).then(|| ctx.res.path(expression)), output, mask, constant })
}

fn display_input(i: &Input) -> String {
    match (&i.expression, &i.constant) {
        (Some(e), _) => {
            let mut s = e.clone();
            if i.output != 0 {
                s.push_str(&format!(" #{}", i.output));
            }
            if !i.mask.is_empty() {
                s.push_str(&format!(" .{}", i.mask));
            }
            s
        }
        (None, Some(c)) => format!("Constant {c}"),
        (None, None) => "None".into(),
    }
}

fn f32_from(r: &mut Reader) -> Result<f32> {
    Ok(f32::from_bits(r.u32()?))
}

fn vec_f(r: &mut Reader, axes: &[&str]) -> Result<String> {
    let parts: Result<Vec<String>> = axes.iter().map(|a| Ok(format!("{a}={}", fmt_f(f32_from(r)? as f64)))).collect();
    Ok(format!("({})", parts?.join(",")))
}

fn vec_d(r: &mut Reader, axes: &[&str]) -> Result<String> {
    let parts: Result<Vec<String>> =
        axes.iter().map(|a| Ok(format!("{a}={}", fmt_f(f64::from_bits(r.i64()? as u64))))).collect();
    Ok(format!("({})", parts?.join(",")))
}

/// Short float formatting: `0.65` instead of `0.6499999761581421`.
pub(crate) fn fmt_f(v: f64) -> String {
    let s = format!("{:.6}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" { "0".into() } else { s.to_string() }
}

fn guid(r: &mut Reader) -> Result<String> {
    let g = r.guid()?;
    let w = |i: usize| u32::from_le_bytes([g[i], g[i + 1], g[i + 2], g[i + 3]]);
    Ok(format!("{:08X}{:08X}{:08X}{:08X}", w(0), w(4), w(8), w(12)))
}

fn object(r: &mut Reader, ctx: &Ctx) -> Result<Value> {
    let index = r.i32()?;
    Ok(Value::Object((index != 0).then(|| ctx.res.path(index))))
}

/// `FSoftObjectPath`: an index into the package's list (UE5 1008+), or inline.
fn soft_path(r: &mut Reader, ctx: &Ctx) -> Result<Option<String>> {
    if !ctx.soft_paths.is_empty() && r.remaining() == 4 {
        let i = r.i32()?;
        return Ok(ctx.soft_paths.get(i as usize).cloned().filter(|p| !p.is_empty()));
    }
    let path = read_soft_path_inline(r, ctx)?;
    Ok((!path.is_empty()).then_some(path))
}

pub(crate) fn read_soft_path_inline(r: &mut Reader, ctx: &Ctx) -> Result<String> {
    if ctx.ue5 >= ue5::FSOFTOBJECTPATH_REMOVE_ASSET_PATH_FNAMES {
        let pkg = ctx.names.read_fname(r)?;
        let asset = ctx.names.read_fname(r)?;
        let sub = r.fstring()?;
        Ok(asset_path(&pkg, &asset, &sub))
    } else {
        let path = ctx.names.read_fname(r)?;
        let sub = r.fstring()?;
        Ok(if path == "None" { String::new() } else if sub.is_empty() { path } else { format!("{path}:{sub}") })
    }
}

fn asset_path(pkg: &str, asset: &str, sub: &str) -> String {
    if pkg == "None" || pkg.is_empty() {
        return String::new();
    }
    let mut s = pkg.to_string();
    if asset != "None" && !asset.is_empty() {
        s.push('.');
        s.push_str(asset);
    }
    if !sub.is_empty() {
        s.push(':');
        s.push_str(sub);
    }
    s
}

pub(crate) fn read_text_pub(r: &mut Reader) -> Result<String> {
    read_text(r)
}

/// `FText`: only the common forms are decoded (plain localized string, culture
/// invariant string); others fail and end up as raw bytes.
fn read_text(r: &mut Reader) -> Result<String> {
    read_text_depth(r, 0)
}

/// `FText` with its history (`ETextHistoryType`). The display form is the
/// source string, or for formatted texts the pattern with its arguments.
fn read_text_depth(r: &mut Reader, depth: usize) -> Result<String> {
    if depth > 8 {
        return Err(Error::Malformed("text nested too deeply".into()));
    }
    r.u32()?; // flags
    let history = r.bytes(1)?[0] as i8;
    match history {
        -1 => {
            // None: optionally a culture-invariant string.
            if r.bool32()? { r.fstring() } else { Ok(String::new()) }
        }
        0 => {
            // Base: namespace, key, source string.
            r.fstring()?;
            r.fstring()?;
            r.fstring()
        }
        1 => {
            // NamedFormat: pattern + map of name -> argument.
            let pattern = read_text_depth(r, depth + 1)?;
            let n = r.count(5)?;
            let mut args = Vec::with_capacity(n);
            for _ in 0..n {
                let key = r.fstring()?;
                args.push(format!("{key}={}", format_arg(r, depth)?));
            }
            Ok(with_args(pattern, args))
        }
        2 => {
            // OrderedFormat: pattern + list of arguments.
            let pattern = read_text_depth(r, depth + 1)?;
            let n = r.count(1)?;
            let args: Result<Vec<String>> = (0..n).map(|_| format_arg(r, depth)).collect();
            Ok(with_args(pattern, args?))
        }
        3 => {
            // ArgumentFormat: pattern + list of (name, argument).
            let pattern = read_text_depth(r, depth + 1)?;
            let n = r.count(5)?;
            let mut args = Vec::with_capacity(n);
            for _ in 0..n {
                let key = r.fstring()?;
                args.push(format!("{key}={}", format_arg(r, depth)?));
            }
            Ok(with_args(pattern, args))
        }
        4 | 5 | 6 => {
            // AsNumber, AsPercent, AsCurrency
            let currency = if history == 6 { r.fstring()? } else { String::new() };
            let value = format_arg(r, depth)?;
            if r.bool32()? {
                // FNumberFormattingOptions
                r.skip(4 + 4 + 1 + 4 * 4)?;
            }
            r.fstring()?; // target culture
            Ok(match history {
                5 => format!("{value}%"),
                6 => format!("{value} {currency}"),
                _ => value,
            })
        }
        10 => {
            // Transform (to lower/upper): source text + transform type.
            let source = read_text_depth(r, depth + 1)?;
            r.bytes(1)?;
            Ok(source)
        }
        11 => {
            // StringTableEntry: table id (FName) + key; shown as the key.
            r.skip(8)?;
            r.fstring()
        }
        _ => Err(Error::Unsupported(format!("text history {history}"))),
    }
}

/// `FFormatArgumentValue`: type byte + value.
fn format_arg(r: &mut Reader, depth: usize) -> Result<String> {
    Ok(match r.bytes(1)?[0] {
        0 => r.i64()?.to_string(),
        1 => (r.i64()? as u64).to_string(),
        2 => fmt_f(f32_from(r)? as f64),
        3 => fmt_f(f64::from_bits(r.i64()? as u64)),
        4 => read_text_depth(r, depth + 1)?,
        5 => format!("gender {}", r.bytes(1)?[0]),
        t => return Err(Error::Unsupported(format!("format argument type {t}"))),
    })
}

fn with_args(pattern: String, args: Vec<String>) -> String {
    if args.is_empty() { pattern } else { format!("{pattern} ({})", args.join(", ")) }
}

/// Reads the package's soft object path list (UE5 1008+).
pub(crate) fn read_soft_paths(data: &[u8], s: &Summary, names: &Names) -> Result<Vec<String>> {
    if s.soft_paths_count == 0 || s.soft_paths_offset <= 0 {
        return Ok(Vec::new());
    }
    let mut r = Reader::at(data, s.soft_paths_offset as i64)?;
    let dummy_res = Resolver { imports: &[], exports: &[] };
    let ctx = Ctx { names, res: &dummy_res, soft_paths: &[], ue5: s.ue5 };
    let mut out = Vec::with_capacity(s.soft_paths_count.min(r.remaining() / 20));
    for _ in 0..s.soft_paths_count {
        out.push(read_soft_path_inline(&mut r, &ctx)?);
    }
    Ok(out)
}

/// Flattens properties into `(path, display value)` pairs for diffing and display:
/// `ScalarParameterValues[0].ParameterValue = 0.65`.
pub(crate) fn flatten(props: &[Property], prefix: &str, out: &mut Vec<(String, String)>) {
    for p in props {
        let mut key = if prefix.is_empty() { p.name.clone() } else { format!("{prefix}.{}", p.name) };
        if p.index != 0 {
            key.push_str(&format!("[{}]", p.index));
        }
        flatten_value(&p.value, key, out);
    }
}

fn flatten_value(v: &Value, key: String, out: &mut Vec<(String, String)>) {
    match v {
        Value::Struct(fields) if !fields.is_empty() => flatten(fields, &key, out),
        Value::Struct(_) => out.push((key, "()".into())),
        Value::Array(items) => {
            out.push((format!("{key}.Num"), items.len().to_string()));
            for (i, item) in items.iter().enumerate() {
                flatten_value(item, format!("{key}[{i}]"), out);
            }
        }
        Value::Map(pairs) => {
            out.push((format!("{key}.Num"), pairs.len().to_string()));
            for (k, v) in pairs {
                flatten_value(v, format!("{key}[{}]", display(k)), out);
            }
        }
        other => out.push((key, display(other))),
    }
}

/// Display form of a scalar value.
pub(crate) fn display(v: &Value) -> String {
    match v {
        Value::Bool(b) => b.to_string(),
        Value::Int(i) => i.to_string(),
        Value::UInt(u) => u.to_string(),
        Value::Float(f) => fmt_f(*f),
        Value::Str(s) => format!("\"{s}\""),
        Value::Name(n) => n.clone(),
        Value::Object(o) => o.clone().unwrap_or_else(|| "None".into()),
        Value::Native(s) => s.clone(),
        Value::Input(i) => display_input(i),
        Value::Struct(_) | Value::Array(_) | Value::Map(_) => {
            let mut flat = Vec::new();
            flatten_value(v, String::new(), &mut flat);
            format!("{{{}}}", flat.iter().map(|(k, v)| format!("{k}={v}")).collect::<Vec<_>>().join(", "))
        }
        Value::Raw { len, hash } => format!("<{len} bytes #{:06x}>", hash & 0xff_ffff),
    }
}
