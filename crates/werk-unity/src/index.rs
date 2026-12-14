//! Unity projects in a folder, and which file each GUID stands for.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::SystemTime;

use crate::yaml::meta_guid;

/// Folders that are never a Unity project's content (or are not worth walking).
const SKIP_DIRS: &[&str] = &["Library", "Temp", "Logs", "obj", "Build", "Builds", "UserSettings", "node_modules"];

/// Where a GUID points.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Location {
    /// A file in the repository, repo-relative (`Game/Assets/Rock.fbx`).
    Project(String),
    /// A file of a downloaded package (`Library/PackageCache`), shown as
    /// `com.unity.render-pipelines.universal/Shaders/Lit.shader`.
    Package(String),
}

/// GUID → file, over the `.meta` files of one or more Unity projects.
#[derive(Debug, Default)]
pub struct GuidIndex {
    map: HashMap<String, Location>,
}

impl GuidIndex {
    /// Reads the `.meta` files of the projects (repo-relative folders from
    /// [`find_projects`]) below `root`: `Assets/`, the local packages in
    /// `Packages/` and, when present, `Library/PackageCache/`.
    pub fn build(root: &Path, projects: &[String]) -> GuidIndex {
        let mut index = GuidIndex::default();
        for project in projects {
            for dir in ["Assets", "Packages"] {
                let mut metas = Vec::new();
                walk_metas(root, &join(project, dir), &mut metas);
                for meta in metas {
                    if let (Some(guid), Some(file)) = (read_meta(&root.join(&meta)), meta.strip_suffix(".meta")) {
                        index.map.entry(guid).or_insert_with(|| Location::Project(file.to_string()));
                    }
                }
            }
            let cache = join(project, "Library/PackageCache");
            let mut metas = Vec::new();
            walk_metas(root, &cache, &mut metas);
            for meta in metas {
                let Some(guid) = read_meta(&root.join(&meta)) else { continue };
                let inner = meta[cache.len()..].trim_start_matches('/').trim_end_matches(".meta");
                // `com.unity.foo@1.2.3/Runtime/X.cs` → `com.unity.foo/Runtime/X.cs`
                let shown = match inner.split_once('/') {
                    Some((package, rest)) => format!("{}/{rest}", package.split('@').next().unwrap_or(package)),
                    None => inner.split('@').next().unwrap_or(inner).to_string(),
                };
                index.map.entry(guid).or_insert(Location::Package(shown));
            }
        }
        index
    }

    pub fn get(&self, guid: &str) -> Option<&Location> {
        self.map.get(guid)
    }

    /// The GUID of a repo-relative project file, if it has one.
    pub fn guid_of(&self, path: &str) -> Option<&str> {
        self.map.iter().find(|(_, l)| matches!(l, Location::Project(p) if p == path)).map(|(g, _)| g.as_str())
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }
}

/// Repo-relative folders of the Unity projects below `root` (at most `depth`
/// folders deep; `""` is the root itself). A project has
/// `ProjectSettings/ProjectVersion.txt`; without any such folder, the parent
/// of an `Assets` folder that holds `.meta` files counts too (repositories
/// that only track `Assets`).
pub fn find_projects(root: &Path, depth: usize) -> Vec<String> {
    let mut out = Vec::new();
    find_dirs(root, "", depth, &mut |dir| root.join(dir).join("ProjectSettings/ProjectVersion.txt").is_file(), &mut out);
    if out.is_empty() {
        find_dirs(root, "", depth, &mut |dir| has_meta(&root.join(dir).join("Assets")), &mut out);
    }
    out
}

fn has_meta(dir: &Path) -> bool {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().any(|e| e.file_name().to_string_lossy().ends_with(".meta")))
        .unwrap_or(false)
}

fn find_dirs(root: &Path, dir: &str, depth: usize, is_project: &mut dyn FnMut(&str) -> bool, out: &mut Vec<String>) {
    if is_project(dir) {
        out.push(dir.to_string());
        return;
    }
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(root.join(dir)) else { return };
    let mut names: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| !n.starts_with('.') && !SKIP_DIRS.contains(&n.as_str()))
        .collect();
    names.sort();
    for name in names {
        find_dirs(root, &join(dir, &name), depth - 1, is_project, out);
    }
}

/// Every `*.meta` below `dir` (repo-relative). Like Unity, folders starting
/// with `.` or ending in `~` are skipped; symlinks are not followed.
fn walk_metas(root: &Path, dir: &str, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(root.join(dir)) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if !name.ends_with('~') {
                walk_metas(root, &join(dir, &name), out);
            }
        } else if kind.is_file() && name.ends_with(".meta") {
            out.push(join(dir, &name));
        }
    }
}

type MetaCache = Mutex<HashMap<PathBuf, (u64, SystemTime, Option<String>)>>;

fn meta_cache() -> &'static MetaCache {
    static CACHE: OnceLock<MetaCache> = OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// The GUID of one `.meta` file, cached by size and modification time.
fn read_meta(full: &Path) -> Option<String> {
    let meta = std::fs::metadata(full).ok()?;
    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    if let Some((len, time, guid)) = meta_cache().lock().unwrap().get(full) {
        if *len == meta.len() && *time == modified {
            return guid.clone();
        }
    }
    let mut head = Vec::new();
    std::fs::File::open(full).and_then(|f| f.take(1024).read_to_end(&mut head)).ok()?;
    let guid = meta_guid(&String::from_utf8_lossy(&head));
    meta_cache().lock().unwrap().insert(full.to_path_buf(), (meta.len(), modified, guid.clone()));
    guid
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}
