//! Turns an object's YAML tree into `(path, value)` pairs that can be compared
//! and shown: references become asset paths, vectors and colors one value each,
//! and lists of named entries (material properties) are keyed by name.

use std::collections::{HashMap, HashSet};

use crate::guid::{builtin_name, GuidIndex};
use crate::yaml::Value;
use crate::UnityFile;

/// One leaf value.
#[derive(Debug, Clone, PartialEq)]
pub struct Flat {
    /// `m_SavedProperties.m_Floats._Glossiness`, `m_Children[2]`, …
    pub path: String,
    /// The value as written (references as `fileID/guid`), for comparing.
    pub raw: String,
    /// What to show, when it differs from `raw` (resolved references).
    pub shown: Option<String>,
}

impl Flat {
    pub fn display(&self) -> &str {
        self.shown.as_deref().unwrap_or(&self.raw)
    }
}

/// Lists with more scalars than this are compared item by item.
const MAX_JOINED: usize = 64;

/// Resolves references of one file version.
pub struct Resolver<'a> {
    local: HashMap<&'a str, (&'a str, Option<&'a str>)>,
    index: Option<&'a GuidIndex>,
}

impl<'a> Resolver<'a> {
    pub fn new(file: &'a UnityFile, index: Option<&'a GuidIndex>) -> Self {
        let local = file.objects.iter().map(|o| (o.id.as_str(), (o.class.as_str(), o.name.as_deref()))).collect();
        Self { local, index }
    }

    fn reference(&self, file_id: &str, guid: Option<&str>) -> String {
        let guid = guid.filter(|g| !g.is_empty() && g.bytes().any(|b| b != b'0'));
        let Some(guid) = guid else {
            if file_id == "0" {
                return "None".into();
            }
            return match self.local.get(file_id) {
                Some((class, Some(name))) => format!("{name} ({class})"),
                Some((class, None)) => format!("{class} #{file_id}"),
                None => format!("#{file_id}"),
            };
        };
        if let Some(name) = builtin_name(guid, file_id) {
            return format!("{name} (built-in)");
        }
        if guid == crate::BUILTIN_DEFAULT || guid == crate::BUILTIN_EXTRA {
            return format!("Built-in resource #{file_id}");
        }
        match self.index.and_then(|i| i.path(guid)) {
            Some(path) if is_main(file_id) => path.to_string(),
            Some(path) => format!("{path} › #{file_id}"),
            None => format!("Unknown asset ({guid})"),
        }
    }
}

/// Main objects of an asset have the ID `classId * 100000`; others are sub-assets.
fn is_main(file_id: &str) -> bool {
    file_id.parse::<u64>().is_ok_and(|id| id != 0 && id % 100_000 == 0)
}

pub fn flatten(value: &Value, res: &Resolver, out: &mut Vec<Flat>) {
    walk(value, "", res, out);
}

fn join(path: &str, key: &str) -> String {
    if path.is_empty() {
        key.to_string()
    } else {
        format!("{path}.{key}")
    }
}

fn walk(value: &Value, path: &str, res: &Resolver, out: &mut Vec<Flat>) {
    match value {
        Value::Scalar(s) => out.push(Flat { path: path.into(), raw: s.clone(), shown: None }),
        Value::Map(m) => {
            if let Some(flat) = compact(m, res) {
                out.push(Flat { path: path.into(), ..flat });
            } else if m.is_empty() {
                out.push(Flat { path: path.into(), raw: String::new(), shown: None });
            } else {
                for (k, v) in m {
                    walk(v, &join(path, k), res, out);
                }
            }
        }
        Value::Seq(items) => {
            if items.len() <= MAX_JOINED && items.iter().all(|v| matches!(v, Value::Scalar(_))) {
                let raw = items.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ");
                out.push(Flat { path: path.into(), raw, shown: None });
            } else if let Some(keys) = named_entries(items) {
                for ((key, v), _) in keys.into_iter().zip(items) {
                    walk(v, &join(path, key), res, out);
                }
            } else {
                for (i, v) in items.iter().enumerate() {
                    walk(v, &format!("{path}[{i}]"), res, out);
                }
            }
        }
    }
}

/// `- _Glossiness: 0.65` lists (material properties, string tag maps): one
/// single-key map per item, all keys distinct.
fn named_entries(items: &[Value]) -> Option<Vec<(&str, &Value)>> {
    let mut seen = HashSet::new();
    items
        .iter()
        .map(|v| match v {
            Value::Map(m) if m.len() == 1 && seen.insert(m[0].0.as_str()) => Some((m[0].0.as_str(), &m[0].1)),
            _ => None,
        })
        .collect()
}

/// References, vectors and colors as one value.
fn compact(m: &[(String, Value)], res: &Resolver) -> Option<Flat> {
    let keys: Vec<&str> = m.iter().map(|(k, _)| k.as_str()).collect();
    let scalars: Option<Vec<&str>> = m.iter().map(|(_, v)| v.as_str()).collect();
    let scalars = scalars?;
    if keys.first() == Some(&"fileID") && keys.iter().all(|k| matches!(*k, "fileID" | "guid" | "type")) {
        let file_id = scalars[0];
        let guid = keys.iter().position(|k| *k == "guid").map(|i| scalars[i]);
        let raw = match guid {
            Some(g) => format!("{{fileID: {file_id}, guid: {g}}}"),
            None => format!("{{fileID: {file_id}}}"),
        };
        return Some(Flat { path: String::new(), raw, shown: Some(res.reference(file_id, guid)) });
    }
    let raw = match keys.as_slice() {
        ["x", "y"] | ["x", "y", "z"] | ["x", "y", "z", "w"] => format!("({})", scalars.join(", ")),
        ["r", "g", "b", "a"] => format!("RGBA({})", scalars.join(", ")),
        _ => return None,
    };
    Some(Flat { path: String::new(), raw, shown: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn material_properties_by_name() {
        let f = crate::read(
            b"--- !u!21 &2100000\nMaterial:\n  m_Name: M\n  m_Shader: {fileID: 46, guid: 0000000000000000f000000000000000, type: 0}\n  m_SavedProperties:\n    m_TexEnvs:\n    - _MainTex:\n        m_Texture: {fileID: 2800000, guid: dfafe25dff18b4e4e8f65fae43c7a200, type: 3}\n        m_Scale: {x: 1, y: 1}\n    m_Floats:\n    - _Glossiness: 0.5\n    m_Colors:\n    - _Color: {r: 1, g: 0.5, b: 0, a: 1}\n",
            "M.mat",
        )
        .unwrap();
        let mut idx = GuidIndex::default();
        idx.insert("dfafe25dff18b4e4e8f65fae43c7a200", "Assets/T_Wall.png");
        let res = Resolver::new(&f, Some(&idx));
        let mut out = Vec::new();
        flatten(&f.objects[0].value, &res, &mut out);
        let get = |p: &str| out.iter().find(|f| f.path == p).map(|f| f.display().to_string());
        assert_eq!(get("m_Shader").as_deref(), Some("Standard (built-in)"));
        assert_eq!(get("m_SavedProperties.m_TexEnvs._MainTex.m_Texture").as_deref(), Some("Assets/T_Wall.png"));
        assert_eq!(get("m_SavedProperties.m_TexEnvs._MainTex.m_Scale").as_deref(), Some("(1, 1)"));
        assert_eq!(get("m_SavedProperties.m_Floats._Glossiness").as_deref(), Some("0.5"));
        assert_eq!(get("m_SavedProperties.m_Colors._Color").as_deref(), Some("RGBA(1, 0.5, 0, 1)"));
    }
}
