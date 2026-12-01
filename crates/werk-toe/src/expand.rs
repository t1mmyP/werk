//! Runs TouchDesigner's `toeexpand` on a copy of the file and reads what it
//! unpacked.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::{Error, Result};

/// Unpacked files by path below the archive root (`project1/noise1.parm`, `.build`).
pub type Files = BTreeMap<String, Vec<u8>>;

/// Files above this size are left out; operators keep only small text files,
/// big ones are locked TOP images or cached data nobody diffs by eye.
const MAX_FILE: u64 = 4 << 20;

/// Unpacks a `.toe` / `.tox` file given as bytes. `ext` is `toe` or `tox`.
pub fn expand(bytes: &[u8], ext: &str) -> Result<Files> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let tool = toeexpand().ok_or(Error::NoTool)?;
    let n = NEXT.fetch_add(1, Ordering::Relaxed);
    let tmp = std::env::temp_dir().join(format!("werk-toediff-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let result = (|| {
        let ext = if ext.eq_ignore_ascii_case("tox") { "tox" } else { "toe" };
        let name = format!("file.{ext}");
        std::fs::write(tmp.join(&name), bytes)?;
        let mut cmd = Command::new(&tool);
        cmd.arg(&name).current_dir(&tmp);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            cmd.creation_flags(CREATE_NO_WINDOW);
        }
        let out = cmd.output()?;
        let dir = tmp.join(format!("{name}.dir"));
        if !dir.is_dir() {
            let msg = String::from_utf8_lossy(&out.stdout).trim().to_string();
            return Err(Error::Expand(if msg.is_empty() { String::new() } else { format!(": {msg}") }));
        }
        let mut files = Files::new();
        collect(&dir, "", &mut files)?;
        Ok(files)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

fn collect(dir: &Path, prefix: &str, out: &mut Files) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        let ty = entry.file_type()?;
        if ty.is_dir() {
            collect(&entry.path(), &rel, out)?;
        } else if ty.is_file() && entry.metadata()?.len() <= MAX_FILE {
            out.insert(rel, std::fs::read(entry.path())?);
        }
    }
    Ok(())
}

/// Locates TouchDesigner's `toeexpand` tool in the default install locations,
/// newest side-by-side install first.
pub fn toeexpand() -> Option<PathBuf> {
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
