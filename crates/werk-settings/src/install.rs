//! Finds installed program versions in their default install locations.

use std::path::{Path, PathBuf};

use werk_project::EngineKind;

use crate::model::Installation;

/// Installations of `kind` found on this machine, newest version first.
pub fn detect(kind: EngineKind) -> Vec<Installation> {
    let mut found: Vec<(Option<String>, PathBuf)> = match kind {
        EngineKind::Unity => unity(),
        EngineKind::Unreal => unreal(),
        EngineKind::TouchDesigner => touchdesigner(),
        EngineKind::Godot | EngineKind::Generic => Vec::new(),
    };
    found.sort_by(|a, b| compare_versions(b.0.as_deref(), a.0.as_deref()));
    found.dedup_by(|a, b| a.1 == b.1);
    found
        .into_iter()
        .map(|(version, path)| Installation {
            id: id_for(&path),
            version,
            path: path.display().to_string(),
            detected: true,
        })
        .collect()
}

/// Stable id for a detected install, so hiding/default selection survive rescans.
pub fn id_for(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    format!("path:{}", if cfg!(windows) { s.to_lowercase() } else { s })
}

/// Guesses the version from an executable picked by hand (folder or file name),
/// e.g. `.../Hub/Editor/6000.0.23f1/Editor/Unity.exe`, `UE_5.4`, `Godot_v4.3-stable_win64.exe`.
pub fn guess_version(path: &Path) -> Option<String> {
    for part in path.iter().rev() {
        let s = part.to_string_lossy();
        if let Some(v) = s.strip_prefix("UE_") {
            return Some(v.to_string());
        }
        if let Some(rest) = s.strip_prefix("Godot_v") {
            return rest.split(['-', '_']).next().map(str::to_string);
        }
        if let Some(rest) = s.strip_prefix("TouchDesigner.") {
            return Some(rest.trim_end_matches(".app").to_string());
        }
        if looks_like_version(&s) {
            return Some(s.into_owned());
        }
    }
    None
}

fn looks_like_version(s: &str) -> bool {
    let first = s.split('.').next().unwrap_or("");
    s.contains('.') && !first.is_empty() && first.chars().all(|c| c.is_ascii_digit())
}

/// Orders "6000.0.23f1" > "2022.3.40f1", "5.10" > "5.4"; unknown versions last.
pub fn compare_versions(a: Option<&str>, b: Option<&str>) -> std::cmp::Ordering {
    fn parts(v: &str) -> Vec<u64> {
        v.split(|c: char| !c.is_ascii_digit()).filter(|p| !p.is_empty()).filter_map(|p| p.parse().ok()).collect()
    }
    match (a, b) {
        (Some(a), Some(b)) => parts(a).cmp(&parts(b)),
        (Some(_), None) => std::cmp::Ordering::Greater,
        (None, Some(_)) => std::cmp::Ordering::Less,
        (None, None) => std::cmp::Ordering::Equal,
    }
}

fn subdirs(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .map(|e| e.flatten().map(|e| e.path()).filter(|p| p.is_dir()).collect())
        .unwrap_or_default()
}

fn name_of(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

#[cfg(windows)]
fn program_files() -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = ["ProgramFiles", "ProgramW6432"]
        .iter()
        .filter_map(|k| std::env::var_os(k).map(PathBuf::from))
        .collect();
    v.push(r"C:\Program Files".into());
    v.sort();
    v.dedup();
    v
}

fn home() -> Option<PathBuf> {
    std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }).map(PathBuf::from)
}

/// Unity Hub installs each editor in `<Hub>/Editor/<version>/`.
fn unity() -> Vec<(Option<String>, PathBuf)> {
    let mut editor_roots: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        editor_roots.extend(program_files().into_iter().map(|p| p.join("Unity").join("Hub").join("Editor")));
        // Custom location chosen in Unity Hub ("secondaryInstallPath.json" holds a JSON string).
        if let Some(appdata) = std::env::var_os("APPDATA") {
            let f = PathBuf::from(appdata).join("UnityHub").join("secondaryInstallPath.json");
            if let Some(p) = std::fs::read_to_string(f).ok().and_then(|t| serde_json::from_str::<String>(&t).ok()) {
                if !p.trim().is_empty() {
                    editor_roots.push(p.into());
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    editor_roots.push("/Applications/Unity/Hub/Editor".into());
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Some(h) = home() {
        editor_roots.push(h.join("Unity").join("Hub").join("Editor"));
    }
    let _ = home;

    let mut out = Vec::new();
    for root in editor_roots {
        for dir in subdirs(&root) {
            let exe = if cfg!(windows) {
                dir.join("Editor").join("Unity.exe")
            } else if cfg!(target_os = "macos") {
                dir.join("Unity.app")
            } else {
                dir.join("Editor").join("Unity")
            };
            if exe.exists() {
                out.push((Some(name_of(&dir)), exe));
            }
        }
    }
    out
}

/// Epic launcher installs: `<Epic Games>/UE_5.4/`, also listed in LauncherInstalled.dat.
fn unreal() -> Vec<(Option<String>, PathBuf)> {
    let mut roots: Vec<PathBuf> = Vec::new();
    #[cfg(windows)]
    {
        roots.extend(program_files().into_iter().map(|p| p.join("Epic Games")));
        let dat = PathBuf::from(r"C:\ProgramData\Epic\UnrealEngineLauncher\LauncherInstalled.dat");
        if let Some(v) = std::fs::read_to_string(dat).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) {
            for item in v.get("InstallationList").and_then(|l| l.as_array()).into_iter().flatten() {
                if let Some(loc) = item.get("InstallLocation").and_then(|l| l.as_str()) {
                    if let Some(parent) = Path::new(loc).parent() {
                        roots.push(parent.to_path_buf());
                    }
                }
            }
        }
    }
    #[cfg(target_os = "macos")]
    roots.push("/Users/Shared/Epic Games".into());
    roots.sort();
    roots.dedup();

    let mut out = Vec::new();
    for root in roots {
        for dir in subdirs(&root) {
            let name = name_of(&dir);
            let Some(version) = name.strip_prefix("UE_") else { continue };
            let bin = dir.join("Engine").join("Binaries");
            let exe = if cfg!(windows) {
                bin.join("Win64").join("UnrealEditor.exe")
            } else if cfg!(target_os = "macos") {
                bin.join("Mac").join("UnrealEditor.app")
            } else {
                bin.join("Linux").join("UnrealEditor")
            };
            if exe.exists() {
                out.push((Some(version.to_string()), exe));
            }
        }
    }
    out
}

/// `Derivative/TouchDesigner` (current) and side-by-side `TouchDesigner.2023.11880`.
fn touchdesigner() -> Vec<(Option<String>, PathBuf)> {
    let mut out = Vec::new();
    #[cfg(windows)]
    for pf in program_files() {
        for dir in subdirs(&pf.join("Derivative")) {
            let name = name_of(&dir);
            if !name.starts_with("TouchDesigner") {
                continue;
            }
            let exe = dir.join("bin").join("TouchDesigner.exe");
            if exe.is_file() {
                out.push((name.strip_prefix("TouchDesigner.").map(str::to_string), exe));
            }
        }
    }
    #[cfg(target_os = "macos")]
    for dir in subdirs(Path::new("/Applications")) {
        let name = name_of(&dir);
        if name.starts_with("TouchDesigner") && name.ends_with(".app") {
            let v = name.trim_end_matches(".app").strip_prefix("TouchDesigner.").map(str::to_string);
            out.push((v, dir));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn versions_order_numerically() {
        assert_eq!(compare_versions(Some("6000.0.23f1"), Some("2022.3.40f1")), Ordering::Greater);
        assert_eq!(compare_versions(Some("5.10"), Some("5.4")), Ordering::Greater);
        assert_eq!(compare_versions(None, Some("1.0")), Ordering::Less);
    }

    #[test]
    fn guesses_versions_from_paths() {
        let p = Path::new("C:/Program Files/Unity/Hub/Editor/6000.0.23f1/Editor/Unity.exe");
        assert_eq!(guess_version(p).as_deref(), Some("6000.0.23f1"));
        assert_eq!(guess_version(Path::new("D:/Epic/UE_5.4/Engine/Binaries/Win64/UnrealEditor.exe")).as_deref(), Some("5.4"));
        assert_eq!(guess_version(Path::new("D:/Tools/Godot_v4.3-stable_win64.exe")).as_deref(), Some("4.3"));
        assert_eq!(guess_version(Path::new("D:/Tools/editor.exe")), None);
    }
}
