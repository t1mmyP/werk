//! Finds an image that can represent the project on the start screen.

use std::path::{Path, PathBuf};

use crate::model::{Engine, EngineKind, ProjectFile};
use crate::DIR;

const EXTENSIONS: &[&str] = &["png", "svg", "jpg", "jpeg", "webp", "ico"];
const NAMES: &[&str] = &["icon", "logo", "favicon", "app-icon", "appicon"];
const FOLDERS: &[&str] = &[
    "", ".github", "assets", "Assets", "docs", "images", "media", "resources",
    // App icons of Tauri / Electron projects.
    "icons", "app/icons", "src-tauri/icons", "build",
];

/// Icon lookup order:
/// 1. `project.icon` from `.werk/project.toml`
/// 2. `.werk/icon.*`
/// 3. the engine's own project picture (Unreal `<Name>.png` next to the
///    .uproject, Godot `config/icon`)
/// 4. common file names (`icon.*`, `logo.*`, ...) in the root and usual folders
pub fn find_icon(root: &Path, file: Option<&ProjectFile>, engine: Option<&Engine>) -> Option<PathBuf> {
    if let Some(p) = file.and_then(|f| f.project.icon.as_deref()).map(|rel| root.join(rel)) {
        if p.is_file() {
            return Some(p);
        }
    }
    if let Some(p) = first_named(&root.join(DIR), &["icon"]) {
        return Some(p);
    }
    if let Some(p) = engine.and_then(|e| engine_icon(root, e)) {
        return Some(p);
    }
    FOLDERS.iter().find_map(|f| first_named(&root.join(f), NAMES))
}

fn first_named(dir: &Path, names: &[&str]) -> Option<PathBuf> {
    names
        .iter()
        .flat_map(|n| EXTENSIONS.iter().map(move |e| dir.join(format!("{n}.{e}"))))
        .find(|p| p.is_file())
}

fn engine_icon(root: &Path, engine: &Engine) -> Option<PathBuf> {
    let project = root.join(engine.project_file.as_deref()?);
    match engine.kind {
        // Unreal saves the Project Browser thumbnail as <Name>.png next to the .uproject.
        EngineKind::Unreal => Some(project.with_extension("png")).filter(|p| p.is_file()),
        EngineKind::Godot => godot_icon(&project),
        // Unity keeps its default icon as an asset referenced by GUID; not resolved yet.
        EngineKind::Unity | EngineKind::TouchDesigner | EngineKind::Generic => None,
    }
}

/// `config/icon="res://icon.svg"`, relative to the folder holding project.godot.
fn godot_icon(project_godot: &Path) -> Option<PathBuf> {
    let text = std::fs::read_to_string(project_godot).ok()?;
    let line = text.lines().find(|l| l.trim_start().starts_with("config/icon"))?;
    let res = line.split('"').nth(1)?.strip_prefix("res://")?;
    Some(project_godot.parent()?.join(res)).filter(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{ProjectSection, SCHEMA};
    use std::fs;

    fn touch(root: &Path, rel: &str) -> PathBuf {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(&p, "x").unwrap();
        p
    }

    #[test]
    fn explicit_icon_beats_everything() {
        let t = tempfile::tempdir().unwrap();
        touch(t.path(), "logo.png");
        let mine = touch(t.path(), "art/mine.png");
        let file = ProjectFile {
            schema: SCHEMA,
            project: ProjectSection { name: None, icon: Some("art/mine.png".into()) },
            engine: None,
        };
        assert_eq!(find_icon(t.path(), Some(&file), None), Some(mine));
    }

    #[test]
    fn unreal_thumbnail() {
        let t = tempfile::tempdir().unwrap();
        touch(t.path(), "Game/Moonfall.uproject");
        let png = touch(t.path(), "Game/Moonfall.png");
        let engine = Engine { kind: EngineKind::Unreal, version: None, project_file: Some("Game/Moonfall.uproject".into()) };
        assert_eq!(find_icon(t.path(), None, Some(&engine)), Some(png));
    }

    #[test]
    fn godot_config_icon() {
        let t = tempfile::tempdir().unwrap();
        fs::write(t.path().join("project.godot"), "config/icon=\"res://art/icon.svg\"\n").unwrap();
        let svg = touch(t.path(), "art/icon.svg");
        let engine = Engine { kind: EngineKind::Godot, version: None, project_file: Some("project.godot".into()) };
        assert_eq!(find_icon(t.path(), None, Some(&engine)), Some(svg));
    }

    #[test]
    fn generic_names() {
        let t = tempfile::tempdir().unwrap();
        let logo = touch(t.path(), ".github/logo.svg");
        assert_eq!(find_icon(t.path(), None, None), Some(logo));
        assert_eq!(find_icon(tempfile::tempdir().unwrap().path(), None, None), None);
    }
}
