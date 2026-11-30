//! Material graphs (materials and material functions) for the node viewer,
//! and their before/after comparison.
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
    pub name: String,
    /// Constant shown when nothing is connected (material outputs only).
    pub value: Option<String>,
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
    pub x: i32,
    pub y: i32,
    /// Comment boxes only.
    pub width: Option<i32>,
    pub height: Option<i32>,
    /// Comment boxes only, CSS color.
    pub color: Option<String>,
    pub inputs: Vec<Pin>,
    pub outputs: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub from: String,
    pub from_output: i32,
    pub to: String,
    pub to_input: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Graph {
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
    let id_of: BTreeMap<&str, String> = objects
        .iter()
        .filter(|o| o.class.starts_with("MaterialExpression"))
        .map(|o| {
            let guid = o.tree.as_deref().and_then(|t| prop_str(t, "MaterialExpressionGuid"));
            (o.path.as_str(), guid.unwrap_or_else(|| o.path.clone()))
        })
        .collect();

    let mut graph = Graph::default();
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
                x,
                y,
                width: Some(prop_int(props, "SizeX").max(64)),
                height: Some(prop_int(props, "SizeY").max(64)),
                color: prop_str(props, "CommentColor").and_then(|c| css_color(&c)),
                inputs: Vec::new(),
                outputs: Vec::new(),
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
                        from_output: input.output,
                        to: id.clone(),
                        to_input: p.name.clone(),
                    });
                }
            }
        }
        graph.nodes.push(Node {
            id,
            path: o.path.clone(),
            class: o.class.clone(),
            kind: NodeKind::Expression,
            title,
            subtitle,
            x,
            y,
            width: None,
            height: None,
            color: None,
            inputs: names.into_iter().map(|name| Pin { name, value: None }).collect(),
            outputs: known_outputs(cls).iter().map(|s| s.to_string()).collect(),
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
                x: prop_int(mp, "EditorX"),
                y: prop_int(mp, "EditorY"),
                width: None,
                height: None,
                color: None,
                inputs,
                outputs: Vec::new(),
            });
        }
    }

    // Make sure every output a link uses exists on its node.
    let mut needed: BTreeMap<String, i32> = BTreeMap::new();
    for l in &graph.links {
        let e = needed.entry(l.from.clone()).or_insert(0);
        *e = (*e).max(l.from_output + 1);
    }
    for n in &mut graph.nodes {
        if let Some(&count) = needed.get(&n.id) {
            while (n.outputs.len() as i32) < count {
                n.outputs.push(String::new());
            }
        }
    }
    graph.links.sort();
    Some(graph)
}

fn add_result_pin(graph: &mut Graph, inputs: &mut Vec<Pin>, name: &str, input: &Input, id_of: &BTreeMap<&str, String>) {
    let src = input.expression.as_deref().and_then(|e| id_of.get(e));
    if let Some(src) = src {
        graph.links.push(Link {
            from: src.clone(),
            from_output: input.output,
            to: RESULT_ID.into(),
            to_input: name.into(),
        });
    }
    inputs.push(Pin {
        name: words(name).replace(" From Material Expression", ""),
        value: if src.is_none() { input.constant.clone() } else { None },
    });
    // Links refer to the pin by its display name.
    if let Some(l) = graph.links.last_mut().filter(|l| l.to == RESULT_ID && l.to_input == name) {
        l.to_input = inputs.last().map(|p| p.name.clone()).unwrap_or_default();
    }
}

/// Title and subtitle of an expression node, roughly as the editor shows them.
fn describe(cls: &str, props: &[Property]) -> (String, Option<String>) {
    if let Some(name) = prop_str(props, "ParameterName") {
        let value = prop_str(props, "DefaultValue")
            .or_else(|| prop_str(props, "Texture").map(|t| short_asset(&t)));
        let kind = words(cls);
        return (name, Some(value.map_or(kind.clone(), |v| format!("{kind} · {v}"))));
    }
    let title = words(cls);
    let subtitle = match cls {
        "Constant" => prop_str(props, "R").or(Some("0".into())),
        "Constant2Vector" => Some(format!(
            "({}, {})",
            prop_str(props, "R").unwrap_or("0".into()),
            prop_str(props, "G").unwrap_or("0".into())
        )),
        "Constant3Vector" | "Constant4Vector" => prop_str(props, "Constant"),
        "TextureSample" | "TextureObject" => prop_str(props, "Texture").map(|t| short_asset(&t)),
        "MaterialFunctionCall" => {
            return (
                prop_str(props, "MaterialFunction").map(|f| short_asset(&f)).unwrap_or(title),
                Some("Function".into()),
            )
        }
        "Multiply" | "Add" | "Subtract" | "Divide" => {
            let a = prop_str(props, "ConstA");
            let b = prop_str(props, "ConstB");
            match (a, b) {
                (None, None) => None,
                (a, b) => Some(format!("A={}, B={}", a.unwrap_or("-".into()), b.unwrap_or("-".into()))),
            }
        }
        "Custom" => prop_str(props, "Description"),
        "FunctionInput" | "FunctionOutput" => prop_str(props, "InputName").or_else(|| prop_str(props, "OutputName")),
        _ => None,
    };
    (title, subtitle)
}

/// Compares two graphs: nodes by id, links by their endpoints.
pub(crate) fn diff(before: Option<&AssetInfo>, after: Option<&AssetInfo>) -> Option<GraphDiff> {
    let gb = before.and_then(|a| a.graph.as_ref());
    let ga = after.and_then(|a| a.graph.as_ref());
    if gb.is_none() && ga.is_none() {
        return None;
    }
    let empty = Graph::default();
    let (gb, ga) = (gb.unwrap_or(&empty), ga.unwrap_or(&empty));
    let both = before.is_some() && after.is_some();
    let props_of = |info: Option<&AssetInfo>, path: &str| -> Vec<(String, String)> {
        info.and_then(|i| i.objects.iter().find(|o| o.path == path))
            .and_then(|o| o.properties.clone())
            .unwrap_or_default()
    };
    let old: BTreeMap<&str, &Node> = gb.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let new_ids: BTreeSet<&str> = ga.nodes.iter().map(|n| n.id.as_str()).collect();

    let mut nodes = Vec::new();
    for n in &ga.nodes {
        let (status, moved, changes) = match old.get(n.id.as_str()) {
            None => (both.then_some(ChangeStatus::Added), false, Vec::new()),
            Some(prev) => {
                let changes = node_changes(&props_of(before, &prev.path), &props_of(after, &n.path));
                let moved = prev.x != n.x || prev.y != n.y || prev.width != n.width || prev.height != n.height;
                let pins_changed = prev.inputs != n.inputs || prev.title != n.title || prev.subtitle != n.subtitle;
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
        .map(|l| DiffLink {
            link: (*l).clone(),
            status: (both && !lb.contains(l)).then_some(ChangeStatus::Added),
        })
        .collect();
    links.extend(
        lb.difference(&la).map(|l| DiffLink { link: (*l).clone(), status: Some(ChangeStatus::Removed) }),
    );
    Some(GraphDiff { nodes, links })
}

/// Setting changes of one node, without position, identity and links (links
/// are compared separately and would otherwise show twice).
fn node_changes(old: &[(String, String)], new: &[(String, String)]) -> Vec<PropertyChange> {
    let skip = |k: &str| {
        matches!(
            k,
            "MaterialExpressionEditorX" | "MaterialExpressionEditorY" | "MaterialExpressionGuid" | "Material" | "SizeX" | "SizeY"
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
