//! First-boot setup: finds the git repositories already in the projects folder.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::{blocking, CmdResult};

/// How deep below the projects folder repositories are looked for.
const MAX_DEPTH: usize = 4;
/// Stops a scan of a huge folder (a whole drive) from running forever.
const MAX_REPOS: usize = 400;
const MAX_DIRS: usize = 20_000;

/// Folders that never hold a project of their own but can be huge
/// (dependencies, build output, engine caches).
const SKIP: &[&str] = &[
    "node_modules",
    "target",
    "Library",
    "Intermediate",
    "Binaries",
    "DerivedDataCache",
    "Saved",
    "Temp",
    "obj",
    "venv",
    "__pycache__",
    "$RECYCLE.BIN",
    "System Volume Information",
];

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FoundRepo {
    pub path: String,
    pub name: String,
    /// URL of the `origin` remote, if any.
    pub origin: Option<String>,
}

/// Git repositories in `root` and its subfolders (not inside other repositories).
#[tauri::command]
pub async fn scan_git_repos(root: String) -> CmdResult<Vec<FoundRepo>> {
    blocking(move || {
        let root = PathBuf::from(root);
        if !root.is_dir() {
            return Err(format!("{} is not a folder", root.display()));
        }
        let mut found = Vec::new();
        let mut seen = 0usize;
        walk(&root, 0, &mut found, &mut seen);
        found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        Ok(found)
    })
    .await
}

fn walk(dir: &Path, depth: usize, found: &mut Vec<FoundRepo>, seen: &mut usize) {
    if found.len() >= MAX_REPOS || *seen >= MAX_DIRS {
        return;
    }
    *seen += 1;
    let git = dir.join(".git");
    if git.exists() {
        found.push(FoundRepo {
            path: dir.to_string_lossy().into_owned(),
            name: dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            origin: origin_url(&git),
        });
        // Submodules and nested checkouts belong to this project. The folder the
        // scan starts in is searched anyway (a home folder can be a dotfiles repo).
        if depth > 0 {
            return;
        }
    }
    if depth >= MAX_DEPTH {
        return;
    }
    let Ok(entries) = fs::read_dir(dir) else { return };
    let mut subdirs: Vec<PathBuf> = entries
        .flatten()
        .filter(|e| e.file_type().map(|t| t.is_dir()).unwrap_or(false))
        .filter(|e| {
            let name = e.file_name();
            let name = name.to_string_lossy();
            !name.starts_with('.') && !SKIP.iter().any(|s| s.eq_ignore_ascii_case(&name))
        })
        .map(|e| e.path())
        .collect();
    subdirs.sort();
    for sub in subdirs {
        walk(&sub, depth + 1, found, seen);
    }
}

/// `remote.origin.url` from the repository's config (a `.git` file points to
/// the real git dir for worktrees and submodules).
fn origin_url(git: &Path) -> Option<String> {
    let dir = if git.is_file() {
        let text = fs::read_to_string(git).ok()?;
        let target = text.trim().strip_prefix("gitdir:")?.trim();
        let p = PathBuf::from(target);
        if p.is_absolute() { p } else { git.parent()?.join(p) }
    } else {
        git.to_path_buf()
    };
    let config = fs::read_to_string(dir.join("config"))
        .or_else(|_| fs::read_to_string(dir.join("..").join("..").join("config")))
        .ok()?;
    let mut in_origin = false;
    for line in config.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_origin = line.replace(' ', "").eq_ignore_ascii_case("[remote\"origin\"]");
        } else if in_origin {
            if let Some((k, v)) = line.split_once('=') {
                if k.trim().eq_ignore_ascii_case("url") {
                    return Some(v.trim().to_string());
                }
            }
        }
    }
    None
}
