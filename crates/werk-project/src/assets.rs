//! Asset manifests: `.werk/assets/<slug>.toml`.
//!
//! An asset is a named group of files (Unreal packages, Unity assets, source
//! files, ...) that is versioned as a whole. The manifest says which files
//! belong to it; versions themselves live in git (see `werk-assets`).
//!
//! Identity and name are separate: `id` is a ULID that never changes and is
//! what versions, includes and locks refer to. `name` is free to change, and
//! the file name is only a slug of the name so the folder stays readable.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Result, DIR};

/// Folder (inside [`DIR`]) holding one manifest per asset.
pub const ASSETS_DIR: &str = "assets";

/// Repo-relative path of the manifest folder, with forward slashes.
pub fn assets_dir_rel() -> String {
    format!("{DIR}/{ASSETS_DIR}")
}

pub fn assets_dir(root: &Path) -> PathBuf {
    root.join(DIR).join(ASSETS_DIR)
}

/// Contents of one asset manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AssetManifest {
    /// ULID, assigned once and never changed.
    pub id: String,
    /// Display name, free to change.
    pub name: String,
    /// character | prop | environment | material | vfx | level | other (free text is kept).
    #[serde(rename = "type", default = "default_kind")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// Repo-relative paths, folders or glob patterns (`*`, `?`, `**`).
    #[serde(default)]
    pub members: Vec<String>,
    /// Ids of other assets this one is composed of.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub includes: Vec<String>,
    /// Repo-relative image (or .uasset) used as the asset's picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<String>,
}

fn default_kind() -> String {
    "other".into()
}

/// A manifest together with where it lives.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AssetEntry {
    /// Repo-relative path of the manifest, e.g. `.werk/assets/hero.toml`.
    pub path: String,
    pub manifest: AssetManifest,
}

/// Parses a manifest file's text.
pub fn parse(text: &str) -> Result<AssetManifest> {
    Ok(toml::from_str(text)?)
}

/// Serialises a manifest with a short header comment.
pub fn to_text(manifest: &AssetManifest) -> Result<String> {
    Ok(format!(
        "# werk. asset. Commit this file: versions refer to the id, the name may change.\n{}",
        toml::to_string_pretty(manifest)?
    ))
}

/// All manifests in the working copy, sorted by name. Files that do not
/// parse are skipped (and reported in the second list).
pub fn list(root: &Path) -> Result<(Vec<AssetEntry>, Vec<(String, String)>)> {
    let dir = assets_dir(root);
    let mut entries = Vec::new();
    let mut broken = Vec::new();
    let read = match std::fs::read_dir(&dir) {
        Ok(r) => r,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((entries, broken)),
        Err(e) => return Err(e.into()),
    };
    for item in read {
        let item = item?;
        let file = item.file_name().to_string_lossy().into_owned();
        if !file.ends_with(".toml") || !item.file_type()?.is_file() {
            continue;
        }
        let rel = format!("{}/{file}", assets_dir_rel());
        let text = std::fs::read_to_string(item.path())?;
        match parse(&text) {
            Ok(manifest) => entries.push(AssetEntry { path: rel, manifest }),
            Err(e) => broken.push((rel, e.to_string())),
        }
    }
    entries.sort_by(|a, b| a.manifest.name.to_lowercase().cmp(&b.manifest.name.to_lowercase()));
    Ok((entries, broken))
}

/// The manifest with `id` in the working copy.
pub fn find(root: &Path, id: &str) -> Result<Option<AssetEntry>> {
    Ok(list(root)?.0.into_iter().find(|e| e.manifest.id == id))
}

/// Lower-case file-name slug of an asset name: `"Hero Main"` → `hero-main`.
pub fn slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        let c = match c {
            'ä' | 'Ä' => "ae".to_string(),
            'ö' | 'Ö' => "oe".to_string(),
            'ü' | 'Ü' => "ue".to_string(),
            'ß' => "ss".to_string(),
            c if c.is_ascii_alphanumeric() || c == '_' => c.to_ascii_lowercase().to_string(),
            _ => "-".to_string(),
        };
        if c == "-" && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        out.push_str(&c);
    }
    let out = out.trim_end_matches('-').to_string();
    if out.is_empty() { "asset".into() } else { out }
}

/// Repo-relative manifest path for `name` that no other asset uses.
/// `current` is the asset's own path (kept when the slug did not change).
pub fn path_for(root: &Path, name: &str, current: Option<&str>) -> Result<String> {
    let taken: HashSet<String> = list_files(root)?.into_iter().filter(|p| Some(p.as_str()) != current).collect();
    let base = slug(name);
    let mut n = 1;
    loop {
        let file = if n == 1 { format!("{base}.toml") } else { format!("{base}-{n}.toml") };
        let rel = format!("{}/{file}", assets_dir_rel());
        if Some(rel.as_str()) == current || !taken.contains(&rel) {
            return Ok(rel);
        }
        n += 1;
    }
}

fn list_files(root: &Path) -> Result<Vec<String>> {
    match std::fs::read_dir(assets_dir(root)) {
        Ok(read) => Ok(read
            .flatten()
            .map(|e| format!("{}/{}", assets_dir_rel(), e.file_name().to_string_lossy()))
            .collect()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        Err(e) => Err(e.into()),
    }
}

/// Writes a manifest to the repo-relative `path`.
pub fn write(root: &Path, path: &str, manifest: &AssetManifest) -> Result<()> {
    let full = root.join(path);
    if let Some(dir) = full.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = full.with_extension("toml.tmp");
    std::fs::write(&tmp, to_text(manifest)?)?;
    std::fs::rename(tmp, full)?;
    Ok(())
}

/// Normalises a member entry: forward slashes, no leading `./` or `/`, no trailing `/`.
pub fn normalize_member(member: &str) -> String {
    let mut s = member.trim().replace('\\', "/");
    while let Some(rest) = s.strip_prefix("./") {
        s = rest.to_string();
    }
    s.trim_start_matches('/').trim_end_matches('/').to_string()
}

/// A new ULID: 48 bits of milliseconds since the epoch and 80 random bits,
/// in Crockford base32 (26 characters, sortable by creation time).
pub fn new_id() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0);
    // RandomState is seeded from the OS per instance: good enough for ids.
    let mut random = [0u8; 10];
    for (i, chunk) in random.chunks_mut(8).enumerate() {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(millis ^ i as u64);
        h.write_u32(std::process::id());
        let bytes = h.finish().to_be_bytes();
        chunk.copy_from_slice(&bytes[..chunk.len()]);
    }
    let value: u128 = ((millis as u128 & 0xFFFF_FFFF_FFFF) << 80)
        | random.iter().fold(0u128, |acc, b| (acc << 8) | *b as u128);
    const ALPHABET: &[u8; 32] = b"0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    (0..26).rev().map(|i| ALPHABET[((value >> (i * 5)) & 31) as usize] as char).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn manifest(name: &str) -> AssetManifest {
        AssetManifest {
            id: new_id(),
            name: name.into(),
            kind: "character".into(),
            description: None,
            members: vec!["Content/Hero/**".into()],
            includes: vec![],
            thumbnail: None,
        }
    }

    #[test]
    fn ids_are_ulids() {
        let a = new_id();
        let b = new_id();
        assert_eq!(a.len(), 26);
        assert_ne!(a, b);
        assert!(a.chars().all(|c| c.is_ascii_digit() || c.is_ascii_uppercase()));
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("Hero"), "hero");
        assert_eq!(slug("  M_Skin Master! "), "m_skin-master");
        assert_eq!(slug("Größe"), "groesse");
        assert_eq!(slug("???"), "asset");
    }

    #[test]
    fn round_trip_and_unique_paths() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let hero = manifest("Hero");
        let path = path_for(root, &hero.name, None).unwrap();
        assert_eq!(path, ".werk/assets/hero.toml");
        write(root, &path, &hero).unwrap();

        // A second asset with the same slug gets a suffix; the first keeps its file.
        assert_eq!(path_for(root, "hero", None).unwrap(), ".werk/assets/hero-2.toml");
        assert_eq!(path_for(root, "Hero", Some(&path)).unwrap(), path);

        let (entries, broken) = list(root).unwrap();
        assert!(broken.is_empty());
        assert_eq!(entries, vec![AssetEntry { path: path.clone(), manifest: hero.clone() }]);
        assert_eq!(find(root, &hero.id).unwrap().unwrap().manifest, hero);
        let text = std::fs::read_to_string(root.join(&path)).unwrap();
        assert!(text.contains("type = \"character\""), "{text}");
    }

    #[test]
    fn normalizes_members() {
        assert_eq!(normalize_member(".\\Content\\Hero\\"), "Content/Hero");
        assert_eq!(normalize_member("/Assets/**"), "Assets/**");
    }
}
