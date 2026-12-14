//! Unreal asset previews: reads `.uasset`/`.umap` versions with `werk-uasset`
//! and returns what changed between them.

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::State;
use werk_git::Repo;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use werk_uasset::{AssetDiff, AssetInfo, Bounds, Scene};

use crate::{project::unreal_engine_dir, with_repo_at, AppState, CmdResult};

/// Where one version of the asset comes from.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AssetSource {
    /// Working copy: `source` is "head", "index" or "workdir".
    Working { path: String, source: String },
    Commit { id: String, path: String },
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetSide {
    info: Option<AssetInfo>,
    /// Editor thumbnail as a data URL.
    thumbnail: Option<String>,
    /// Why this version could not be read (not downloaded from LFS, unknown format, …).
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetCompare {
    before: Option<AssetSide>,
    after: Option<AssetSide>,
    /// `None` when one of the versions could not be read.
    diff: Option<AssetDiff>,
}

impl AssetSource {
    pub(crate) fn path(&self) -> &str {
        match self {
            AssetSource::Working { path, .. } | AssetSource::Commit { path, .. } => path,
        }
    }

    pub(crate) fn read(&self, repo: &Repo) -> werk_git::Result<Vec<u8>> {
        self.read_other(repo, self.path())
    }

    /// Another file from the same version (working copy or commit).
    pub(crate) fn read_other(&self, repo: &Repo, path: &str) -> werk_git::Result<Vec<u8>> {
        match self {
            AssetSource::Working { source, .. } => repo.working_file_bytes(path, source),
            AssetSource::Commit { id, .. } => repo.commit_file_bytes(id, path),
        }
    }
}

fn load(repo: &Repo, src: &AssetSource) -> AssetSide {
    let bytes = src.read(repo);
    let parsed = bytes.map_err(|e| e.to_string()).and_then(|b| werk_uasset::read(&b).map_err(|e| e.to_string()));
    match parsed {
        Ok(info) => {
            let thumbnail = thumbnail_url(&info);
            AssetSide { info: Some(info), thumbnail, error: None }
        }
        Err(error) => AssetSide { info: None, thumbnail: None, error: Some(error) },
    }
}

/// The editor thumbnail of a package as a data URL.
fn thumbnail_url(info: &AssetInfo) -> Option<String> {
    let t = info.thumbnail.as_ref()?;
    Some(format!("data:{};base64,{}", t.format.mime(), base64::engine::general_purpose::STANDARD.encode(&t.data)))
}

/// Reads up to two versions of an Unreal asset. A missing side means the file
/// did not exist there (added or deleted).
#[tauri::command]
pub async fn unreal_asset(
    state: State<'_, AppState>,
    before: Option<AssetSource>,
    after: Option<AssetSource>,
    repo: Option<String>,
) -> CmdResult<AssetCompare> {
    with_repo_at(state, repo, move |repo| {
        let before = before.map(|s| load(repo, &s));
        let after = after.map(|s| load(repo, &s));
        let readable = |s: &Option<AssetSide>| s.as_ref().map_or(true, |s| s.info.is_some());
        let diff = (readable(&before) && readable(&after)).then(|| {
            werk_uasset::compare(
                before.as_ref().and_then(|s| s.info.as_ref()),
                after.as_ref().and_then(|s| s.info.as_ref()),
            )
        });
        Ok(AssetCompare { before, after, diff })
    })
    .await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SceneData {
    scene: Option<Scene>,
    /// Bounds of the meshes the actors use, by mesh object path.
    bounds: BTreeMap<String, Bounds>,
    /// Editor thumbnails (data URLs) of the meshes and materials, by object path,
    /// and of the Blueprints, by package.
    thumbnails: BTreeMap<String, String>,
    /// Packages that could not be read (not in the repository, not downloaded
    /// from LFS, no engine installed for `/Engine` content), with the reason.
    missing: BTreeMap<String, String>,
    /// Why the level itself could not be read.
    error: Option<String>,
}

/// Reads the actors of a level (`.umap`) and the bounds of the meshes they use.
/// Meshes and Blueprints are read from the same version as the level; `/Engine`
/// content from the installed engine.
#[tauri::command]
pub async fn unreal_scene(
    state: State<'_, AppState>,
    source: AssetSource,
    repo: Option<String>,
) -> CmdResult<SceneData> {
    let settings = state.settings.clone();
    with_repo_at(state, repo, move |repo| {
        let mut data = SceneData {
            scene: None,
            bounds: BTreeMap::new(),
            thumbnails: BTreeMap::new(),
            missing: BTreeMap::new(),
            error: None,
        };
        let info = source
            .read(repo)
            .map_err(|e| e.to_string())
            .and_then(|b| werk_uasset::read(&b).map_err(|e| e.to_string()));
        let mut scene = match info.map(|i| Scene::read(&i)) {
            Ok(Some(scene)) => scene,
            Ok(None) => {
                data.error = Some("This package is not a level.".into());
                return Ok(data);
            }
            Err(e) => {
                data.error = Some(e);
                return Ok(data);
            }
        };
        let packages = Packages {
            repo,
            source: &source,
            content: content_prefix(source.path()),
            engine: unreal_engine_dir(&settings, repo.workdir()),
        };
        for bp in scene.blueprints.clone() {
            match packages.read(&bp) {
                Ok(info) => {
                    scene.apply_blueprint(&bp, &info);
                    if let Some(url) = thumbnail_url(&info) {
                        data.thumbnails.insert(bp, url);
                    }
                }
                Err(e) => {
                    data.missing.insert(bp, e);
                }
            }
        }
        for mesh in scene.meshes() {
            let package = mesh.split('.').next().unwrap_or(&mesh).to_string();
            let bounds = packages.read(&package).and_then(|info| {
                if let Some(url) = thumbnail_url(&info) {
                    data.thumbnails.insert(mesh.clone(), url);
                }
                werk_uasset::mesh_bounds(&info).ok_or_else(|| "no bounds stored in the mesh".to_string())
            });
            match bounds {
                Ok(b) => {
                    data.bounds.insert(mesh, b);
                }
                Err(e) => {
                    data.missing.insert(package, e);
                }
            }
        }
        // Materials only for their thumbnails; one that cannot be read just has none.
        for material in scene.materials() {
            let package = material.split('.').next().unwrap_or(&material);
            if let Some(url) = packages.read(package).ok().as_ref().and_then(thumbnail_url) {
                data.thumbnails.insert(material, url);
            }
        }
        data.scene = Some(scene);
        Ok(data)
    })
    .await
}

/// Finds packages by their Unreal path (`/Game/Props/SM_Chair`).
struct Packages<'a> {
    repo: &'a Repo,
    source: &'a AssetSource,
    /// Repository path of the project's `Content/` folder, e.g. `Game/Content/`.
    content: Option<String>,
    engine: Option<PathBuf>,
}

impl Packages<'_> {
    fn read(&self, package: &str) -> Result<AssetInfo, String> {
        let bytes = self.bytes(package)?;
        werk_uasset::read(&bytes).map_err(|e| e.to_string())
    }

    fn bytes(&self, package: &str) -> Result<Vec<u8>, String> {
        let (mount, rest) =
            package.strip_prefix('/').and_then(|p| p.split_once('/')).ok_or("not a package path")?;
        match mount {
            "Game" => {
                let content = self.content.as_deref().ok_or("project Content folder not found")?;
                self.source.read_other(self.repo, &format!("{content}{rest}.uasset")).map_err(|e| e.to_string())
            }
            "Engine" => {
                let engine = self.engine.as_ref().ok_or("no Unreal Engine installed")?;
                std::fs::read(engine.join("Engine/Content").join(format!("{rest}.uasset")))
                    .map_err(|_| "not found in the installed engine".to_string())
            }
            // Project plugin (Plugins/<Name>/Content), else an engine plugin.
            plugin => {
                let root = self.content.as_deref().map_or("", |c| c.trim_end_matches("Content/"));
                let candidates = [
                    format!("{root}Plugins/{plugin}/Content/{rest}.uasset"),
                    format!("{root}Plugins/{plugin}/{plugin}/Content/{rest}.uasset"),
                ];
                candidates
                    .iter()
                    .find_map(|p| self.source.read_other(self.repo, p).ok())
                    .or_else(|| self.engine.as_ref().and_then(|e| engine_plugin(e, plugin, rest)))
                    .ok_or_else(|| format!("plugin {plugin} not found"))
            }
        }
    }
}

/// `Game/Content/Maps/Main.umap` → `Game/Content/`: the project's content folder,
/// found from the level's own path.
fn content_prefix(path: &str) -> Option<String> {
    let path = path.replace('\\', "/");
    let start = if path.starts_with("Content/") { 0 } else { path.rfind("/Content/")? + 1 };
    Some(path[..start + "Content/".len()].to_string())
}

/// Content of an engine plugin, e.g. `/Water/…` in `Engine/Plugins/**/Water/Content`.
fn engine_plugin(engine: &Path, plugin: &str, rest: &str) -> Option<Vec<u8>> {
    fn find(dir: &Path, plugin: &str, depth: usize) -> Option<PathBuf> {
        if depth == 0 {
            return None;
        }
        for e in std::fs::read_dir(dir).ok()?.flatten() {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            if p.file_name().is_some_and(|n| n == plugin) && p.join("Content").is_dir() {
                return Some(p);
            }
            if let Some(found) = find(&p, plugin, depth - 1) {
                return Some(found);
            }
        }
        None
    }
    let dir = find(&engine.join("Engine/Plugins"), plugin, 4)?;
    std::fs::read(dir.join("Content").join(format!("{rest}.uasset"))).ok()
}

#[cfg(test)]
mod tests {
    use super::content_prefix;

    #[test]
    fn finds_content_folder() {
        assert_eq!(content_prefix("Content/Main.umap").as_deref(), Some("Content/"));
        assert_eq!(content_prefix("Game/Content/Maps/Main.umap").as_deref(), Some("Game/Content/"));
        assert_eq!(content_prefix("Maps/Main.umap"), None);
    }
}
