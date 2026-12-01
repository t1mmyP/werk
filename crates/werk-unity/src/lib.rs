//! Reads Unity's text-serialized assets without the editor.
//!
//! Stage 1 of `docs/plans/unity-integration.md`: splits a file into its
//! objects (`--- !u!<classId> &<fileId>`), reads them with a small YAML reader,
//! resolves references (`{fileID, guid, type}`) to asset paths through a
//! [`GuidIndex`] and compares two versions property by property.
//!
//! Everything here only reads; binary or broken files produce an [`Error`],
//! never a panic.

mod diff;
mod flatten;
mod guid;
pub mod yaml;

use serde::Serialize;

pub use diff::{compare, ChangeStatus, ObjectDiff, PropertyChange, UnityDiff};
pub use guid::{builtin_name, guid_of, GuidIndex, BUILTIN_DEFAULT, BUILTIN_EXTRA};
pub use yaml::Value;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("binary file – set Asset Serialization to “Force Text” in the Unity project settings to compare it")]
    Binary,
    #[error("not a Unity YAML file")]
    NotYaml,
}

pub type Result<T> = std::result::Result<T, Error>;

/// One object stored in the file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Object {
    /// Local file ID, unique within the file and stable across saves.
    /// `"meta"` for the single document of a `.meta` file.
    pub id: String,
    /// Unity class ID (`21` = Material, `1` = GameObject, …); `None` for `.meta` files.
    pub class_id: Option<u32>,
    /// `Material`, `GameObject`, `MonoBehaviour`, `TextureImporter`, …
    pub class: String,
    /// Placeholder for an object that lives in a prefab (`stripped`).
    pub stripped: bool,
    /// `m_Name`, or the name of the GameObject a component belongs to.
    pub name: Option<String>,
    #[serde(skip)]
    pub value: Value,
}

/// A parsed Unity file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityFile {
    /// What the file is: `Material`, `Scene`, `Prefab`, `TextureImporter`, …
    pub main_class: Option<String>,
    pub main_name: Option<String>,
    /// For `.meta` files: the asset's GUID.
    pub guid: Option<String>,
    pub objects: Vec<Object>,
    pub warnings: Vec<String>,
}

impl UnityFile {
    pub fn object(&self, id: &str) -> Option<&Object> {
        self.objects.iter().find(|o| o.id == id)
    }
}

/// Reads a Unity YAML file. `file_name` (or path) decides how the file is
/// labelled (`.unity` → Scene, `.prefab` → Prefab).
pub fn read(data: &[u8], file_name: &str) -> Result<UnityFile> {
    let head = &data[..data.len().min(8000)];
    if head.contains(&0) {
        return Err(Error::Binary);
    }
    let text = String::from_utf8_lossy(data);
    let ext = file_name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();

    let mut warnings = Vec::new();
    let mut objects = if text.contains("\n--- !u!") || text.starts_with("--- !u!") {
        documents(&text, &mut warnings)
    } else if ext == "meta" || text.trim_start().starts_with("fileFormatVersion:") {
        vec![meta_object(&text)]
    } else if text.trim_start().starts_with("%YAML") {
        Vec::new()
    } else {
        return Err(Error::NotYaml);
    };
    name_components(&mut objects);

    let guid = (ext == "meta").then(|| guid_of(&text)).flatten();
    let main = main_object(&objects);
    let main_class = match ext.as_str() {
        "unity" => Some("Scene".to_string()),
        "prefab" => Some("Prefab".to_string()),
        _ => main.map(|o| o.class.clone()),
    };
    let main_name = match ext.as_str() {
        "unity" | "meta" => None,
        _ => main.and_then(|o| o.name.clone()),
    };
    Ok(UnityFile { main_class, main_name, guid, objects, warnings })
}

/// Splits `--- !u!21 &2100000 [stripped]` documents.
fn documents(text: &str, warnings: &mut Vec<String>) -> Vec<Object> {
    let mut out = Vec::new();
    let mut header: Option<&str> = None;
    let mut start = 0;
    let mut pos = 0;
    let mut flush = |header: Option<&str>, body: &str, out: &mut Vec<Object>| {
        let Some(h) = header else { return };
        match document(h, body) {
            Some(o) => out.push(o),
            None => warnings.push(format!("could not read “{}”", h.trim())),
        }
    };
    for line in text.split_inclusive('\n') {
        if line.starts_with("--- ") {
            flush(header, &text[start..pos], &mut out);
            header = Some(line);
            start = pos + line.len();
        }
        pos += line.len();
    }
    flush(header, &text[start..], &mut out);
    out
}

fn document(header: &str, body: &str) -> Option<Object> {
    let mut class_id = None;
    let mut id = None;
    let mut stripped = false;
    for part in header.split_whitespace().skip(1) {
        if let Some(c) = part.strip_prefix("!u!") {
            class_id = c.parse().ok();
        } else if let Some(i) = part.strip_prefix('&') {
            id = Some(i.to_string());
        } else if part == "stripped" {
            stripped = true;
        }
    }
    let id = id?;
    let parsed = yaml::parse(body);
    let (class, value) = match parsed {
        Value::Map(mut m) if m.len() == 1 => m.pop().unwrap(),
        other => (String::new(), other),
    };
    let name = value.get("m_Name").and_then(Value::as_str).filter(|n| !n.is_empty()).map(str::to_string);
    Some(Object { id, class_id, class, stripped, name, value })
}

/// A `.meta` file is one plain YAML document: GUID plus one importer section.
fn meta_object(text: &str) -> Object {
    let value = yaml::parse(text);
    let class = match &value {
        Value::Map(m) => m
            .iter()
            .find(|(k, v)| matches!(v, Value::Map(_)) && k.ends_with("Importer"))
            .map(|(k, _)| k.clone()),
        _ => None,
    };
    Object {
        id: "meta".into(),
        class_id: None,
        class: class.unwrap_or_else(|| "Meta".into()),
        stripped: false,
        name: None,
        value,
    }
}

/// Components have no name of their own; they show their GameObject's.
fn name_components(objects: &mut [Object]) {
    let names: std::collections::HashMap<String, String> =
        objects.iter().filter_map(|o| Some((o.id.clone(), o.name.clone()?))).collect();
    for o in objects.iter_mut().filter(|o| o.name.is_none()) {
        let go = o.value.get("m_GameObject").and_then(|r| r.get("fileID")).and_then(Value::as_str);
        if let Some(n) = go.and_then(|id| names.get(id)) {
            o.name = Some(n.clone());
        }
    }
}

/// The asset's main object: Unity gives it the ID `classId * 100000`.
fn main_object(objects: &[Object]) -> Option<&Object> {
    objects
        .iter()
        .find(|o| o.class_id.is_some_and(|c| o.id == (c as u64 * 100_000).to_string()))
        .or_else(|| objects.iter().find(|o| !o.stripped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_files_are_reported() {
        assert!(matches!(read(b"UnityFS\0\0\x07", "x.asset"), Err(Error::Binary)));
    }

    #[test]
    fn documents_with_stripped_and_negative_ids() {
        let f = read(
            b"%YAML 1.1\n%TAG !u! tag:unity3d.com,2011:\n--- !u!1 &-123\nGameObject:\n  m_Name: Door\n--- !u!4 &5 stripped\nTransform:\n  m_GameObject: {fileID: -123}\n",
            "Door.prefab",
        )
        .unwrap();
        assert_eq!(f.objects.len(), 2);
        assert_eq!(f.objects[0].id, "-123");
        assert_eq!(f.objects[0].class, "GameObject");
        assert!(f.objects[1].stripped);
        assert_eq!(f.objects[1].name.as_deref(), Some("Door"));
        assert_eq!(f.main_class.as_deref(), Some("Prefab"));
    }
}
