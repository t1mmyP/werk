//! Material instances: the overridden parameters, read from the flattened
//! properties of the `MaterialInstanceConstant` and its editor-only data.
//!
//! Each parameter array (`ScalarParameterValues`, `VectorParameterValues`, …)
//! holds structs with `ParameterInfo { Name, Association, Index }` and a value
//! field. Static switches and component masks carry an extra `bOverride` and
//! only count when it is set.

use std::collections::BTreeMap;

use serde::Serialize;

use crate::Object;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ParameterKind {
    Parent,
    Scalar,
    Vector,
    DoubleVector,
    Texture,
    TextureCollection,
    RuntimeVirtualTexture,
    SparseVolumeTexture,
    Font,
    StaticSwitch,
    ComponentMask,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MaterialParameter {
    pub kind: ParameterKind,
    /// Parameter name; for layer parameters with the layer, e.g. `Roughness (Layer 1)`.
    pub name: String,
    pub value: String,
}

/// Top-level property names the parameter list is built from; the generic
/// property diff leaves them out so changes are not shown twice.
pub(crate) const COVERED: &[&str] = &[
    "Parent",
    "ScalarParameterValues",
    "VectorParameterValues",
    "DoubleVectorParameterValues",
    "TextureParameterValues",
    "TextureCollectionParameterValues",
    "RuntimeVirtualTextureParameterValues",
    "SparseVolumeTextureParameterValues",
    "FontParameterValues",
    "StaticParameters",
    "StaticParametersRuntime",
    "ParameterStateId",
];

pub(crate) fn is_material_instance(class: &str) -> bool {
    class.starts_with("MaterialInstance") && !class.ends_with("EditorOnlyData")
        || class == "MaterialInstanceEditorOnlyData"
}

/// Parameters of a material instance, sorted by kind and name.
pub(crate) fn parameters(objects: &[Object]) -> Vec<MaterialParameter> {
    let mut out: BTreeMap<(ParameterKind, String), String> = BTreeMap::new();
    for o in objects.iter().filter(|o| is_material_instance(&o.class)) {
        let Some(props) = &o.properties else { continue };
        // Group "Array[i].Field = value" by (array, i).
        let mut entries: BTreeMap<(String, usize), BTreeMap<String, String>> = BTreeMap::new();
        for (key, value) in props {
            if key == "Parent" {
                out.insert((ParameterKind::Parent, "Parent".into()), value.clone());
                continue;
            }
            if let Some((array, index, field)) = split(key) {
                entries.entry((array.to_string(), index)).or_default().insert(field.to_string(), value.clone());
            }
        }
        for ((array, _), fields) in entries {
            let Some(kind) = kind_of(&array) else { continue };
            if matches!(kind, ParameterKind::StaticSwitch | ParameterKind::ComponentMask)
                && fields.get("bOverride").map(String::as_str) != Some("true")
            {
                continue;
            }
            let Some(name) = fields.get("ParameterInfo.Name") else { continue };
            let name = match (fields.get("ParameterInfo.Association").map(String::as_str), fields.get("ParameterInfo.Index")) {
                (Some(a), Some(i)) if a.ends_with("LayerParameter") => format!("{name} (Layer {i})"),
                (Some(a), Some(i)) if a.ends_with("BlendParameter") => format!("{name} (Blend {i})"),
                _ => name.clone(),
            };
            let value = match kind {
                ParameterKind::StaticSwitch => fields.get("Value").cloned(),
                ParameterKind::ComponentMask => Some(
                    ["R", "G", "B", "A"]
                        .iter()
                        .filter(|c| fields.get(**c).map(String::as_str) == Some("true"))
                        .copied()
                        .collect::<String>(),
                ),
                ParameterKind::Font => fields
                    .get("FontValue")
                    .map(|f| format!("{f}, page {}", fields.get("FontPage").map_or("0", String::as_str))),
                _ => fields.get("ParameterValue").cloned(),
            };
            out.insert((kind, name), value.unwrap_or_else(|| "None".into()));
        }
    }
    out.into_iter().map(|((kind, name), value)| MaterialParameter { kind, name, value }).collect()
}

/// `StaticParameters.StaticSwitchParameters[2].Value` → (`StaticSwitchParameters`, 2, `Value`).
fn split(key: &str) -> Option<(&str, usize, &str)> {
    let open = key.find('[')?;
    let close = open + key[open..].find(']')?;
    let array = key[..open].rsplit('.').next()?;
    let index = key[open + 1..close].parse().ok()?;
    let field = key[close + 1..].strip_prefix('.')?;
    Some((array, index, field))
}

fn kind_of(array: &str) -> Option<ParameterKind> {
    Some(match array {
        "ScalarParameterValues" => ParameterKind::Scalar,
        "VectorParameterValues" => ParameterKind::Vector,
        "DoubleVectorParameterValues" => ParameterKind::DoubleVector,
        "TextureParameterValues" => ParameterKind::Texture,
        "TextureCollectionParameterValues" => ParameterKind::TextureCollection,
        "RuntimeVirtualTextureParameterValues" => ParameterKind::RuntimeVirtualTexture,
        "SparseVolumeTextureParameterValues" => ParameterKind::SparseVolumeTexture,
        "FontParameterValues" => ParameterKind::Font,
        "StaticSwitchParameters" => ParameterKind::StaticSwitch,
        "StaticComponentMaskParameters" => ParameterKind::ComponentMask,
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(class: &str, props: &[(&str, &str)]) -> Object {
        Object {
            path: "MI".into(),
            class: class.into(),
            class_path: String::new(),
            properties: Some(props.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect()),
            tree: None,
            pins: None,
        }
    }

    #[test]
    fn collects_parameters() {
        let mi = obj(
            "MaterialInstanceConstant",
            &[
                ("Parent", "/Game/M_Base.M_Base"),
                ("ScalarParameterValues.Num", "1"),
                ("ScalarParameterValues[0].ParameterInfo.Name", "Roughness"),
                ("ScalarParameterValues[0].ParameterInfo.Association", "GlobalParameter"),
                ("ScalarParameterValues[0].ParameterValue", "0.65"),
                ("VectorParameterValues[0].ParameterInfo.Name", "Tint"),
                ("VectorParameterValues[0].ParameterInfo.Association", "LayerParameter"),
                ("VectorParameterValues[0].ParameterInfo.Index", "1"),
                ("VectorParameterValues[0].ParameterValue", "(R=1,G=0,B=0,A=1)"),
            ],
        );
        let editor = obj(
            "MaterialInstanceEditorOnlyData",
            &[
                ("StaticParameters.StaticSwitchParameters[0].ParameterInfo.Name", "UseDetail"),
                ("StaticParameters.StaticSwitchParameters[0].Value", "true"),
                ("StaticParameters.StaticSwitchParameters[0].bOverride", "true"),
                ("StaticParameters.StaticSwitchParameters[1].ParameterInfo.Name", "NotOverridden"),
                ("StaticParameters.StaticSwitchParameters[1].Value", "true"),
            ],
        );
        let p = parameters(&[mi, editor]);
        let flat: Vec<_> = p.iter().map(|p| (p.kind, p.name.as_str(), p.value.as_str())).collect();
        assert_eq!(
            flat,
            [
                (ParameterKind::Parent, "Parent", "/Game/M_Base.M_Base"),
                (ParameterKind::Scalar, "Roughness", "0.65"),
                (ParameterKind::Vector, "Tint (Layer 1)", "(R=1,G=0,B=0,A=1)"),
                (ParameterKind::StaticSwitch, "UseDetail", "true"),
            ]
        );
    }
}
