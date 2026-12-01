//! Unreal asset previews: reads `.uasset`/`.umap` versions with `werk-uasset`
//! and returns what changed between them.

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::State;
use werk_git::Repo;
use werk_uasset::{AssetDiff, AssetInfo};

use crate::{with_repo, AppState, CmdResult};

/// Where one version of the asset comes from.
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum AssetSource {
    /// Working copy: `source` is "head", "index" or "workdir".
    Working { path: String, source: String },
    Commit { id: String, path: String },
}

impl AssetSource {
    pub fn path(&self) -> &str {
        match self {
            AssetSource::Working { path, .. } | AssetSource::Commit { path, .. } => path,
        }
    }

    /// File contents, with LFS pointers resolved.
    pub fn bytes(&self, repo: &Repo) -> Result<Vec<u8>, String> {
        match self {
            AssetSource::Working { path, source } => repo.working_file_bytes(path, source),
            AssetSource::Commit { id, path } => repo.commit_file_bytes(id, path),
        }
        .map_err(|e| e.to_string())
    }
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

fn load(repo: &Repo, src: &AssetSource) -> AssetSide {
    let parsed = src.bytes(repo).and_then(|b| werk_uasset::read(&b).map_err(|e| e.to_string()));
    match parsed {
        Ok(info) => {
            let thumbnail = info.thumbnail.as_ref().map(|t| {
                format!("data:{};base64,{}", t.format.mime(), base64::engine::general_purpose::STANDARD.encode(&t.data))
            });
            AssetSide { info: Some(info), thumbnail, error: None }
        }
        Err(error) => AssetSide { info: None, thumbnail: None, error: Some(error) },
    }
}

/// Reads up to two versions of an Unreal asset. A missing side means the file
/// did not exist there (added or deleted).
#[tauri::command]
pub async fn unreal_asset(
    state: State<'_, AppState>,
    before: Option<AssetSource>,
    after: Option<AssetSource>,
) -> CmdResult<AssetCompare> {
    with_repo(state, move |repo| {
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
