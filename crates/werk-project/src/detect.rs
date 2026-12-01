//! Finds which engine a repository is built with by reading the engine's own
//! project files.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use crate::model::{Engine, EngineKind};
use crate::relative_to;

/// How deep below the repository root engine projects are looked for
/// (0 = root only). Engine projects often sit in a subfolder of the repo.
const MAX_DEPTH: usize = 2;

/// Folders that never contain the engine project and can be huge.
const SKIP_DIRS: &[&str] = &[
    "node_modules", "Library", "Temp", "Logs", "obj", "Intermediate", "Saved", "Binaries",
    "DerivedDataCache", "target", "Build", "Builds", "Backup", "dist",
];

#[derive(Debug, Clone, Default)]
pub struct DetectOptions {
    /// Read the TouchDesigner build from the .toe file. This runs TouchDesigner's
    /// `toeexpand` tool, so it is only done when setting up or syncing a project.
    pub touchdesigner_version: bool,
}

/// Detects the engine with default (cheap) options.
pub fn detect(root: &Path) -> Option<Engine> {
    detect_with(root, &DetectOptions::default())
}

pub fn detect_with(root: &Path, options: &DetectOptions) -> Option<Engine> {
    let mut found: Vec<(usize, u8, Engine)> = Vec::new();
    scan(root, root, 0, options, &mut found);
    // Shallowest project wins; at equal depth prefer the "heavier" engine,
    // since e.g. an Unreal project may carry a stray .toe for a show control.
    found.sort_by_key(|(depth, rank, _)| (*depth, *rank));
    found.into_iter().next().map(|(_, _, e)| e)
}

fn scan(root: &Path, dir: &Path, depth: usize, options: &DetectOptions, out: &mut Vec<(usize, u8, Engine)>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut subdirs = Vec::new();
    let mut toes = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_str()) {
                subdirs.push(path);
            }
            continue;
        }
        let lower = name.to_ascii_lowercase();
        if lower.ends_with(".uproject") {
            out.push((depth, 0, unreal(root, &path)));
        } else if lower == "project.godot" {
            out.push((depth, 2, godot(root, &path)));
        } else if lower.ends_with(".toe") {
            toes.push(path);
        }
    }
    if dir.join("ProjectSettings").join("ProjectVersion.txt").is_file() {
        out.push((depth, 1, unity(root, dir)));
    }
    if let Some(main) = main_toe(toes) {
        out.push((depth, 3, touchdesigner(root, &main, options)));
    }
    if depth < MAX_DEPTH {
        for sub in subdirs {
            scan(root, &sub, depth + 1, options, out);
        }
    }
}

fn is_version(s: &str) -> bool {
    !s.is_empty() && s.split('.').all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
}

/// `"EngineAssociation": "5.4"`. Source builds store a GUID instead; we keep no version then.
fn unreal(root: &Path, file: &Path) -> Engine {
    let version = std::fs::read_to_string(file)
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get("EngineAssociation")?.as_str().map(str::to_string))
        .filter(|v| is_version(v));
    Engine { kind: EngineKind::Unreal, version, project_file: relative_to(root, file) }
}

/// `m_EditorVersion: 6000.0.23f1` in ProjectSettings/ProjectVersion.txt.
fn unity(root: &Path, dir: &Path) -> Engine {
    let version = std::fs::read_to_string(dir.join("ProjectSettings").join("ProjectVersion.txt"))
        .ok()
        .and_then(|t| {
            t.lines()
                .find_map(|l| l.strip_prefix("m_EditorVersion:"))
                .map(|v| v.trim().to_string())
        })
        .filter(|v| !v.is_empty());
    Engine { kind: EngineKind::Unity, version, project_file: relative_to(root, dir) }
}

/// `config/features=PackedStringArray("4.3", "Forward Plus")` (Godot 4).
fn godot(root: &Path, file: &Path) -> Engine {
    let version = std::fs::read_to_string(file).ok().and_then(|t| {
        let line = t.lines().find(|l| l.trim_start().starts_with("config/features"))?;
        line.split('"').skip(1).step_by(2).find(|s| is_version(s)).map(str::to_string)
    });
    Engine { kind: EngineKind::Godot, version, project_file: relative_to(root, file) }
}

/// TouchDesigner saves incremental copies as `Name.12.toe`; the main file is the one without a number.
fn main_toe(mut toes: Vec<PathBuf>) -> Option<PathBuf> {
    toes.sort();
    let numbered = |p: &PathBuf| {
        let stem = p.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
        stem.rsplit_once('.').is_some_and(|(_, n)| is_version(n))
    };
    toes.iter().find(|p| !numbered(p)).cloned().or_else(|| toes.pop())
}

fn touchdesigner(root: &Path, file: &Path, options: &DetectOptions) -> Engine {
    let version = options.touchdesigner_version.then(|| toe_build(file)).flatten();
    Engine { kind: EngineKind::TouchDesigner, version, project_file: relative_to(root, file) }
}

/// Builds already read, keyed by file and its size/mtime, so the start screen
/// and the project page don't unpack the same .toe again on every refresh.
type BuildCache = HashMap<PathBuf, (u64, Option<SystemTime>, Option<String>)>;
static BUILDS: OnceLock<Mutex<BuildCache>> = OnceLock::new();

fn toe_build(file: &Path) -> Option<String> {
    let meta = std::fs::metadata(file).ok()?;
    let stamp = (meta.len(), meta.modified().ok());
    let cache = BUILDS.get_or_init(Default::default);
    if let Some((len, modified, build)) = cache.lock().ok()?.get(file) {
        if (*len, *modified) == stamp {
            return build.clone();
        }
    }
    let build = toe_build_uncached(file);
    // Without toeexpand nothing can be read; don't remember that, it may get installed.
    if toeexpand().is_some() {
        if let Ok(mut c) = cache.lock() {
            c.insert(file.to_path_buf(), (stamp.0, stamp.1, build.clone()));
        }
    }
    build
}

/// The build ("2025.33230") is only stored inside the compressed .toe, in its
/// `.build` entry. TouchDesigner's `toeexpand` unpacks the file next to itself,
/// so we run it on a copy in a temporary folder of its own (several projects
/// may be read at the same time).
fn toe_build_uncached(file: &Path) -> Option<String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let tool = toeexpand()?;
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("werk-toe-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).ok()?;
    let result = (|| {
        let name = file.file_name()?;
        std::fs::copy(file, tmp.join(name)).ok()?;
        let mut cmd = Command::new(&tool);
        cmd.arg(name).current_dir(&tmp);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        cmd.output().ok()?;
        let mut dir = name.to_os_string();
        dir.push(".dir");
        let build = std::fs::read_to_string(tmp.join(dir).join(".build")).ok()?;
        build.lines().find_map(|l| l.strip_prefix("build ")).map(|v| v.trim().to_string())
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// Locates TouchDesigner's `toeexpand` tool in the default install locations.
fn toeexpand() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        let base = std::env::var_os("ProgramFiles").map(PathBuf::from).unwrap_or_else(|| r"C:\Program Files".into());
        let derivative = base.join("Derivative");
        candidates.push(derivative.join("TouchDesigner").join("bin").join("toeexpand.exe"));
        // Versioned side-by-side installs: "TouchDesigner.2023.11880".
        if let Ok(entries) = std::fs::read_dir(&derivative) {
            let mut dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).collect();
            dirs.sort();
            dirs.reverse();
            candidates.extend(dirs.into_iter().map(|d| d.join("bin").join("toeexpand.exe")));
        }
    }
    #[cfg(target_os = "macos")]
    candidates.push("/Applications/TouchDesigner.app/Contents/MacOS/toeexpand".into());
    candidates.into_iter().find(|p| p.is_file())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(root: &Path, rel: &str, text: &str) {
        let p = root.join(rel);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }

    #[test]
    fn unreal_in_subfolder() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "Game/Moonfall.uproject", r#"{"FileVersion": 3, "EngineAssociation": "5.4"}"#);
        let e = detect(t.path()).unwrap();
        assert_eq!(e.kind, EngineKind::Unreal);
        assert_eq!(e.version.as_deref(), Some("5.4"));
        assert_eq!(e.project_file.as_deref(), Some("Game/Moonfall.uproject"));
    }

    #[test]
    fn unreal_source_build_has_no_version() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "X.uproject", r#"{"EngineAssociation": "{1D2B4E5A-0000-4C3B-9A6F-1234567890AB}"}"#);
        assert_eq!(detect(t.path()).unwrap().version, None);
    }

    #[test]
    fn unity_at_root() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "ProjectSettings/ProjectVersion.txt", "m_EditorVersion: 6000.0.23f1\nm_EditorVersionWithRevision: 6000.0.23f1 (abc)\n");
        let e = detect(t.path()).unwrap();
        assert_eq!(e.kind, EngineKind::Unity);
        assert_eq!(e.version.as_deref(), Some("6000.0.23f1"));
        assert_eq!(e.project_file.as_deref(), Some("."));
    }

    #[test]
    fn godot_features() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "project.godot", "[application]\nconfig/features=PackedStringArray(\"4.3\", \"Forward Plus\")\n");
        let e = detect(t.path()).unwrap();
        assert_eq!((e.kind, e.version.as_deref()), (EngineKind::Godot, Some("4.3")));
    }

    #[test]
    fn touchdesigner_prefers_unnumbered_file() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "Show.48.toe", "");
        write(t.path(), "Show.toe", "");
        write(t.path(), "Backup/Show.1.toe", "");
        let e = detect(t.path()).unwrap();
        assert_eq!(e.kind, EngineKind::TouchDesigner);
        assert_eq!(e.project_file.as_deref(), Some("Show.toe"));
    }

    #[test]
    fn shallow_project_wins_and_skip_dirs_are_ignored() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "ProjectSettings/ProjectVersion.txt", "m_EditorVersion: 2022.3.40f1\n");
        write(t.path(), "Tools/Remote/Ctrl.toe", "");
        write(t.path(), "node_modules/x/project.godot", "");
        assert_eq!(detect(t.path()).unwrap().kind, EngineKind::Unity);
    }

    #[test]
    fn nothing_found() {
        let t = tempfile::tempdir().unwrap();
        write(t.path(), "README.md", "hi");
        assert!(detect(t.path()).is_none());
    }
}

/// Runs against a real TouchDesigner project:
/// `WERK_TD_PROJECT=D:\path\to\project cargo test -p werk-project -- --ignored`
#[test]
#[ignore]
fn touchdesigner_build_from_real_project() {
    let root = PathBuf::from(std::env::var("WERK_TD_PROJECT").expect("set WERK_TD_PROJECT"));
    let e = detect_with(&root, &DetectOptions { touchdesigner_version: true }).unwrap();
    println!("{e:?}");
    assert!(e.version.is_some_and(|v| v.starts_with("20")));
}
