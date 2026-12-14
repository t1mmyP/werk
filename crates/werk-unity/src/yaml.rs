//! Scanning Unity text assets: GUIDs, references and YAML documents.

use serde::Serialize;

/// A reference to another file (or to an object inside one).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reference {
    /// 32 lowercase hex digits.
    pub guid: String,
    /// The object inside that file, when written next to the GUID
    /// (`{fileID: 10202, guid: …}` is the built-in cube mesh).
    pub file_id: Option<i64>,
}

/// GUIDs Unity uses for its built-in resources (`0000000000000000e000…`,
/// `…f000…`): default meshes, materials, shaders. They have no file.
pub fn is_builtin(guid: &str) -> bool {
    guid.starts_with("0000000000000000")
}

/// No NUL byte near the start: a text asset rather than one saved as binary
/// ("Asset Serialization: Mixed / Force Binary") or a Git LFS download.
pub fn is_text(bytes: &[u8]) -> bool {
    !bytes[..bytes.len().min(8192)].contains(&0)
}

fn is_hex(b: u8) -> bool {
    b.is_ascii_hexdigit()
}

/// 32 hex digits starting at `at`, not followed by another one.
fn guid_at(bytes: &[u8], at: usize) -> Option<String> {
    let end = at + 32;
    if end > bytes.len() || !bytes[at..end].iter().all(|&b| is_hex(b)) || bytes.get(end).is_some_and(|&b| is_hex(b)) {
        return None;
    }
    Some(String::from_utf8_lossy(&bytes[at..end]).to_ascii_lowercase())
}

/// The GUID a `.meta` file gives its file (`guid: 3f1a…` near the top).
pub fn meta_guid(text: &str) -> Option<String> {
    text.lines().take(16).find_map(|line| {
        let rest = line.trim_start().strip_prefix("guid:")?.trim_start();
        guid_at(rest.as_bytes(), 0)
    })
}

/// The `fileID: <n>` before `at` on the same line, as in `{fileID: 2100000, guid: …}`.
fn file_id_before(text: &str, at: usize) -> Option<i64> {
    let line_start = text[..at].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let line = &text[line_start..at];
    let rest = &line[line.rfind("fileID")? + "fileID".len()..];
    let rest = rest.trim_start_matches(['"', '\\', ':', ' ']);
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '-')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

/// Every GUID the text names, in order of first appearance, without
/// duplicates and without the all-zero GUID (Unity's "none").
///
/// Finds `guid: …` (YAML), `"guid": "…"` and `\"guid\":\"…\"` (JSON, also
/// escaped inside JSON strings as Shader Graph does) and `GUID:…` (assembly
/// definitions). Case of the key does not matter.
pub fn references(text: &str) -> Vec<Reference> {
    let bytes = text.as_bytes();
    let mut out: Vec<Reference> = Vec::new();
    let mut from = 0;
    while let Some(pos) = find_ci(&bytes[from..], b"guid") {
        let key = from + pos;
        from = key + 4;
        // A key on its own: `m_Guid`/`assetGUID` would be fine too, but not `guids` lists or words like `guide`.
        let mut at = from;
        let mut colon = false;
        while let Some(&b) = bytes.get(at) {
            match b {
                b':' => colon = true,
                b'"' | b'\\' | b' ' | b'\t' => {}
                _ => break,
            }
            at += 1;
        }
        if !colon {
            continue;
        }
        let Some(guid) = guid_at(bytes, at) else { continue };
        from = at + 32;
        if guid.bytes().all(|b| b == b'0') {
            continue;
        }
        let r = Reference { file_id: file_id_before(text, key), guid };
        if !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

fn find_ci(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w.eq_ignore_ascii_case(needle))
}

/// One YAML document of a Unity text asset: `--- !u!<class_id> &<file_id>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Document<'a> {
    /// Unity's class id: 1 GameObject, 4 Transform, 23 MeshRenderer, 1001 PrefabInstance, …
    pub class_id: u32,
    /// The object's id inside the file.
    pub file_id: i64,
    /// Only a stub that stands for an object of a prefab instance.
    pub stripped: bool,
    /// The type name on the document's first line (`GameObject`).
    pub type_name: &'a str,
    /// The document's text after the header line.
    pub body: &'a str,
}

/// The YAML documents of a Unity text asset, in file order. Lines before the
/// first document (`%YAML 1.1`, `%TAG …`) are skipped.
pub fn documents(text: &str) -> Vec<Document<'_>> {
    let mut heads = Vec::new();
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        if let Some(head) = parse_header(line.trim_end()) {
            heads.push((offset, offset + line.len(), head));
        }
        offset += line.len();
    }
    let mut out = Vec::with_capacity(heads.len());
    for (i, &(_, body_start, (class_id, file_id, stripped))) in heads.iter().enumerate() {
        let body_end = heads.get(i + 1).map(|h| h.0).unwrap_or(text.len());
        let body = &text[body_start..body_end];
        let type_name = body.lines().next().unwrap_or("").trim().trim_end_matches(':');
        out.push(Document { class_id, file_id, stripped, type_name, body });
    }
    out
}

/// `--- !u!4 &1234 stripped` → (4, 1234, true).
fn parse_header(line: &str) -> Option<(u32, i64, bool)> {
    let rest = line.strip_prefix("--- !u!")?;
    let (class, rest) = rest.split_once(" &")?;
    let mut parts = rest.split_whitespace();
    let file_id = parts.next()?.parse().ok()?;
    let stripped = parts.any(|p| p == "stripped");
    Some((class.parse().ok()?, file_id, stripped))
}

#[cfg(test)]
mod tests {
    use super::*;

    const MAT: &str = "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!21 &2100000
Material:
  m_Name: M_Rock
  m_Shader: {fileID: 4800000, guid: 933532a4fcc9baf4fa0491de14d08ed7, type: 3}
  m_SavedProperties:
    m_TexEnvs:
    - _BaseMap:
        m_Texture: {fileID: 2800000, guid: 5B1E2F3A4C5D6E7F8091A2B3C4D5E6F7, type: 3}
    - _BumpMap:
        m_Texture: {fileID: 0}
    - _Detail:
        m_Texture: {fileID: 0, guid: 00000000000000000000000000000000, type: 0}
    - _Again:
        m_Texture: {fileID: 2800000, guid: 5b1e2f3a4c5d6e7f8091a2b3c4d5e6f7, type: 3}
--- !u!114 &-5418649862541614090 stripped
MonoBehaviour:
  m_Script: {fileID: 11500000, guid: d0353a89b1f911e48b9e16bdc9f2e058, type: 3}
";

    #[test]
    fn material_references() {
        let refs = references(MAT);
        let guids: Vec<_> = refs.iter().map(|r| r.guid.as_str()).collect();
        assert_eq!(
            guids,
            ["933532a4fcc9baf4fa0491de14d08ed7", "5b1e2f3a4c5d6e7f8091a2b3c4d5e6f7", "d0353a89b1f911e48b9e16bdc9f2e058"]
        );
        assert_eq!(refs[0].file_id, Some(4800000));
        assert_eq!(refs[2].file_id, Some(11500000));
    }

    #[test]
    fn json_and_asmdef() {
        let graph = r#"{"m_SerializedProperties":[],"m_Texture":"{\"texture\":{\"fileID\":2800000,\"guid\":\"aa0d4e1c8b3f4a2e9c7d6b5a4f3e2d1c\",\"type\":3}}"}"#;
        let refs = references(graph);
        assert_eq!(refs.len(), 1);
        assert_eq!(refs[0].guid, "aa0d4e1c8b3f4a2e9c7d6b5a4f3e2d1c");
        assert_eq!(refs[0].file_id, Some(2800000));

        let asmdef = r#"{"name":"Game","references":["GUID:6055be8ebefd69e48b49212b09b47b2f"],"guide":"no"}"#;
        assert_eq!(references(asmdef)[0].guid, "6055be8ebefd69e48b49212b09b47b2f");
    }

    #[test]
    fn meta() {
        let meta = "fileFormatVersion: 2\nguid: 3f1a2b3c4d5e6f708192a3b4c5d6e7f8\nNativeFormatImporter:\n";
        assert_eq!(meta_guid(meta).as_deref(), Some("3f1a2b3c4d5e6f708192a3b4c5d6e7f8"));
        assert_eq!(meta_guid("fileFormatVersion: 2\n"), None);
        assert!(is_builtin("0000000000000000e000000000000000"));
    }

    #[test]
    fn split_documents() {
        let docs = documents(MAT);
        assert_eq!(docs.len(), 2);
        assert_eq!((docs[0].class_id, docs[0].file_id, docs[0].stripped, docs[0].type_name), (21, 2100000, false, "Material"));
        assert!(docs[0].body.contains("m_Name: M_Rock"));
        assert!(!docs[0].body.contains("MonoBehaviour"));
        assert_eq!((docs[1].class_id, docs[1].file_id, docs[1].stripped), (114, -5418649862541614090, true));
    }

    #[test]
    fn binary() {
        assert!(is_text(MAT.as_bytes()));
        assert!(!is_text(b"\0\0\0\0\x16\0\0\0"));
    }
}
