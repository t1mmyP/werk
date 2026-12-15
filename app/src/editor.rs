//! Finds the code / text editors installed on this machine and opens a folder
//! in one of them ("Open in text editor", Ctrl+Alt+E).
//!
//! The editor is picked per project (Project settings), falling back to the
//! default from Settings > General and then to the first editor found.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Serialize;

/// One installed editor.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EditorInfo {
    /// Stable id stored in the settings, e.g. "vscode", "rider".
    pub id: String,
    /// Name shown in menus, e.g. "Visual Studio Code", "Rider".
    pub name: String,
    /// Executable (or .app bundle on macOS) that is started.
    pub path: String,
    /// The program's own icon as a `data:image/png` URL (see [`with_icons`]).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// Every editor found, in the order "automatic" picks them.
pub fn detect() -> Vec<EditorInfo> {
    let mut out = Vec::new();
    for (id, name) in KNOWN {
        if let Some((path, label)) = platform::find(id) {
            out.push(EditorInfo {
                id: id.to_string(),
                name: label.unwrap_or_else(|| name.to_string()),
                path: path.display().to_string(),
                icon: None,
            });
        }
    }
    out
}

/// Adds each editor's icon, read from the program itself. Results are kept for
/// the session, so only the first call per program pays for the extraction.
pub fn with_icons(mut editors: Vec<EditorInfo>) -> Vec<EditorInfo> {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<String, Option<String>>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);

    let missing: Vec<String> = {
        let c = cache.lock().unwrap();
        editors.iter().map(|e| e.path.clone()).filter(|p| !c.contains_key(p)).collect()
    };
    if !missing.is_empty() {
        let found = platform::icons(&missing);
        let mut c = cache.lock().unwrap();
        for (path, icon) in missing.into_iter().zip(found) {
            c.insert(path, icon);
        }
    }
    let c = cache.lock().unwrap();
    for e in &mut editors {
        e.icon = c.get(&e.path).cloned().flatten();
    }
    editors
}

/// Runs `cmd` and returns its stdout, or `None` if it fails or is still running
/// after `limit` (it is killed then). Detection must never hang the UI.
pub(crate) fn output_within(cmd: &mut Command, limit: Duration) -> Option<Vec<u8>> {
    use std::io::Read;
    let mut child = cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().ok()?;
    // Read on a thread so a full pipe cannot block the child while we wait.
    let mut stdout = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = stdout.read_to_end(&mut buf);
        buf
    });
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let buf = reader.join().ok()?;
                return status.success().then_some(buf);
            }
            Ok(None) if start.elapsed() < limit => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// How long one helper program (vswhere, PowerShell, sips) may take.
#[cfg_attr(not(any(target_os = "windows", target_os = "macos")), allow(dead_code))]
const HELPER_LIMIT: Duration = Duration::from_secs(5);

/// The editor for a project: its own choice, else the global default, else the first one found.
/// A choice that is no longer installed is skipped.
pub fn resolve(editors: &[EditorInfo], project: Option<&str>, default: Option<&str>) -> Option<EditorInfo> {
    let by_id = |id: Option<&str>| id.and_then(|id| editors.iter().find(|e| e.id == id));
    by_id(project).or_else(|| by_id(default)).or_else(|| editors.first()).cloned()
}

/// Opens `dir` in `editor`.
pub fn open(editor: &EditorInfo, dir: &Path) -> Result<(), String> {
    platform::open(Path::new(&editor.path), dir).map_err(|e| format!("Could not start {}: {e}", editor.name))
}

/// Supported editors (id, display name), in order of preference.
const KNOWN: &[(&str, &str)] = &[
    ("vscode", "Visual Studio Code"),
    ("cursor", "Cursor"),
    ("windsurf", "Windsurf"),
    ("zed", "Zed"),
    ("rider", "Rider"),
    ("visualstudio", "Visual Studio"),
    ("intellij", "IntelliJ IDEA"),
    ("clion", "CLion"),
    ("webstorm", "WebStorm"),
    ("pycharm", "PyCharm"),
    ("fleet", "Fleet"),
    ("sublime", "Sublime Text"),
    ("vscode-insiders", "VS Code Insiders"),
    ("notepadpp", "Notepad++"),
];

/// First `name` (with `.exe`/`.cmd` on Windows) found on PATH.
#[cfg_attr(target_os = "macos", allow(dead_code))]
fn which(names: &[&str]) -> Option<PathBuf> {
    let dirs: Vec<PathBuf> = std::env::split_paths(&std::env::var_os("PATH")?).collect();
    names.iter().find_map(|name| dirs.iter().map(|d| d.join(name)).find(|p| p.is_file()))
}

/// Numbers in a folder name ("JetBrains Rider 2025.3.0.4" → [2025, 3, 0, 4]) to pick the newest.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn version_key(p: &Path) -> Vec<u64> {
    let s = p.to_string_lossy();
    s.split(|c: char| !c.is_ascii_digit()).filter(|t| !t.is_empty()).filter_map(|t| t.parse().ok()).collect()
}

/// Children of `root` whose name starts with one of `prefixes`, newest first.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn children_named(root: &Path, prefixes: &[&str]) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(root) else { return Vec::new() };
    let mut dirs: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
            prefixes.iter().any(|pre| name.starts_with(pre))
        })
        .collect();
    dirs.sort_by_key(|p| std::cmp::Reverse(version_key(p)));
    dirs
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::os::windows::process::CommandExt;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    fn env_dir(var: &str) -> Option<PathBuf> {
        std::env::var_os(var).map(PathBuf::from)
    }

    /// `%LOCALAPPDATA%\Programs`, `%ProgramFiles%`, `%ProgramFiles(x86)%`.
    fn roots() -> Vec<PathBuf> {
        [env_dir("LOCALAPPDATA").map(|d| d.join("Programs")), env_dir("ProgramFiles"), env_dir("ProgramFiles(x86)")]
            .into_iter()
            .flatten()
            .collect()
    }

    /// `<root>\<folder>\<exe>` for the first root that has it.
    fn installed(folder: &str, exe: &str) -> Option<PathBuf> {
        roots().into_iter().map(|r| r.join(folder).join(exe)).find(|p| p.is_file())
    }

    /// The GUI exe next to a CLI shim on PATH (`…\Microsoft VS Code\bin\code.cmd` → `…\Code.exe`).
    fn from_shim(shim: &str, exe: &str) -> Option<PathBuf> {
        let cmd = which(&[shim])?;
        let p = cmd.parent()?.parent()?.join(exe);
        p.is_file().then_some(p)
    }

    /// JetBrains IDE: standalone installs under Program Files\JetBrains, Toolbox
    /// installs under %LOCALAPPDATA%\Programs or the older Toolbox\apps layout.
    fn jetbrains(prefixes: &[&str], exe: &str) -> Option<(PathBuf, Option<String>)> {
        let mut candidates: Vec<PathBuf> = Vec::new();
        if let Some(pf) = env_dir("ProgramFiles") {
            candidates.extend(children_named(&pf.join("JetBrains"), prefixes));
        }
        if let Some(local) = env_dir("LOCALAPPDATA") {
            candidates.extend(children_named(&local.join("Programs"), prefixes));
            for app in children_named(&local.join("JetBrains").join("Toolbox").join("apps"), prefixes) {
                for channel in children_named(&app, &["ch-"]) {
                    candidates.extend(children_named(&channel, &[""]));
                }
            }
        }
        candidates.sort_by_key(|p| std::cmp::Reverse(version_key(p)));
        candidates.into_iter().map(|d| d.join("bin").join(exe)).find(|p| p.is_file()).map(|p| (p, None))
    }

    /// Newest Visual Studio via vswhere, named by its product line ("Visual Studio 2022").
    fn visual_studio() -> Option<(PathBuf, Option<String>)> {
        let vswhere = env_dir("ProgramFiles(x86)")?.join(r"Microsoft Visual Studio\Installer\vswhere.exe");
        if !vswhere.is_file() {
            return None;
        }
        let query = |property: &str| -> Option<String> {
            let out = output_within(
                Command::new(&vswhere)
                    .args(["-latest", "-prerelease", "-property", property])
                    .creation_flags(CREATE_NO_WINDOW),
                HELPER_LIMIT,
            )?;
            let s = String::from_utf8_lossy(&out).trim().to_string();
            (!s.is_empty()).then_some(s)
        };
        let path = PathBuf::from(query("productPath")?);
        if !path.is_file() {
            return None;
        }
        let name = query("catalog_productLineVersion").map(|v| format!("Visual Studio {v}"));
        Some((path, name))
    }

    pub fn find(id: &str) -> Option<(PathBuf, Option<String>)> {
        let plain = |p: Option<PathBuf>| p.map(|p| (p, None));
        match id {
            "vscode" => plain(installed("Microsoft VS Code", "Code.exe").or_else(|| from_shim("code.cmd", "Code.exe"))),
            "vscode-insiders" => plain(
                installed("Microsoft VS Code Insiders", "Code - Insiders.exe")
                    .or_else(|| from_shim("code-insiders.cmd", "Code - Insiders.exe")),
            ),
            "cursor" => plain(installed("cursor", "Cursor.exe").or_else(|| from_shim("cursor.cmd", "Cursor.exe"))),
            "windsurf" => plain(installed("Windsurf", "Windsurf.exe").or_else(|| from_shim("windsurf.cmd", "Windsurf.exe"))),
            "zed" => plain(installed("Zed", "Zed.exe")),
            "sublime" => plain(installed("Sublime Text", "sublime_text.exe").or_else(|| installed("Sublime Text 3", "sublime_text.exe"))),
            "notepadpp" => plain(installed("Notepad++", "notepad++.exe")),
            "fleet" => plain(installed("Fleet", "Fleet.exe")),
            "visualstudio" => visual_studio(),
            "rider" => jetbrains(&["JetBrains Rider", "Rider"], "rider64.exe"),
            "intellij" => jetbrains(&["IntelliJ IDEA"], "idea64.exe"),
            "clion" => jetbrains(&["CLion"], "clion64.exe"),
            "webstorm" => jetbrains(&["WebStorm"], "webstorm64.exe"),
            "pycharm" => jetbrains(&["PyCharm"], "pycharm64.exe"),
            _ => None,
        }
    }

    pub fn open(exe: &Path, dir: &Path) -> std::io::Result<()> {
        Command::new(exe).arg(dir).current_dir(dir).creation_flags(CREATE_NO_WINDOW).spawn().map(|_| ())
    }

    /// Icons of `exes` as PNG data URLs, in one Windows PowerShell run (System.Drawing).
    /// The paths go in through an environment variable, never into the script text.
    pub fn icons(exes: &[String]) -> Vec<Option<String>> {
        const SCRIPT: &str = "Add-Type -AssemblyName System.Drawing; \
            foreach ($p in $env:WERK_ICON_PATHS -split [char]10) { \
              try { $i = [System.Drawing.Icon]::ExtractAssociatedIcon($p); $b = $i.ToBitmap(); \
                $m = New-Object System.IO.MemoryStream; $b.Save($m, [System.Drawing.Imaging.ImageFormat]::Png); \
                [Convert]::ToBase64String($m.ToArray()) } catch { '-' } }";
        let out = output_within(
            Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
                .env("WERK_ICON_PATHS", exes.join("\n"))
                .creation_flags(CREATE_NO_WINDOW),
            HELPER_LIMIT,
        );
        let text = out.map(|o| String::from_utf8_lossy(&o).to_string()).unwrap_or_default();
        let mut lines = text.lines().map(str::trim);
        exes.iter()
            .map(|_| match lines.next() {
                Some(b) if b.len() > 1 => Some(format!("data:image/png;base64,{b}")),
                _ => None,
            })
            .collect()
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;

    fn app(names: &[&str]) -> Option<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let roots: Vec<PathBuf> =
            [Some(PathBuf::from("/Applications")), home.map(|h| h.join("Applications"))].into_iter().flatten().collect();
        names.iter().find_map(|n| roots.iter().map(|r| r.join(format!("{n}.app"))).find(|p| p.is_dir()))
    }

    pub fn find(id: &str) -> Option<(PathBuf, Option<String>)> {
        let names: &[&str] = match id {
            "vscode" => &["Visual Studio Code"],
            "vscode-insiders" => &["Visual Studio Code - Insiders"],
            "cursor" => &["Cursor"],
            "windsurf" => &["Windsurf"],
            "zed" => &["Zed"],
            "sublime" => &["Sublime Text"],
            "fleet" => &["Fleet"],
            "rider" => &["Rider"],
            "intellij" => &["IntelliJ IDEA", "IntelliJ IDEA Ultimate", "IntelliJ IDEA CE"],
            "clion" => &["CLion"],
            "webstorm" => &["WebStorm"],
            "pycharm" => &["PyCharm", "PyCharm Professional Edition", "PyCharm CE"],
            _ => &[],
        };
        app(names).map(|p| (p, None))
    }

    pub fn open(app: &Path, dir: &Path) -> std::io::Result<()> {
        Command::new("open").arg("-a").arg(app).arg(dir).spawn().map(|_| ())
    }

    /// The bundle's `.icns` (named in Info.plist) converted to a 64 px PNG with `sips`.
    pub fn icons(apps: &[String]) -> Vec<Option<String>> {
        apps.iter().map(|a| icon(Path::new(a))).collect()
    }

    fn icon(app: &Path) -> Option<String> {
        use base64::Engine;
        let out = output_within(
            Command::new("defaults").arg("read").arg(app.join("Contents/Info")).arg("CFBundleIconFile"),
            HELPER_LIMIT,
        )?;
        let mut name = String::from_utf8_lossy(&out).trim().to_string();
        if name.is_empty() {
            return None;
        }
        if !name.ends_with(".icns") {
            name.push_str(".icns");
        }
        let icns = app.join("Contents/Resources").join(name);
        let png = std::env::temp_dir().join(format!("werk-editor-icon-{}.png", std::process::id()));
        let ok = output_within(
            Command::new("sips").args(["-s", "format", "png", "-Z", "64"]).arg(&icns).arg("--out").arg(&png),
            HELPER_LIMIT,
        )
        .is_some();
        let bytes = ok.then(|| std::fs::read(&png).ok()).flatten();
        let _ = std::fs::remove_file(&png);
        Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes?)))
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    use super::*;

    /// Command on PATH, or a JetBrains Toolbox launcher script.
    fn command(names: &[&str]) -> Option<PathBuf> {
        which(names).or_else(|| {
            let scripts = PathBuf::from(std::env::var_os("HOME")?).join(".local/share/JetBrains/Toolbox/scripts");
            names.iter().map(|n| scripts.join(n)).find(|p| p.is_file())
        })
    }

    pub fn find(id: &str) -> Option<(PathBuf, Option<String>)> {
        let names: &[&str] = match id {
            "vscode" => &["code"],
            "vscode-insiders" => &["code-insiders"],
            "cursor" => &["cursor"],
            "windsurf" => &["windsurf"],
            "zed" => &["zed", "zeditor", "zedit"],
            "sublime" => &["subl"],
            "fleet" => &["fleet"],
            "rider" => &["rider"],
            "intellij" => &["idea", "intellij-idea-ultimate", "intellij-idea-community"],
            "clion" => &["clion"],
            "webstorm" => &["webstorm"],
            "pycharm" => &["pycharm", "pycharm-professional", "pycharm-community"],
            _ => &[],
        };
        command(names).map(|p| (p, None))
    }

    pub fn open(exe: &Path, dir: &Path) -> std::io::Result<()> {
        Command::new(exe).arg(dir).current_dir(dir).spawn().map(|_| ())
    }

    /// No icon lookup on Linux yet; the UI shows a generic one.
    pub fn icons(paths: &[String]) -> Vec<Option<String>> {
        vec![None; paths.len()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ed(id: &str) -> EditorInfo {
        EditorInfo { id: id.into(), name: id.into(), path: String::new(), icon: None }
    }

    #[test]
    fn project_choice_wins_then_default_then_first() {
        let list = [ed("vscode"), ed("rider")];
        assert_eq!(resolve(&list, Some("rider"), Some("vscode")).unwrap().id, "rider");
        assert_eq!(resolve(&list, None, Some("rider")).unwrap().id, "rider");
        assert_eq!(resolve(&list, None, None).unwrap().id, "vscode");
        // A choice that is no longer installed falls through.
        assert_eq!(resolve(&list, Some("zed"), Some("rider")).unwrap().id, "rider");
        assert!(resolve(&[], Some("rider"), None).is_none());
    }

    #[test]
    #[ignore = "prints the editors installed on this machine"]
    fn print_detected() {
        for e in with_icons(detect()) {
            println!("{} | {} | {} | icon: {} bytes", e.id, e.name, e.path, e.icon.map_or(0, |i| i.len()));
        }
    }
}
