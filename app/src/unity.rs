//! Unity asset previews: reads text-serialized Unity files (scenes, prefabs,
//! materials, `.meta`, …) with `werk-unity` and returns what changed.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::State;
use werk_git::Repo;
use werk_unity::{GuidIndex, UnityDiff, UnityFile};

use crate::unreal::AssetSource;
use crate::{with_repo, AppState, CmdResult};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitySide {
    info: Option<UnityFile>,
    /// Why this version could not be read (binary, not downloaded from LFS, …).
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnityCompare {
    before: Option<UnitySide>,
    after: Option<UnitySide>,
    /// `None` when one of the versions could not be read. With only one
    /// version, every object is listed as added (or removed) with all values.
    diff: Option<UnityDiff>,
}

fn load(repo: &Repo, src: &AssetSource) -> (UnitySide, Option<UnityFile>) {
    match src.bytes(repo).and_then(|b| werk_unity::read(&b, src.path()).map_err(|e| e.to_string())) {
        Ok(file) => (UnitySide { info: Some(file.clone()), error: None }, Some(file)),
        Err(error) => (UnitySide { info: None, error: Some(error) }, None),
    }
}

/// The Unity project folder a repository path lies in: everything before
/// its `Assets/`, `Packages/` or `ProjectSettings/` segment.
fn project_root(workdir: &Path, path: &str) -> PathBuf {
    let segments: Vec<&str> = path.split('/').collect();
    let at = segments.iter().position(|s| matches!(*s, "Assets" | "Packages" | "ProjectSettings"));
    match at {
        Some(i) => segments[..i].iter().fold(workdir.to_path_buf(), |p, s| p.join(s)),
        None => workdir.to_path_buf(),
    }
}

/// How long a scanned GUID index is reused before reading the `.meta` files again.
const INDEX_TTL: Duration = Duration::from_secs(30);

/// GUID index of the working copy, cached per Unity project. It is used for
/// older versions too: GUIDs rarely change, and when an asset is gone its
/// reference shows as unknown.
fn guid_index(root: &Path) -> Arc<GuidIndex> {
    static CACHE: OnceLock<Mutex<HashMap<PathBuf, (Instant, Arc<GuidIndex>)>>> = OnceLock::new();
    let cache = CACHE.get_or_init(Default::default);
    if let Some((at, index)) = cache.lock().unwrap().get(root) {
        if at.elapsed() < INDEX_TTL {
            return index.clone();
        }
    }
    let index = Arc::new(GuidIndex::scan(root));
    cache.lock().unwrap().insert(root.to_path_buf(), (Instant::now(), index.clone()));
    index
}

/// Reads up to two versions of a Unity file. A missing side means the file
/// did not exist there (added or deleted).
#[tauri::command]
pub async fn unity_asset(
    state: State<'_, AppState>,
    before: Option<AssetSource>,
    after: Option<AssetSource>,
) -> CmdResult<UnityCompare> {
    with_repo(state, move |repo| {
        let (before_side, before_file) = before.as_ref().map(|s| load(repo, s)).unzip();
        let (after_side, after_file) = after.as_ref().map(|s| load(repo, s)).unzip();
        let (before_file, after_file) = (before_file.flatten(), after_file.flatten());
        let readable =
            |side: &Option<UnitySide>| side.as_ref().map_or(true, |s| s.info.is_some());
        let diff = (readable(&before_side) && readable(&after_side)).then(|| {
            let path = after.as_ref().or(before.as_ref()).map(AssetSource::path).unwrap_or("");
            let index = guid_index(&project_root(repo.workdir(), path));
            werk_unity::compare(before_file.as_ref(), after_file.as_ref(), Some(&index))
        });
        Ok(UnityCompare { before: before_side, after: after_side, diff })
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_root_from_asset_path() {
        let w = Path::new("/repo");
        assert_eq!(project_root(w, "Assets/M.mat"), PathBuf::from("/repo"));
        assert_eq!(project_root(w, "Game/Assets/Materials/M.mat"), PathBuf::from("/repo/Game"));
        assert_eq!(project_root(w, "Game/ProjectSettings/TagManager.asset"), PathBuf::from("/repo/Game"));
    }
}
