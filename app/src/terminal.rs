//! Opens a terminal in a folder, as chosen in Settings > General > Terminal.

use std::path::{Path, PathBuf};
use std::process::Command;

use werk_settings::{TerminalKind, TerminalSetting};

/// Starts the configured terminal with `dir` as its working directory.
pub fn open(setting: &TerminalSetting, dir: &Path) -> Result<(), String> {
    if setting.kind == TerminalKind::Custom {
        return custom(&setting.command, dir);
    }
    platform::open(setting.kind, dir)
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
            TerminalKind::System | TerminalKind::Custom => None,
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

    pub fn open(_kind: TerminalKind, dir: &Path) -> Result<(), String> {
        Command::new("open").args(["-a", "Terminal"]).arg(dir).spawn().map_err(|e| e.to_string())?;
        Ok(())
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
}
