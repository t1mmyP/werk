//! Dependencies between assets, read from the files themselves (phase 2 of
//! `docs/plans/asset-versionierung.md`).
//!
//! - **Unreal:** every package of an asset is read with `werk-uasset` (header
//!   only: import table plus soft references), and the package names
//!   (`/Game/Characters/Hero/M_Skin`) are mapped back to files through the
//!   project's mount points (`<Project>/Content` for `/Game`, a plugin's
//!   `Content` folder for `/<Plugin>`).
//! - **Unity:** text assets (scenes, prefabs, materials, …) and `.meta` files
//!   are scanned for GUIDs with `werk-unity`, and the GUIDs are mapped back to
//!   files through an index over the project's `.meta` files.
//!
//! A referenced file either belongs to another asset, to no asset at all (a
//! loose file), is missing, or lies outside the project (engine and script
//! packages, Unity's built-in resources and downloaded packages).
//!
//! Results per file are cached in memory by size and modification time.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::SystemTime;

use serde::Serialize;
use werk_git::{MemberSet, Repo};
use werk_project::assets as manifest;
use werk_uasset::PackageReferences;
use werk_unity::{GuidIndex, Location, Reference};

use crate::{find, root, Result};

/// At most this many files are read per request.
const MAX_SCAN: usize = 4000;
/// Package headers practically always fit in here; bigger files are read whole only if needed.
const HEADER_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum DepKind {
    /// Another asset.
    Asset,
    /// A project file that belongs to no asset.
    File,
    /// Points into the project, but the file is not there.
    Missing,
    /// Engine, script or plugin packages outside the project.
    External,
}

/// One reference: file `from` uses `to` (a path, or a package name when it
/// could not be mapped to a file).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepLink {
    pub from: String,
    pub to: String,
    /// A soft reference (loaded on demand) rather than a hard one.
    pub soft: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DepNode {
    pub kind: DepKind,
    /// Asset id, file path or package name.
    pub id: String,
    pub name: String,
    /// The other asset's type (character, prop, …).
    pub asset_kind: Option<String>,
    /// The other asset's latest version label.
    pub latest: Option<String>,
    /// Listed in the manifest's `includes`.
    pub included: bool,
    pub links: Vec<DepLink>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Dependencies {
    /// What this asset uses.
    pub uses: Vec<DepNode>,
    /// Other assets that use this one.
    pub used_by: Vec<DepNode>,
    /// References between the asset's own files.
    pub internal: Vec<DepLink>,
    /// Packages that were read.
    pub scanned: usize,
    /// Packages that could not be read: (path, reason).
    pub failed: Vec<(String, String)>,
    /// More packages than [`MAX_SCAN`]; the result is incomplete.
    pub truncated: bool,
    /// An Unreal project was found (without one nothing can be resolved).
    pub unreal: bool,
    /// A Unity project was found.
    pub unity: bool,
}

// ---- reading packages -------------------------------------------------------

pub(crate) type Cache<T> = Mutex<HashMap<PathBuf, (u64, SystemTime, Arc<T>)>>;

/// `read(full, len)` once per file content, judged by size and modification time.
pub(crate) fn cached<T>(
    cache: &Cache<T>,
    full: &Path,
    read: impl FnOnce(&Path, u64) -> std::result::Result<T, String>,
) -> std::result::Result<Arc<T>, String> {
    let meta = std::fs::metadata(full).map_err(|e| e.to_string())?;
    let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    if let Some((len, time, value)) = cache.lock().unwrap().get(full) {
        if *len == meta.len() && *time == modified {
            return Ok(value.clone());
        }
    }
    let value = Arc::new(read(full, meta.len())?);
    cache.lock().unwrap().insert(full.to_path_buf(), (meta.len(), modified, value.clone()));
    Ok(value)
}

pub(crate) const LFS_POINTER: &[u8] = b"version https://git-lfs";

pub(crate) fn is_package(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    p.ends_with(".uasset") || p.ends_with(".umap")
}

pub(crate) fn read_refs(full: &Path) -> std::result::Result<Arc<PackageReferences>, String> {
    static CACHE: OnceLock<Cache<PackageReferences>> = OnceLock::new();
    cached(CACHE.get_or_init(Default::default), full, |full, len| {
        let mut head = Vec::new();
        std::fs::File::open(full)
            .and_then(|f| f.take(HEADER_BYTES).read_to_end(&mut head))
            .map_err(|e| e.to_string())?;
        if head.starts_with(LFS_POINTER) {
            return Err("stored in Git LFS and not downloaded".into());
        }
        match werk_uasset::references(&head) {
            Ok(r) => Ok(r),
            Err(_) if len > HEADER_BYTES => {
                let all = std::fs::read(full).map_err(|e| e.to_string())?;
                werk_uasset::references(&all).map_err(|e| e.to_string())
            }
            Err(e) => Err(e.to_string()),
        }
    })
}

/// The GUIDs a Unity text asset or `.meta` file names.
pub(crate) fn read_unity_refs(full: &Path) -> std::result::Result<Arc<Vec<Reference>>, String> {
    static CACHE: OnceLock<Cache<Vec<Reference>>> = OnceLock::new();
    cached(CACHE.get_or_init(Default::default), full, |full, _| {
        let bytes = std::fs::read(full).map_err(|e| e.to_string())?;
        if bytes.starts_with(LFS_POINTER) {
            return Err("stored in Git LFS and not downloaded".into());
        }
        if !werk_unity::is_text(&bytes) {
            return Err("saved as binary; set Project Settings › Editor › Asset Serialization to Force Text".into());
        }
        Ok(werk_unity::references(&String::from_utf8_lossy(&bytes)))
    })
}

/// Name of the node that stands for Unity's built-in resources.
const UNITY_BUILTIN: &str = "Unity built-in resources";

// ---- package names to files -------------------------------------------------

/// Where package names live: `/Game/` → `Hero/Content/`, `/MyPlugin/` → `Hero/Plugins/MyPlugin/Content/`.
pub(crate) struct Mounts(Vec<(String, String)>);

const SKIP_DIRS: &[&str] = &["Intermediate", "Saved", "Binaries", "DerivedDataCache", "node_modules", "Library", "Temp"];

impl Mounts {
    pub(crate) fn find(root: &Path) -> Mounts {
        let mut out = Vec::new();
        let mut projects = Vec::new();
        find_files(root, "", "uproject", 3, &mut projects);
        for project in projects {
            let dir = parent_of(&project);
            out.push(("/Game/".to_string(), join(dir, "Content/")));
            let mut plugins = Vec::new();
            find_files(root, &join(dir, "Plugins"), "uplugin", 5, &mut plugins);
            for plugin in plugins {
                let name = plugin.rsplit('/').next().unwrap_or_default().rsplit_once('.').map(|(n, _)| n).unwrap_or_default();
                out.push((format!("/{name}/"), join(parent_of(&plugin), "Content/")));
            }
        }
        // Repositories with only the Content folder (no .uproject): it is /Game.
        if out.is_empty() {
            for dir in content_dirs(root, "", 2) {
                out.push(("/Game/".to_string(), join(&dir, "")));
            }
        }
        Mounts(out)
    }

    /// The file a package name stands for; `Err(true)` when it points into the
    /// project but the file is missing, `Err(false)` when it lies outside.
    pub(crate) fn resolve(&self, root: &Path, package: &str) -> std::result::Result<String, bool> {
        let mut mounted = false;
        for (mount, dir) in &self.0 {
            let Some(rest) = package.strip_prefix(mount.as_str()) else { continue };
            mounted = true;
            for ext in ["uasset", "umap"] {
                let path = format!("{dir}{rest}.{ext}");
                if root.join(&path).is_file() {
                    return Ok(path);
                }
            }
        }
        Err(mounted)
    }
}

fn join(dir: &str, name: &str) -> String {
    if dir.is_empty() {
        name.to_string()
    } else {
        format!("{dir}/{name}")
    }
}

fn parent_of(path: &str) -> &str {
    path.rsplit_once('/').map(|(d, _)| d).unwrap_or("")
}

/// Repo-relative folders named `Content` below `dir`, at most `depth` folders deep.
fn content_dirs(root: &Path, dir: &str, depth: usize) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(root.join(dir)) else { return vec![] };
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || SKIP_DIRS.contains(&name.as_str()) || !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        if name == "Content" {
            out.push(join(dir, &name));
        } else if depth > 0 {
            out.extend(content_dirs(root, &join(dir, &name), depth - 1));
        }
    }
    out
}

/// Repo-relative paths of `*.{ext}` files below `dir`, at most `depth` folders deep.
fn find_files(root: &Path, dir: &str, ext: &str, depth: usize, out: &mut Vec<String>) {
    let Ok(entries) = std::fs::read_dir(root.join(dir)) else { return };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let Ok(kind) = entry.file_type() else { continue };
        if kind.is_dir() {
            if depth > 0 && !SKIP_DIRS.contains(&name.as_str()) {
                find_files(root, &join(dir, &name), ext, depth - 1, out);
            }
        } else if name.rsplit_once('.').is_some_and(|(_, e)| e.eq_ignore_ascii_case(ext)) {
            out.push(join(dir, &name));
        }
    }
}

// ---- the graph --------------------------------------------------------------

/// A resolved reference of one package.
enum Target {
    File(String),
    Missing(String),
    External(String),
}

struct Scanner {
    root: PathBuf,
    mounts: Mounts,
    unity: GuidIndex,
    scanned: usize,
    failed: Vec<(String, String)>,
    truncated: bool,
}

impl Scanner {
    /// Every reference of the packages and Unity files among `files`: (from, target, soft).
    fn links(&mut self, files: &[String]) -> Vec<(String, Target, bool)> {
        let mut out = Vec::new();
        for path in files {
            let unreal = is_package(path);
            let unity = !self.unity.is_empty() && (werk_unity::is_text_asset(path) || werk_unity::is_meta(path));
            if !unreal && !unity {
                continue;
            }
            if self.scanned >= MAX_SCAN {
                self.truncated = true;
                break;
            }
            self.scanned += 1;
            if unity {
                self.unity_links(path, &mut out);
                continue;
            }
            let refs = match read_refs(&self.root.join(path)) {
                Ok(r) => r,
                Err(e) => {
                    self.failed.push((path.clone(), e));
                    continue;
                }
            };
            let all = refs.hard.iter().map(|p| (p, false)).chain(refs.soft.iter().map(|p| (p, true)));
            for (package, soft) in all {
                let target = match self.mounts.resolve(&self.root, package) {
                    Ok(file) if file == *path => continue,
                    Ok(file) => Target::File(file),
                    Err(true) => Target::Missing(package.clone()),
                    Err(false) => Target::External(package.clone()),
                };
                out.push((path.clone(), target, soft));
            }
        }
        out
    }

    /// References of one Unity file; those of `Rock.fbx.meta` count as `Rock.fbx`'s.
    fn unity_links(&mut self, path: &str, out: &mut Vec<(String, Target, bool)>) {
        let refs = match read_unity_refs(&self.root.join(path)) {
            Ok(r) => r,
            Err(e) => {
                self.failed.push((path.to_string(), e));
                return;
            }
        };
        let from = werk_unity::meta_target(path).unwrap_or(path);
        for r in refs.iter() {
            let target = if werk_unity::is_builtin(&r.guid) {
                Target::External(UNITY_BUILTIN.to_string())
            } else {
                match self.unity.get(&r.guid) {
                    Some(Location::Project(file)) if file == from => continue,
                    Some(Location::Project(file)) => Target::File(file.clone()),
                    Some(Location::Package(file)) => Target::External(file.clone()),
                    None => Target::Missing(format!("GUID {}", r.guid)),
                }
            };
            out.push((from.to_string(), target, false));
        }
    }
}

/// What asset `id` uses and which other assets use it.
pub fn dependencies(repo: &Repo, id: &str) -> Result<Dependencies> {
    let root = root(repo);
    let entry = find(repo, id)?;
    let (entries, _) = manifest::list(&root)?;
    let versions = repo.all_asset_versions()?;
    let latest = |id: &str| versions.get(id).and_then(|v| v.first()).map(|v| v.label.clone());

    // Files of every asset, and which asset a file belongs to.
    let mut files: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut owner: HashMap<String, String> = HashMap::new();
    for e in &entries {
        let paths: Vec<String> = repo.member_paths_working(&MemberSet::new(&e.manifest.members))?.into_keys().collect();
        for p in &paths {
            owner.entry(p.clone()).or_insert_with(|| e.manifest.id.clone());
        }
        files.insert(e.manifest.id.clone(), paths);
    }
    let own: BTreeSet<&String> = files.get(id).map(|f| f.iter().collect()).unwrap_or_default();

    let mounts = Mounts::find(&root);
    let unreal = !mounts.0.is_empty();
    let unity_index = GuidIndex::build(&root, &werk_unity::find_projects(&root, 3));
    let unity = !unity_index.is_empty();
    let mut scanner = Scanner { root: root.clone(), mounts, unity: unity_index, scanned: 0, failed: vec![], truncated: false };

    // ---- uses
    let mut nodes: BTreeMap<(DepKind, String), DepNode> = BTreeMap::new();
    let mut internal = BTreeSet::new();
    let node = |kind: DepKind, id: &str| -> DepNode {
        match kind {
            DepKind::Asset => {
                let m = entries.iter().find(|e| e.manifest.id == id).map(|e| &e.manifest);
                DepNode {
                    kind,
                    id: id.to_string(),
                    name: m.map(|m| m.name.clone()).unwrap_or_else(|| "Removed asset".into()),
                    asset_kind: m.map(|m| m.kind.clone()),
                    latest: latest(id),
                    included: false,
                    links: vec![],
                }
            }
            _ => DepNode {
                kind,
                id: id.to_string(),
                name: id.rsplit('/').next().unwrap_or(id).to_string(),
                asset_kind: None,
                latest: None,
                included: false,
                links: vec![],
            },
        }
    };
    let own_files = files.get(id).cloned().unwrap_or_default();
    for (from, target, soft) in scanner.links(&own_files) {
        let (kind, key, to) = match target {
            Target::File(f) if own.contains(&f) => {
                internal.insert(DepLink { from, to: f, soft });
                continue;
            }
            Target::File(f) => match owner.get(&f) {
                Some(asset) => (DepKind::Asset, asset.clone(), f),
                None => (DepKind::File, f.clone(), f),
            },
            Target::Missing(p) => (DepKind::Missing, p.clone(), p),
            Target::External(p) => (DepKind::External, p.clone(), p),
        };
        let n = nodes.entry((kind, key.clone())).or_insert_with(|| node(kind, &key));
        let link = DepLink { from, to, soft };
        if !n.links.contains(&link) {
            n.links.push(link);
        }
    }
    for inc in &entry.manifest.includes {
        if inc != id {
            nodes.entry((DepKind::Asset, inc.clone())).or_insert_with(|| node(DepKind::Asset, inc)).included = true;
        }
    }

    // ---- used by (other assets only; loose files are not scanned)
    let mut used_by = Vec::new();
    for e in &entries {
        let other = &e.manifest.id;
        if other == id {
            continue;
        }
        let theirs = files.get(other).cloned().unwrap_or_default();
        let mut n = node(DepKind::Asset, other);
        n.included = e.manifest.includes.iter().any(|i| i == id);
        for (from, target, soft) in scanner.links(&theirs) {
            if let Target::File(to) = target {
                if own.contains(&to) {
                    n.links.push(DepLink { from, to, soft });
                }
            }
        }
        if !n.links.is_empty() || n.included {
            n.links.sort();
            n.links.dedup();
            used_by.push(n);
        }
    }

    let mut uses: Vec<DepNode> = nodes.into_values().collect();
    for n in &mut uses {
        n.links.sort();
    }
    // Assets first, then by how much is used.
    uses.sort_by(|a, b| a.kind.cmp(&b.kind).then(b.links.len().cmp(&a.links.len())).then(a.name.cmp(&b.name)));
    used_by.sort_by(|a, b| b.links.len().cmp(&a.links.len()).then(a.name.cmp(&b.name)));

    Ok(Dependencies {
        uses,
        used_by,
        internal: internal.into_iter().collect(),
        scanned: scanner.scanned,
        failed: scanner.failed,
        truncated: scanner.truncated,
        unreal,
        unity,
    })
}
