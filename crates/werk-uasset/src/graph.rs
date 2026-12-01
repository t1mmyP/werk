//! Node graphs for the viewer — material graphs (materials, material
//! functions) and Blueprint graphs — and their before/after comparison.
//!
//! Everything comes from tagged properties: each `MaterialExpression*` object
//! has its editor position and values, and its inputs are `FExpressionInput`
//! structs pointing at the source expression. The material's outputs
//! (BaseColor, Roughness, …) live in `MaterialEditorOnlyData` and form the
//! result node. Inputs left at their default are not saved, so for common
//! expressions the known input names fill in the unconnected pins.

use std::collections::{BTreeMap, BTreeSet};

use serde::Serialize;

use crate::diff::{ChangeStatus, PropertyChange};
use crate::pins::RawPin;
use crate::props::{display, Input, Property, Value};
use crate::{AssetInfo, Object};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum NodeKind {
    Expression,
    /// The material's output node.
    Result,
    Comment,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pin {
    /// Unique among the node's inputs (or outputs); links refer to it.
    pub id: String,
    /// Label; empty for unlabeled pins (exec pins, single outputs).
    pub name: String,
    /// Default/constant shown when nothing is connected.
    pub value: Option<String>,
    /// Pin type for coloring: `exec`, `bool`, `real`, `struct:Vector`, …
    pub kind: Option<String>,
}

impl Pin {
    fn plain(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self { id: id.into(), name: name.into(), value: None, kind: None }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Node {
    /// Stable identity across versions: the expression GUID, else the object path.
    pub id: String,
    pub path: String,
    pub class: String,
    pub kind: NodeKind,
    pub title: String,
    pub subtitle: Option<String>,
    /// Blueprint nodes the editor draws without a header: the symbol in
    /// their body (`+`, `<`, `AND`, …), empty for conversion nodes.
    pub compact: Option<String>,
    pub x: i32,
    pub y: i32,
    /// Comment boxes only.
    pub width: Option<i32>,
    pub height: Option<i32>,
    /// Comment boxes only, CSS color.
    pub color: Option<String>,
    pub inputs: Vec<Pin>,
    pub outputs: Vec<Pin>,
    /// Blueprint node comment bubble.
    pub comment: Option<String>,
}

/// A connection from an output pin to an input pin (pin ids, see [`Pin::id`]).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub from: String,
    pub from_pin: String,
    pub to: String,
    pub to_pin: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Graph {
    /// `Material Graph`, `EventGraph`, a function name, …
    pub name: String,
    pub nodes: Vec<Node>,
    pub links: Vec<Link>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffNode {
    #[serde(flatten)]
    pub node: Node,
    /// `None`: unchanged (it may still have moved).
    pub status: Option<ChangeStatus>,
    pub moved: bool,
    /// Changed settings, for [`ChangeStatus::Changed`].
    pub changes: Vec<PropertyChange>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLink {
    #[serde(flatten)]
    pub link: Link,
    pub status: Option<ChangeStatus>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct GraphDiff {
    pub name: String,
    /// The graph does not exist in one version.
    pub status: Option<ChangeStatus>,
    pub nodes: Vec<DiffNode>,
    pub links: Vec<DiffLink>,
}

const RESULT_ID: &str = "__result";

/// Material outputs in the order the editor shows them.
const RESULT_PINS: &[&str] = &[
    "BaseColor",
    "Metallic",
    "Specular",
    "Roughness",
    "Anisotropy",
    "EmissiveColor",
    "Opacity",
    "OpacityMask",
    "Normal",
    "Tangent",
    "WorldPositionOffset",
    "SubsurfaceColor",
    "ClearCoat",
    "ClearCoatRoughness",
    "AmbientOcclusion",
    "Refraction",
    "PixelDepthOffset",
    "ShadingModelFromMaterialExpression",
    "SurfaceThickness",
    "Displacement",
    "FrontMaterial",
    "MaterialAttributes",
];

fn known_inputs(class: &str) -> &'static [&'static str] {
    match class {
        "Add" | "Subtract" | "Multiply" | "Divide" | "Max" | "Min" | "DotProduct" | "CrossProduct" | "AppendVector"
        | "Distance" | "Fmod" | "Step" => &["A", "B"],
        "LinearInterpolate" => &["A", "B", "Alpha"],
        "Power" => &["Base", "Exponent"],
        "Clamp" => &["Input", "Min", "Max"],
        "OneMinus" | "Saturate" | "Abs" | "Sine" | "Cosine" | "Floor" | "Ceil" | "Frac" | "ComponentMask" | "Round"
        | "Truncate" | "SquareRoot" | "Logarithm2" | "Sign" => &["Input"],
        "Normalize" => &["VectorInput"],
        "Desaturation" => &["Input", "Fraction"],
        "TextureSample" | "TextureSampleParameter2D" => &["Coordinates", "TextureObject", "MipValue"],
        "Panner" => &["Coordinate", "Time", "Speed"],
        "Fresnel" => &["ExponentIn", "BaseReflectFractionIn", "Normal"],
        "If" => &["A", "B", "AGreaterThanB", "AEqualsB", "ALessThanB"],
        "StaticSwitch" | "StaticSwitchParameter" => &["A", "B", "Value"],
        "FunctionOutput" => &["A"],
        "BumpOffset" => &["Coordinate", "Height", "HeightRatioInput"],
        "Transform" | "TransformPosition" => &["Input"],
        _ => &[],
    }
}

fn known_outputs(class: &str) -> &'static [&'static str] {
    match class {
        "TextureSample" | "TextureSampleParameter2D" | "TextureSampleParameterCube" => {
            &["RGB", "R", "G", "B", "A", "RGBA"]
        }
        "VectorParameter" | "Constant4Vector" => &["", "R", "G", "B", "A"],
        "Constant3Vector" => &["", "R", "G", "B"],
        "Constant2Vector" => &["", "R", "G"],
        "TextureCoordinate" => &["UV"],
        _ => &[""],
    }
}

/// `MaterialExpressionScalarParameter` → `ScalarParameter`.
fn short_class(class: &str) -> &str {
    class.strip_prefix("MaterialExpression").unwrap_or(class)
}

/// `ScalarParameter` → `Scalar Parameter`.
fn words(s: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = s.chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let prev = if i > 0 { Some(chars[i - 1]) } else { None };
        let next_lower = chars.get(i + 1).is_some_and(|n| n.is_lowercase());
        // Split "ScalarParameter" and "RGBMask", but not after digits ("Constant3Vector").
        if c.is_uppercase() && prev.is_some_and(|p| p.is_lowercase() || (p.is_uppercase() && next_lower))
        {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

fn prop<'a>(props: &'a [Property], name: &str) -> Option<&'a Value> {
    props.iter().find(|p| p.name == name && p.index == 0).map(|p| &p.value)
}

fn prop_str(props: &[Property], name: &str) -> Option<String> {
    prop(props, name).map(display)
}

fn prop_int(props: &[Property], name: &str) -> i32 {
    match prop(props, name) {
        Some(Value::Int(i)) => *i as i32,
        Some(Value::Float(f)) => *f as i32,
        _ => 0,
    }
}

/// `/Game/Textures/T_Brick.T_Brick` → `T_Brick`.
fn short_asset(path: &str) -> String {
    let last = path.rsplit('/').next().unwrap_or(path);
    last.split('.').next().unwrap_or(last).to_string()
}

/// `(R=1,G=0.5,B=0,A=1)` (linear) → `rgb(…)` for comment boxes.
fn css_color(v: &str) -> Option<String> {
    let inner = v.strip_prefix('(')?.strip_suffix(')')?;
    let mut c = [0.0f64; 3];
    for part in inner.split(',') {
        let (k, n) = part.split_once('=')?;
        let n: f64 = n.parse().ok()?;
        match k {
            "R" => c[0] = n,
            "G" => c[1] = n,
            "B" => c[2] = n,
            _ => {}
        }
    }
    let srgb = |x: f64| {
        let x = x.clamp(0.0, 1.0);
        (255.0 * if x <= 0.0031308 { 12.92 * x } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 }).round() as u8
    };
    Some(format!("rgb({}, {}, {})", srgb(c[0]), srgb(c[1]), srgb(c[2])))
}

/// Builds the graph of a material or material function; `None` for other assets.
pub(crate) fn material_graph(asset_class: Option<&str>, asset_name: Option<&str>, objects: &[Object]) -> Option<Graph> {
    let class = asset_class?;
    if class != "Material" && !class.starts_with("MaterialFunction") {
        return None;
    }
    let id_of = unique_ids(
        objects.iter().filter(|o| o.class.starts_with("MaterialExpression")),
        "MaterialExpressionGuid",
    );

    let mut graph = Graph { name: "Material Graph".into(), ..Graph::default() };
    for o in objects.iter().filter(|o| o.class.starts_with("MaterialExpression")) {
        let Some(props) = o.tree.as_deref() else { continue };
        let id = id_of[o.path.as_str()].clone();
        let cls = short_class(&o.class);
        let x = prop_int(props, "MaterialExpressionEditorX");
        let y = prop_int(props, "MaterialExpressionEditorY");

        if cls == "Comment" {
            graph.nodes.push(Node {
                id,
                path: o.path.clone(),
                class: o.class.clone(),
                kind: NodeKind::Comment,
                title: prop(props, "Text").map(|v| match v {
                    Value::Str(s) => s.clone(),
                    other => display(other),
                }).unwrap_or_default(),
                subtitle: None,
                compact: None,
                x,
                y,
                width: Some(prop_int(props, "SizeX").max(64)),
                height: Some(prop_int(props, "SizeY").max(64)),
                color: prop_str(props, "CommentColor").and_then(|c| css_color(&c)),
                inputs: Vec::new(),
                outputs: Vec::new(),
                comment: None,
            });
            continue;
        }

        let (title, subtitle) = describe(cls, props);
        // Inputs: known names first (so unconnected pins show), then any other saved input.
        let mut names: Vec<String> = known_inputs(cls).iter().map(|s| s.to_string()).collect();
        for p in props {
            if let Value::Input(input) = &p.value {
                if !names.contains(&p.name) {
                    names.push(p.name.clone());
                }
                if let Some(src) = input.expression.as_deref().and_then(|e| id_of.get(e)) {
                    graph.links.push(Link {
                        from: src.clone(),
                        from_pin: input.output.to_string(),
                        to: id.clone(),
                        to_pin: p.name.clone(),
                    });
                }
            }
        }
        let inputs = names
            .into_iter()
            .map(|name| {
                let value = input_constant(cls, props, &name);
                Pin { value, ..Pin::plain(name.clone(), name) }
            })
            .collect();
        let mut outputs: Vec<Pin> =
            known_outputs(cls).iter().enumerate().map(|(i, s)| Pin::plain(i.to_string(), *s)).collect();
        if let (Some(first), Some(v)) = (outputs.first_mut(), constant_value(cls, props)) {
            first.value = Some(v);
        }
        graph.nodes.push(Node {
            id,
            path: o.path.clone(),
            class: o.class.clone(),
            kind: NodeKind::Expression,
            title,
            subtitle,
            compact: None,
            x,
            y,
            width: None,
            height: None,
            color: None,
            inputs,
            outputs,
            comment: None,
        });
    }

    // Result node: the material's outputs, from its editor-only data.
    if class == "Material" {
        let editor = objects.iter().find(|o| o.class == "MaterialEditorOnlyData");
        let material = objects.iter().find(|o| o.class == "Material");
        if let Some(props) = editor.and_then(|o| o.tree.as_deref()) {
            let mut inputs = Vec::new();
            for &name in RESULT_PINS {
                let Some(Value::Input(input)) = prop(props, name) else { continue };
                add_result_pin(&mut graph, &mut inputs, name, input, &id_of);
            }
            let mp = material.and_then(|o| o.tree.as_deref()).unwrap_or(&[]);
            graph.nodes.push(Node {
                id: RESULT_ID.into(),
                path: material.map(|o| o.path.clone()).unwrap_or_default(),
                class: "Material".into(),
                kind: NodeKind::Result,
                title: asset_name.unwrap_or("Material").to_string(),
                subtitle: None,
                compact: None,
                x: prop_int(mp, "EditorX"),
                y: prop_int(mp, "EditorY"),
                width: None,
                height: None,
                color: None,
                inputs,
                outputs: Vec::new(),
                comment: None,
            });
        }
    }

    // Make sure every output a link uses exists on its node.
    let mut needed: BTreeMap<String, usize> = BTreeMap::new();
    for l in &graph.links {
        let e = needed.entry(l.from.clone()).or_insert(0);
        *e = (*e).max(l.from_pin.parse::<usize>().unwrap_or(0) + 1);
    }
    for n in &mut graph.nodes {
        if let Some(&count) = needed.get(&n.id) {
            while n.outputs.len() < count {
                let i = n.outputs.len();
                n.outputs.push(Pin::plain(i.to_string(), ""));
            }
        }
    }
    graph.links.sort();
    Some(graph)
}

/// Node ids: the GUID property, or the object path when the GUID is missing or
/// shared (copy-pasted nodes can keep their GUID).
fn unique_ids<'a>(objects: impl Iterator<Item = &'a Object>, guid_prop: &str) -> BTreeMap<&'a str, String> {
    let objects: Vec<&Object> = objects.collect();
    let guid = |o: &Object| o.tree.as_deref().and_then(|t| prop_str(t, guid_prop));
    let mut count: BTreeMap<String, usize> = BTreeMap::new();
    for o in &objects {
        if let Some(g) = guid(o) {
            *count.entry(g).or_default() += 1;
        }
    }
    objects
        .iter()
        .map(|o| {
            let id = guid(o).filter(|g| count[g] == 1).unwrap_or_else(|| o.path.clone());
            (o.path.as_str(), id)
        })
        .collect()
}

fn add_result_pin(graph: &mut Graph, inputs: &mut Vec<Pin>, name: &str, input: &Input, id_of: &BTreeMap<&str, String>) {
    let src = input.expression.as_deref().and_then(|e| id_of.get(e));
    if let Some(src) = src {
        graph.links.push(Link {
            from: src.clone(),
            from_pin: input.output.to_string(),
            to: RESULT_ID.into(),
            to_pin: name.into(),
        });
    }
    inputs.push(Pin {
        id: name.into(),
        name: words(name).replace(" From Material Expression", ""),
        value: if src.is_none() { input.constant.clone() } else { None },
        kind: None,
    });
}

/// Title and subtitle of an expression node, roughly as the editor shows them.
fn describe(cls: &str, props: &[Property]) -> (String, Option<String>) {
    if let Some(name) = prop_str(props, "ParameterName") {
        let kind = words(cls);
        // Values of these show on the output pin (`constant_value`).
        if constant_value(cls, props).is_some() {
            return (name, Some(kind));
        }
        let value = prop_str(props, "DefaultValue")
            .or_else(|| prop_str(props, "Texture").map(|t| short_asset(&t)));
        return (name, Some(value.map_or(kind.clone(), |v| format!("{kind} · {v}"))));
    }
    let title = words(cls);
    let subtitle = match cls {
        "TextureSample" | "TextureObject" => prop_str(props, "Texture").map(|t| short_asset(&t)),
        "MaterialFunctionCall" => {
            return (
                prop_str(props, "MaterialFunction").map(|f| short_asset(&f)).unwrap_or(title),
                Some("Function".into()),
            )
        }
        "Custom" => prop_str(props, "Description"),
        "FunctionInput" | "FunctionOutput" => prop_str(props, "InputName").or_else(|| prop_str(props, "OutputName")),
        _ => None,
    };
    (title, subtitle)
}

/// The value of a constant or parameter expression, shown on its output like
/// the editor's value field: `0.5`, `(R=0.5,G=0.5)`, `(R=1,G=0,B=0)`, `true`.
/// Values left at the class default are not saved: 0, black, false.
fn constant_value(cls: &str, props: &[Property]) -> Option<String> {
    let num = |name: &str| prop_str(props, name).unwrap_or_else(|| "0".into());
    let vector = |name: &str, axes: &[&str]| {
        let saved = prop_str(props, name).unwrap_or_default();
        let parts: Vec<String> = axes
            .iter()
            .map(|a| {
                let v = saved
                    .trim_matches(|c| c == '(' || c == ')')
                    .split(',')
                    .find_map(|kv| kv.strip_prefix(&format!("{a}=")))
                    .unwrap_or("0");
                format!("{a}={v}")
            })
            .collect();
        format!("({})", parts.join(","))
    };
    match cls {
        "Constant" => Some(num("R")),
        "Constant2Vector" => Some(format!("(R={},G={})", num("R"), num("G"))),
        "Constant3Vector" => Some(vector("Constant", &["R", "G", "B"])),
        "Constant4Vector" => Some(vector("Constant", &["R", "G", "B", "A"])),
        "ScalarParameter" => Some(num("DefaultValue")),
        "VectorParameter" => Some(vector("DefaultValue", &["R", "G", "B", "A"])),
        "DoubleVectorParameter" => Some(vector("DefaultValue", &["X", "Y", "Z", "W"])),
        "StaticBoolParameter" | "StaticSwitchParameter" => {
            Some(prop_str(props, "DefaultValue").unwrap_or_else(|| "false".into()))
        }
        _ => None,
    }
}

/// The constant an unconnected input of a math expression uses (`ConstB` of
/// Multiply, …): the saved value, else the class default, which is not saved.
fn input_constant(cls: &str, props: &[Property], pin: &str) -> Option<String> {
    let (prop_name, default) = match (cls, pin) {
        ("Add" | "Multiply" | "Max" | "Min", "A") => ("ConstA", "0"),
        ("Add" | "Multiply" | "Max" | "Min", "B") => ("ConstB", "1"),
        ("Subtract", "A") => ("ConstA", "1"),
        ("Subtract", "B") => ("ConstB", "1"),
        ("Divide", "A") => ("ConstA", "1"),
        ("Divide", "B") => ("ConstB", "2"),
        ("LinearInterpolate", "A") => ("ConstA", "0"),
        ("LinearInterpolate", "B") => ("ConstB", "1"),
        ("LinearInterpolate", "Alpha") => ("ConstAlpha", "0.5"),
        ("Power", "Exponent") => ("ConstExponent", "2"),
        ("Clamp", "Min") => ("MinDefault", "0"),
        ("Clamp", "Max") => ("MaxDefault", "1"),
        ("Fresnel", "ExponentIn") => ("Exponent", "5"),
        ("Fresnel", "BaseReflectFractionIn") => ("BaseReflectFraction", "0.04"),
        ("If", "B") => ("ConstB", "0"),
        _ => return None,
    };
    if let Some(Value::Input(i)) = prop(props, pin) {
        if i.expression.is_some() {
            return None;
        }
    }
    Some(prop_str(props, prop_name).unwrap_or_else(|| default.into()))
}

/// Compares the graphs of two versions, matched by name; nodes by id, links
/// by their endpoints.
pub(crate) fn diff(before: Option<&AssetInfo>, after: Option<&AssetInfo>) -> Vec<GraphDiff> {
    fn graphs(a: Option<&AssetInfo>) -> &[Graph] {
        a.map(|a| a.graphs.as_slice()).unwrap_or(&[])
    }
    let (gb, ga) = (graphs(before), graphs(after));
    let both = before.is_some() && after.is_some();
    let empty = Graph::default();
    let mut out = Vec::new();
    for g in ga {
        let prev = gb.iter().find(|p| p.name == g.name);
        let status = (both && prev.is_none()).then_some(ChangeStatus::Added);
        out.push(diff_one(before, after, prev.unwrap_or(&empty), g, both, &g.name, status));
    }
    for g in gb {
        if !ga.iter().any(|n| n.name == g.name) {
            out.push(diff_one(before, after, g, &empty, both, &g.name, Some(ChangeStatus::Removed)));
        }
    }
    out
}

fn diff_one(
    before: Option<&AssetInfo>,
    after: Option<&AssetInfo>,
    gb: &Graph,
    ga: &Graph,
    both: bool,
    name: &str,
    status: Option<ChangeStatus>,
) -> GraphDiff {
    let props_of = |info: Option<&AssetInfo>, path: &str| -> Vec<(String, String)> {
        info.and_then(|i| i.objects.iter().find(|o| o.path == path))
            .and_then(|o| o.properties.clone())
            .unwrap_or_default()
    };
    let old: BTreeMap<&str, &Node> = gb.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let new_ids: BTreeSet<&str> = ga.nodes.iter().map(|n| n.id.as_str()).collect();
    // A whole graph added or removed: its nodes carry that status too.
    let mark = |s: ChangeStatus| both.then_some(s);

    let mut nodes = Vec::new();
    for n in &ga.nodes {
        let (status, moved, changes) = match old.get(n.id.as_str()) {
            None => (mark(ChangeStatus::Added), false, Vec::new()),
            Some(prev) => {
                let mut changes = node_changes(&props_of(before, &prev.path), &props_of(after, &n.path));
                changes.extend(pin_changes(prev, n));
                let moved = prev.x != n.x || prev.y != n.y || prev.width != n.width || prev.height != n.height;
                let pins_changed = prev.title != n.title || prev.subtitle != n.subtitle || pin_ids(prev) != pin_ids(n);
                let status = (!changes.is_empty() || pins_changed).then_some(ChangeStatus::Changed);
                (status, moved, changes)
            }
        };
        nodes.push(DiffNode { node: n.clone(), status, moved, changes });
    }
    for n in &gb.nodes {
        if !new_ids.contains(n.id.as_str()) {
            nodes.push(DiffNode { node: n.clone(), status: Some(ChangeStatus::Removed), moved: false, changes: Vec::new() });
        }
    }

    let lb: BTreeSet<&Link> = gb.links.iter().collect();
    let la: BTreeSet<&Link> = ga.links.iter().collect();
    let mut links: Vec<DiffLink> = la
        .iter()
        .map(|l| DiffLink { link: (*l).clone(), status: (both && !lb.contains(l)).then_some(ChangeStatus::Added) })
        .collect();
    links.extend(lb.difference(&la).map(|l| DiffLink { link: (*l).clone(), status: Some(ChangeStatus::Removed) }));
    GraphDiff { name: name.to_string(), status, nodes, links }
}

fn pin_ids(n: &Node) -> (Vec<&str>, Vec<&str>) {
    (n.inputs.iter().map(|p| p.id.as_str()).collect(), n.outputs.iter().map(|p| p.id.as_str()).collect())
}

/// Changed input defaults (Blueprint pin values, material output constants).
/// Expression pins show properties (`ConstB`, …) that are listed already.
fn pin_changes(old: &Node, new: &Node) -> Vec<PropertyChange> {
    let mut out = Vec::new();
    if new.kind == NodeKind::Expression {
        return out;
    }
    for p in &new.inputs {
        let prev = old.inputs.iter().find(|o| o.id == p.id);
        let before = prev.and_then(|o| o.value.clone());
        if prev.is_some() && before != p.value {
            let label = if p.name.is_empty() { &p.id } else { &p.name };
            out.push(PropertyChange { name: format!("Pin {label}"), before, after: p.value.clone() });
        }
    }
    out
}

/// Setting changes of one node, without position, identity and links (links
/// are compared separately and would otherwise show twice).
fn node_changes(old: &[(String, String)], new: &[(String, String)]) -> Vec<PropertyChange> {
    let skip = |k: &str| {
        matches!(
            k,
            "MaterialExpressionEditorX"
                | "MaterialExpressionEditorY"
                | "MaterialExpressionGuid"
                | "Material"
                | "SizeX"
                | "SizeY"
                | "NodePosX"
                | "NodePosY"
                | "NodeGuid"
                | "NodeWidth"
                | "NodeHeight"
        ) || k == "Function"
            || crate::diff::ignored(k)
    };
    let om: BTreeMap<&str, &str> = old.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let nm: BTreeMap<&str, &str> = new.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect();
    let mut out = Vec::new();
    for (k, v) in new {
        if skip(k) || is_link_value(v) {
            continue;
        }
        if om.get(k.as_str()) != Some(&v.as_str()) {
            out.push(PropertyChange { name: k.clone(), before: om.get(k.as_str()).map(|s| s.to_string()), after: Some(v.clone()) });
        }
    }
    for (k, v) in old {
        if !skip(k) && !is_link_value(v) && !nm.contains_key(k.as_str()) {
            out.push(PropertyChange { name: k.clone(), before: Some(v.clone()), after: None });
        }
    }
    out
}

/// Flattened input values that point at another expression (shown as links).
fn is_link_value(v: &str) -> bool {
    v.contains(":MaterialExpression")
}

// ---- Blueprints -------------------------------------------------------------

/// Blueprint graphs (event graph, functions, macros, nested graphs), in the
/// order the editor lists them.
pub(crate) fn blueprint_graphs(asset_name: Option<&str>, objects: &[Object]) -> Vec<Graph> {
    let by_path: BTreeMap<&str, &Object> = objects.iter().map(|o| (o.path.as_str(), o)).collect();
    let is_graph = |o: &Object| o.class.ends_with("Graph") && o.tree.as_deref().is_some_and(|t| prop(t, "Nodes").is_some());
    // Listed graphs first, in the Blueprint's order; then any other (nested) graph.
    let mut order: Vec<&str> = Vec::new();
    if let Some(bp) = objects.iter().find(|o| o.class.ends_with("Blueprint")).and_then(|o| o.tree.as_deref()) {
        for list in ["UbergraphPages", "FunctionGraphs", "MacroGraphs", "DelegateSignatureGraphs"] {
            if let Some(Value::Array(items)) = prop(bp, list) {
                for item in items {
                    if let Value::Object(Some(path)) = item {
                        order.push(path.as_str());
                    }
                }
            }
        }
    }
    let mut rest: Vec<&str> = objects.iter().filter(|o| is_graph(o)).map(|o| o.path.as_str()).collect();
    rest.sort();
    for p in rest {
        if !order.contains(&p) {
            order.push(p);
        }
    }

    let prefix = asset_name.map(|n| format!("{n}:")).unwrap_or_default();
    let mut graphs = Vec::new();
    for path in order {
        let Some(g) = by_path.get(path).filter(|o| is_graph(o)) else { continue };
        let Some(Value::Array(items)) = g.tree.as_deref().and_then(|t| prop(t, "Nodes")) else { continue };
        let node_objs: Vec<&Object> = items
            .iter()
            .filter_map(|v| match v {
                Value::Object(Some(p)) => by_path.get(p.as_str()).copied(),
                _ => None,
            })
            .collect();
        let ids = unique_ids(node_objs.iter().copied(), "NodeGuid");

        let mut graph = Graph { name: path.strip_prefix(&prefix).unwrap_or(path).to_string(), ..Graph::default() };
        for o in &node_objs {
            graph.nodes.push(blueprint_node(o, ids[o.path.as_str()].clone()));
            // Links from this node's outputs to nodes of the same graph.
            for p in o.pins.as_deref().unwrap_or(&[]).iter().filter(|p| p.output && !p.hidden) {
                for (target, guid) in &p.linked_to {
                    let Some(t) = by_path.get(target.as_str()) else { continue };
                    let Some(tid) = ids.get(target.as_str()) else { continue };
                    let Some(tp) = t.pins.as_deref().unwrap_or(&[]).iter().find(|tp| &tp.id == guid) else { continue };
                    if tp.hidden {
                        continue;
                    }
                    graph.links.push(Link {
                        from: ids[o.path.as_str()].clone(),
                        from_pin: p.name.clone(),
                        to: tid.clone(),
                        to_pin: tp.name.clone(),
                    });
                }
            }
        }
        graph.links.sort();
        graph.links.dedup();
        graphs.push(graph);
    }
    graphs
}

fn blueprint_node(o: &Object, id: String) -> Node {
    let props = o.tree.as_deref().unwrap_or(&[]);
    let x = prop_int(props, "NodePosX");
    let y = prop_int(props, "NodePosY");
    let text = |name: &str| {
        prop(props, name).map(|v| match v {
            Value::Str(s) => s.clone(),
            other => display(other),
        })
    };
    if o.class == "EdGraphNode_Comment" {
        // Width/height are only saved when they differ from the defaults (400 x 100).
        let size = |name: &str, default: i32| if prop(props, name).is_some() { prop_int(props, name).max(32) } else { default };
        return Node {
            id,
            path: o.path.clone(),
            class: o.class.clone(),
            kind: NodeKind::Comment,
            title: text("NodeComment").unwrap_or_default(),
            subtitle: None,
            compact: None,
            x,
            y,
            width: Some(size("NodeWidth", 400)),
            height: Some(size("NodeHeight", 100)),
            color: prop_str(props, "CommentColor").and_then(|c| css_color(&c)),
            inputs: Vec::new(),
            outputs: Vec::new(),
            comment: None,
        };
    }
    let (title, subtitle) = blueprint_title(&o.class, props);
    let pins = o.pins.as_deref().unwrap_or(&[]);
    // Advanced pins are collapsed unless the node was expanded in the editor.
    let collapsed = prop_str(props, "AdvancedPinDisplay").is_some_and(|v| v.ends_with("Hidden"));
    let visible = |out: bool| -> Vec<Pin> {
        pins.iter()
            .filter(|p| p.output == out && !p.hidden && !(collapsed && p.advanced && p.linked_to.is_empty()))
            .map(blueprint_pin)
            .collect()
    };
    Node {
        id,
        path: o.path.clone(),
        class: o.class.clone(),
        kind: NodeKind::Expression,
        compact: blueprint_compact(&o.class, props),
        title,
        subtitle,
        x,
        y,
        width: None,
        height: None,
        color: None,
        inputs: visible(false),
        outputs: visible(true),
        comment: text("NodeComment").filter(|c| !c.is_empty()),
    }
}

fn blueprint_pin(p: &RawPin) -> Pin {
    let exec = p.category == "exec";
    let bool_prefixed = p.category == "bool"
        && p.name.len() > 1
        && p.name.starts_with('b')
        && p.name[1..].starts_with(char::is_uppercase);
    let name = if !p.friendly_name.is_empty() {
        p.friendly_name.clone()
    } else if (exec && matches!(p.name.as_str(), "execute" | "then"))
        || (p.name == "ReturnValue" && !exec)
        || (p.category == "delegate" && p.name == "OutputDelegate")
    {
        String::new()
    } else if bool_prefixed {
        words(&p.name[1..])
    } else {
        words(&p.name)
    };
    // Like the editor: no default shown on connected pins.
    let value = if p.output || exec || !p.linked_to.is_empty() {
        None
    } else if let Some(obj) = &p.default_object {
        Some(short_asset(obj))
    } else if !p.default_text.is_empty() {
        Some(p.default_text.clone())
    } else if !p.default_value.is_empty() && !(p.category == "name" && p.default_value == "None") {
        Some(p.default_value.clone())
    } else {
        None
    };
    let mut kind = p.category.clone();
    if matches!(p.category.as_str(), "struct" | "byte" | "enum") {
        if let Some(sub) = p.sub_object.as_deref() {
            kind = format!("{kind}:{}", sub.rsplit(['.', '/']).next().unwrap_or(sub));
        }
    }
    if p.container != 0 {
        kind.push_str("[]");
    }
    Pin { id: p.name.clone(), name, value, kind: Some(kind) }
}

/// Title and subtitle of a Blueprint node, close to what the editor shows.
fn blueprint_title(class: &str, props: &[Property]) -> (String, Option<String>) {
    let field = |name: &str| struct_field(props, name);
    // `/Script/Engine.KismetSystemLibrary` → `KismetSystemLibrary`, `/Game/BP_Foo.BP_Foo_C` → `BP_Foo`.
    let short = |p: String| p.rsplit(['/', '.', ':']).next().unwrap_or(&p).trim_end_matches("_C").to_string();
    let cls = class.strip_prefix("K2Node_").or_else(|| class.strip_prefix("AnimGraphNode_")).unwrap_or(class);
    match cls {
        "Event" => {
            let name = field("EventReference.MemberName").unwrap_or_default();
            let name = name.strip_prefix("Receive").unwrap_or(&name);
            (format!("Event {}", words(name)), None)
        }
        "CustomEvent" => (
            prop_str(props, "CustomFunctionName").unwrap_or_else(|| "Custom Event".into()),
            Some("Custom Event".into()),
        ),
        "ComponentBoundEvent" => (
            format!(
                "{} ({})",
                words(&prop_str(props, "DelegatePropertyName").unwrap_or_default()),
                prop_str(props, "ComponentPropertyName").unwrap_or_default()
            ),
            None,
        ),
        "FunctionResult" => ("Return Node".into(), None),
        "FunctionEntry" => (words(&field("FunctionReference.MemberName").unwrap_or_default()), None),
        "VariableGet" => (words(&field("VariableReference.MemberName").unwrap_or_default()), None),
        "VariableSet" => (format!("Set {}", words(&field("VariableReference.MemberName").unwrap_or_default())), None),
        "IfThenElse" => ("Branch".into(), None),
        "ExecutionSequence" => ("Sequence".into(), None),
        "Knot" => ("Reroute".into(), None),
        "Self" => ("Self".into(), None),
        "DynamicCast" | "ClassDynamicCast" => (
            format!("Cast To {}", prop_str(props, "TargetType").map(short).unwrap_or_default()),
            None,
        ),
        "MacroInstance" => {
            let m = field("MacroGraphReference.MacroGraph").unwrap_or_default();
            (words(m.rsplit([':', '.']).next().unwrap_or(&m)), Some("Macro".into()))
        }
        "SpawnActorFromClass" => ("Spawn Actor".into(), None),
        "EnhancedInputAction" => (
            format!("Enhanced Input Action {}", prop_str(props, "InputAction").map(short).unwrap_or_default()),
            None,
        ),
        "Timeline" => (prop_str(props, "TimelineName").unwrap_or_else(|| "Timeline".into()), Some("Timeline".into())),
        _ => match field("FunctionReference.MemberName") {
            Some(f) => {
                let f = f.strip_prefix("K2_").unwrap_or(&f).to_string();
                let title = if f == "Concat_StrStr" { "Append".to_string() } else { words(&f.replace('_', " ")) };
                let target = field("FunctionReference.MemberParent").map(short).filter(|p| !p.is_empty() && p != "None");
                (title, target.map(|t| format!("Target is {}", words(&t))))
            }
            None => (words(cls), None),
        },
    }
}

/// The symbol of a node the editor draws compact (math operators,
/// comparisons, conversions), from its function name.
fn blueprint_compact(class: &str, props: &[Property]) -> Option<String> {
    let cls = class.strip_prefix("K2Node_")?;
    match cls {
        "GetArrayItem" => return Some("GET".into()),
        "CallFunction" | "CommutativeAssociativeBinaryOperator" | "PromotableOperator" | "CallArrayFunction" => {}
        _ => return None,
    }
    let f = struct_field(props, "FunctionReference.MemberName")?;
    let parent = struct_field(props, "FunctionReference.MemberParent").unwrap_or_default();
    let op = f.split('_').next().unwrap_or(&f);
    let sym = match op {
        "Add" => "+",
        "Subtract" => "-",
        "Multiply" => "×",
        "Divide" => "÷",
        "Percent" => "%",
        "Less" => "<",
        "LessEqual" => "<=",
        "Greater" => ">",
        "GreaterEqual" => ">=",
        "EqualEqual" => "==",
        "NotEqual" => "!=",
        "Not" => "NOT",
        "Negate" => "-",
        "BooleanAND" => "AND",
        "BooleanOR" => "OR",
        "BooleanXOR" => "XOR",
        "BooleanNAND" => "NAND",
        "BooleanNOR" => "NOR",
        "And" => "&",
        "Or" => "|",
        "Xor" => "^",
        "Abs" => "ABS",
        "Sin" | "Cos" | "Tan" | "Asin" | "Acos" | "Atan" | "Sqrt" | "Exp" | "Loge" => return Some(op.to_uppercase()),
        "FMin" | "Min" => "MIN",
        "FMax" | "Max" => "MAX",
        "Array" if f == "Array_Length" => "LENGTH",
        "Array" if f == "Array_Get" => "GET",
        // Conversions (`Conv_IntToDouble`, autocast nodes) draw as a small dot.
        "Conv" => "",
        _ => return None,
    };
    // Only library operators are compact, not member functions called `Add`.
    let library = parent.is_empty() || parent.contains("Library") || cls != "CallFunction";
    library.then(|| sym.to_string())
}

/// `Struct.Field` inside a struct property, e.g. `FunctionReference.MemberName`.
fn struct_field(props: &[Property], path: &str) -> Option<String> {
    let (top, rest) = path.split_once('.')?;
    match prop(props, top)? {
        Value::Struct(fields) => match rest.split_once('.') {
            Some(_) => struct_field(fields, rest),
            None => prop(fields, rest).map(display),
        },
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_words() {
        assert_eq!(words("ScalarParameter"), "Scalar Parameter");
        assert_eq!(words("Constant3Vector"), "Constant3Vector");
        assert_eq!(words("BaseColor"), "Base Color");
        assert_eq!(words("RGBMask"), "RGB Mask");
    }
}
