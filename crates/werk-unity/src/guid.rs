//! Maps asset GUIDs to paths by reading the `.meta` files of a Unity project.

use std::collections::HashMap;
use std::io::Read;
use std::path::Path;

/// GUID → asset path relative to the Unity project (`Assets/…`, `Packages/…`).
#[derive(Debug, Default, Clone)]
pub struct GuidIndex {
    paths: HashMap<String, String>,
}

/// Unity's built-in resource files, referenced without a `.meta`.
pub const BUILTIN_DEFAULT: &str = "0000000000000000e000000000000000";
pub const BUILTIN_EXTRA: &str = "0000000000000000f000000000000000";

impl GuidIndex {
    /// Reads every `.meta` below `Assets/` and `Packages/` of `project` and the
    /// downloaded packages in `Library/PackageCache` (shown as `Packages/<name>/…`).
    pub fn scan(project: &Path) -> Self {
        let mut index = Self::default();
        index.scan_dir(&project.join("Assets"), "Assets");
        index.scan_dir(&project.join("Packages"), "Packages");
        if let Ok(entries) = std::fs::read_dir(project.join("Library").join("PackageCache")) {
            for e in entries.flatten() {
                let name = e.file_name().to_string_lossy().into_owned();
                // `com.unity.render-pipelines.universal@04369b574bc4`
                let package = name.split('@').next().unwrap_or(&name).to_string();
                index.scan_dir(&e.path(), &format!("Packages/{package}"));
            }
        }
        index
    }

    pub fn len(&self) -> usize {
        self.paths.len()
    }

    pub fn is_empty(&self) -> bool {
        self.paths.is_empty()
    }

    pub fn insert(&mut self, guid: impl Into<String>, path: impl Into<String>) {
        self.paths.insert(guid.into(), path.into());
    }

    pub fn path(&self, guid: &str) -> Option<&str> {
        self.paths.get(guid).map(String::as_str)
    }

    fn scan_dir(&mut self, dir: &Path, prefix: &str) {
        let Ok(entries) = std::fs::read_dir(dir) else { return };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            // Unity ignores hidden folders and folders ending in `~`.
            if name.starts_with('.') || name.ends_with('~') {
                continue;
            }
            let Ok(kind) = e.file_type() else { continue };
            if kind.is_dir() {
                self.scan_dir(&e.path(), &format!("{prefix}/{name}"));
            } else if let Some(asset) = name.strip_suffix(".meta") {
                if let Some(guid) = read_guid(&e.path()) {
                    self.paths.insert(guid, format!("{prefix}/{asset}"));
                }
            }
        }
    }
}

/// The `guid:` line near the top of a `.meta` file.
fn read_guid(path: &Path) -> Option<String> {
    let mut head = [0u8; 256];
    let mut f = std::fs::File::open(path).ok()?;
    let n = f.read(&mut head).ok()?;
    guid_of(&String::from_utf8_lossy(&head[..n]))
}

/// GUID from the text of a `.meta` file.
pub fn guid_of(meta: &str) -> Option<String> {
    meta.lines()
        .find_map(|l| l.strip_prefix("guid:"))
        .map(|g| g.trim().to_string())
        .filter(|g| g.len() == 32 && g.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// Names for well-known objects in Unity's built-in resource files.
pub fn builtin_name(guid: &str, file_id: &str) -> Option<&'static str> {
    let name = match (guid, file_id) {
        (BUILTIN_DEFAULT, "10202") => "Cube",
        (BUILTIN_DEFAULT, "10206") => "Cylinder",
        (BUILTIN_DEFAULT, "10207") => "Sphere",
        (BUILTIN_DEFAULT, "10208") => "Capsule",
        (BUILTIN_DEFAULT, "10209") => "Plane",
        (BUILTIN_DEFAULT, "10210") => "Quad",
        (BUILTIN_EXTRA, "45") => "Standard (Specular setup)",
        (BUILTIN_EXTRA, "46") => "Standard",
        (BUILTIN_EXTRA, "10303") => "Default-Material",
        (BUILTIN_EXTRA, "10755") => "Unlit/Color",
        _ => return None,
    };
    Some(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_assets_and_package_cache() {
        let t = tempfile::tempdir().unwrap();
        let w = |rel: &str, text: &str| {
            let p = t.path().join(rel);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        };
        w("Assets/Textures/T_Wall.png.meta", "fileFormatVersion: 2\nguid: dfafe25dff18b4e4e8f65fae43c7a200\nTextureImporter:\n");
        w("Assets/Hidden~/X.png.meta", "fileFormatVersion: 2\nguid: 11111111111111111111111111111111\n");
        w(
            "Library/PackageCache/com.unity.render-pipelines.universal@04369b574bc4/Shaders/Lit.shader.meta",
            "fileFormatVersion: 2\nguid: 933532a4fcc9baf4fa0491de14d08ed7\n",
        );
        let idx = GuidIndex::scan(t.path());
        assert_eq!(idx.path("dfafe25dff18b4e4e8f65fae43c7a200"), Some("Assets/Textures/T_Wall.png"));
        assert_eq!(
            idx.path("933532a4fcc9baf4fa0491de14d08ed7"),
            Some("Packages/com.unity.render-pipelines.universal/Shaders/Lit.shader")
        );
        assert_eq!(idx.path("11111111111111111111111111111111"), None);
    }
}
