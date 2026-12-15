//! Opens a terminal in a folder, as chosen in Settings > General > Terminal.
//!
//! On macOS the installed terminal apps (Ghostty, iTerm2, kitty, …) are detected
//! and offered in the picker; see [`detect`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Command;

use serde::Serialize;
use werk_settings::{TerminalKind, TerminalSetting};

/// Starts the configured terminal with `dir` as its working directory.
pub fn open(setting: &TerminalSetting, dir: &Path) -> Result<(), String> {
    match setting.kind {
        TerminalKind::Custom => custom(&setting.command, dir),
        TerminalKind::App => platform::open_app(setting.app.as_deref().unwrap_or_default(), dir),
        kind => platform::open(kind, dir),
    }
}

/// One installed terminal app.
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TerminalInfo {
    /// Stable id stored in the settings, e.g. "ghostty", "iterm".
    pub id: String,
    /// Name shown in the picker, e.g. "Ghostty".
    pub name: String,
    /// The `.app` bundle that is started.
    pub path: String,
}

/// Terminal apps installed on this machine, in the order of [`KNOWN_APPS`].
/// Only macOS has any: elsewhere the system terminal or a custom command is used.
pub fn detect() -> Vec<TerminalInfo> {
    KNOWN_APPS
        .iter()
        .filter_map(|a| {
            let path = platform::find_app(a)?;
            Some(TerminalInfo { id: a.id.into(), name: a.name.into(), path: path.display().to_string() })
        })
        .collect()
}

/// How a terminal app is told which folder to start in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
enum Launch {
    /// `open -a <app> <dir>`: the app opens a window in a folder it is handed.
    OpenFolder,
    /// `open -na <app> --args …`: a new instance with these arguments,
    /// `{path}` replaced by the folder.
    Args(&'static [&'static str]),
}

/// A terminal app werk. knows how to start (macOS).
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
struct KnownApp {
    id: &'static str,
    name: &'static str,
    /// Bundle names without `.app`, as installed in an Applications folder.
    bundles: &'static [&'static str],
    /// CFBundleIdentifier, to find the app anywhere else via Spotlight.
    bundle_id: &'static str,
    launch: Launch,
}

/// Supported terminal apps, in the order the picker lists them.
const KNOWN_APPS: &[KnownApp] = &[
    KnownApp { id: "terminal", name: "Terminal", bundles: &["Terminal"], bundle_id: "com.apple.Terminal", launch: Launch::OpenFolder },
    KnownApp { id: "iterm", name: "iTerm2", bundles: &["iTerm", "iTerm2"], bundle_id: "com.googlecode.iterm2", launch: Launch::OpenFolder },
    KnownApp {
        id: "ghostty",
        name: "Ghostty",
        bundles: &["Ghostty"],
        bundle_id: "com.mitchellh.ghostty",
        launch: Launch::Args(&["--working-directory={path}"]),
    },
    KnownApp {
        id: "kitty",
        name: "kitty",
        bundles: &["kitty"],
        bundle_id: "net.kovidgoyal.kitty",
        launch: Launch::Args(&["--directory", "{path}"]),
    },
    KnownApp {
        id: "wezterm",
        name: "WezTerm",
        bundles: &["WezTerm"],
        bundle_id: "com.github.wez.wezterm",
        launch: Launch::Args(&["start", "--cwd", "{path}"]),
    },
    KnownApp {
        id: "alacritty",
        name: "Alacritty",
        bundles: &["Alacritty"],
        bundle_id: "org.alacritty",
        launch: Launch::Args(&["--working-directory", "{path}"]),
    },
    KnownApp {
        id: "rio",
        name: "Rio",
        bundles: &["Rio"],
        bundle_id: "com.raphaelamorim.rio",
        launch: Launch::Args(&["--working-dir", "{path}"]),
    },
    KnownApp { id: "warp", name: "Warp", bundles: &["Warp"], bundle_id: "dev.warp.Warp-Stable", launch: Launch::OpenFolder },
    KnownApp { id: "hyper", name: "Hyper", bundles: &["Hyper"], bundle_id: "co.zeit.hyper", launch: Launch::OpenFolder },
    KnownApp { id: "tabby", name: "Tabby", bundles: &["Tabby"], bundle_id: "org.tabby", launch: Launch::OpenFolder },
];

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn known_app(id: &str) -> Option<&'static KnownApp> {
    KNOWN_APPS.iter().find(|a| a.id == id)
}

/// Arguments for `open` that start `app` (a `.app` bundle) in `dir`.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn open_args(launch: Launch, app: &Path, dir: &Path) -> Vec<OsString> {
    match launch {
        Launch::OpenFolder => vec!["-a".into(), app.into(), dir.into()],
        Launch::Args(args) => {
            let mut out: Vec<OsString> = vec!["-na".into(), app.into(), "--args".into()];
            for a in args {
                out.push(match a.split_once("{path}") {
                    Some((before, after)) => {
                        let mut s = OsString::from(before);
                        s.push(dir);
                        s.push(after);
                        s
                    }
                    None => a.into(),
                });
            }
            out
        }
    }
}

/// First `<root>/<bundle>.app` folder that exists.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn find_bundle(roots: &[PathBuf], bundles: &[&str]) -> Option<PathBuf> {
    bundles.iter().find_map(|b| roots.iter().map(|r| r.join(format!("{b}.app"))).find(|p| p.is_dir()))
}

/// Runs a user command line through the shell, `{path}` replaced by the quoted folder.
fn custom(command: &str, dir: &Path) -> Result<(), String> {
    let command = command.trim();
    if command.is_empty() {
        return Err("No terminal command set. Add one in Settings > General > Terminal.".into());
    }
    let quoted = format!("\"{}\"", dir.display());
    let line = command.replace("{path}", &quoted);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        // `start ""` detaches console programs into their own window.
        Command::new("cmd")
            .raw_arg(format!("/C start \"\" {line}"))
            .current_dir(dir)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "windows"))]
    Command::new("sh").arg("-c").arg(line).current_dir(dir).spawn().map_err(|e| e.to_string())?;
    Ok(())
}

/// First `name` (with `.exe` on Windows) found on PATH.
#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
fn which(name: &str) -> Option<PathBuf> {
    let exe = if cfg!(windows) { format!("{name}.exe") } else { name.to_string() };
    std::env::split_paths(&std::env::var_os("PATH")?).map(|d| d.join(&exe)).find(|p| p.is_file())
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use std::os::windows::process::CommandExt;

    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;

    pub fn open(kind: TerminalKind, dir: &Path) -> Result<(), String> {
        // Program plus arguments to run; None = the terminal's own default.
        let shell: Option<(PathBuf, Vec<&str>)> = match kind {
            TerminalKind::System | TerminalKind::Custom | TerminalKind::App => None,
            TerminalKind::PowerShell => {
                let exe = which("pwsh").or_else(|| which("powershell")).unwrap_or_else(|| "powershell".into());
                Some((exe, vec!["-NoLogo"]))
            }
            TerminalKind::Cmd => Some(("cmd".into(), vec![])),
            TerminalKind::GitBash => Some((git_bash()?, vec!["--login", "-i"])),
            TerminalKind::Wsl => Some(("wsl".into(), vec![])),
        };

        // Windows Terminal when installed: `wt -d <dir> [program args…]`.
        if let Some(wt) = which("wt") {
            let mut cmd = Command::new(wt);
            cmd.arg("-d").arg(dir);
            if let Some((exe, args)) = &shell {
                cmd.arg(exe).args(args);
            }
            if cmd.spawn().is_ok() {
                return Ok(());
            }
        }

        // Otherwise the program in a console window of its own.
        let (exe, args) = shell.unwrap_or_else(|| ("powershell".into(), vec!["-NoLogo"]));
        Command::new(exe)
            .args(args)
            .current_dir(dir)
            .creation_flags(CREATE_NEW_CONSOLE)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn find_app(_app: &KnownApp) -> Option<PathBuf> {
        None
    }

    /// Terminal apps are a macOS choice; settings synced from a Mac fall back to the system terminal.
    pub fn open_app(_id: &str, dir: &Path) -> Result<(), String> {
        open(TerminalKind::System, dir)
    }

    /// `bin\bash.exe` of Git for Windows, found next to the git on PATH.
    fn git_bash() -> Result<PathBuf, String> {
        let from_path = which("git").and_then(|git| {
            // …\Git\cmd\git.exe or …\Git\bin\git.exe or …\Git\mingw64\bin\git.exe
            git.ancestors().skip(1).take(3).map(|d| d.join("bin").join("bash.exe")).find(|p| p.is_file())
        });
        from_path
            .or_else(|| {
                let p = PathBuf::from(r"C:\Program Files\Git\bin\bash.exe");
                p.is_file().then_some(p)
            })
            .ok_or_else(|| "Git Bash not found. Install Git for Windows or pick another terminal.".into())
    }
}

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::time::Duration;

    pub fn open(_kind: TerminalKind, dir: &Path) -> Result<(), String> {
        Command::new("open").args(["-a", "Terminal"]).arg(dir).spawn().map_err(|e| e.to_string())?;
        Ok(())
    }

    pub fn open_app(id: &str, dir: &Path) -> Result<(), String> {
        let app = known_app(id).ok_or_else(|| format!("Unknown terminal \"{id}\". Pick another one in Settings > General > Terminal."))?;
        let path = find_app(app)
            .ok_or_else(|| format!("{} is not installed. Pick another terminal in Settings > General > Terminal.", app.name))?;
        Command::new("open")
            .args(open_args(app.launch, &path, dir))
            .spawn()
            .map_err(|e| format!("Could not start {}: {e}", app.name))?;
        Ok(())
    }

    /// The app in an Applications folder, else wherever Spotlight knows it by its bundle id
    /// (Homebrew casks in custom folders, Setapp, …).
    pub fn find_app(app: &KnownApp) -> Option<PathBuf> {
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let roots: Vec<PathBuf> = [
            Some(PathBuf::from("/Applications")),
            Some(PathBuf::from("/Applications/Utilities")),
            Some(PathBuf::from("/System/Applications/Utilities")),
            home.map(|h| h.join("Applications")),
        ]
        .into_iter()
        .flatten()
        .collect();
        find_bundle(&roots, app.bundles).or_else(|| spotlight(app.bundle_id))
    }

    fn spotlight(bundle_id: &str) -> Option<PathBuf> {
        let query = format!("kMDItemCFBundleIdentifier == \"{bundle_id}\"");
        let out = crate::editor::output_within(Command::new("mdfind").arg(query), Duration::from_secs(2))?;
        String::from_utf8_lossy(&out)
            .lines()
            .map(|l| PathBuf::from(l.trim()))
            .find(|p| p.extension().is_some_and(|e| e == "app") && p.is_dir())
    }
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
mod platform {
    use super::*;

    pub fn open(_kind: TerminalKind, dir: &Path) -> Result<(), String> {
        for program in ["x-terminal-emulator", "gnome-terminal", "konsole", "xfce4-terminal", "xterm"] {
            if Command::new(program).current_dir(dir).spawn().is_ok() {
                return Ok(());
            }
        }
        Err("No terminal program found. Set a command in Settings > General > Terminal.".into())
    }

    pub fn find_app(_app: &KnownApp) -> Option<PathBuf> {
        None
    }

    /// Terminal apps are a macOS choice; settings synced from a Mac fall back to the system terminal.
    pub fn open_app(_id: &str, dir: &Path) -> Result<(), String> {
        open(TerminalKind::System, dir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_apps_have_unique_ids_and_a_path_placeholder() {
        for (i, a) in KNOWN_APPS.iter().enumerate() {
            assert!(KNOWN_APPS[..i].iter().all(|b| b.id != a.id), "duplicate id {}", a.id);
            if let Launch::Args(args) = a.launch {
                assert!(args.iter().any(|x| x.contains("{path}")), "{} never gets the folder", a.id);
            }
        }
        for id in ["terminal", "iterm", "ghostty", "kitty", "wezterm", "alacritty", "warp", "hyper"] {
            assert!(known_app(id).is_some(), "{id} missing");
        }
    }

    #[test]
    fn open_args_hand_over_the_folder() {
        let app = Path::new("/Applications/Ghostty.app");
        let dir = Path::new("/Users/me/My Project");
        let args = |l| open_args(l, app, dir).into_iter().map(|a| a.to_string_lossy().into_owned()).collect::<Vec<_>>();
        assert_eq!(args(Launch::OpenFolder), ["-a", "/Applications/Ghostty.app", "/Users/me/My Project"]);
        assert_eq!(
            args(known_app("ghostty").unwrap().launch),
            ["-na", "/Applications/Ghostty.app", "--args", "--working-directory=/Users/me/My Project"]
        );
        assert_eq!(
            args(known_app("kitty").unwrap().launch),
            ["-na", "/Applications/Ghostty.app", "--args", "--directory", "/Users/me/My Project"]
        );
    }

    #[test]
    fn find_bundle_looks_in_every_root_for_every_name() {
        let base = std::env::temp_dir().join(format!("werk-terminal-test-{}", std::process::id()));
        let (system, user) = (base.join("Applications"), base.join("home/Applications"));
        std::fs::create_dir_all(system.join("Ghostty.app")).unwrap();
        std::fs::create_dir_all(user.join("iTerm.app")).unwrap();
        std::fs::write(system.join("kitty.app"), b"not a bundle").unwrap();
        let roots = [system.clone(), user.clone()];
        assert_eq!(find_bundle(&roots, &["Ghostty"]), Some(system.join("Ghostty.app")));
        assert_eq!(find_bundle(&roots, &["iTerm2", "iTerm"]), Some(user.join("iTerm.app")));
        assert_eq!(find_bundle(&roots, &["kitty"]), None);
        let _ = std::fs::remove_dir_all(&base);
    }
}
