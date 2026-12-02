//! TouchDesigner previews: unpacks `.toe`/`.tox` versions with `werk-toe`
//! and returns what changed between them, network by network.

use serde::Serialize;
use tauri::State;
use werk_git::Repo;
use werk_toe::{Project, ToeDiff};
use std::sync::Arc;

use crate::unreal::AssetSource;
use crate::{with_repo_at, AppState, CmdResult};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToeSide {
    /// TouchDesigner build that saved this version.
    build: Option<String>,
    operators: usize,
    /// Why this version could not be read (not downloaded from LFS, TouchDesigner not installed, …).
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ToeCompare {
    before: Option<ToeSide>,
    after: Option<ToeSide>,
    /// `None` when one of the versions could not be read.
    diff: Option<ToeDiff>,
}

type Loaded = Result<Arc<Project>, String>;

/// The file's bytes and extension (toeexpand needs to know .toe from .tox).
fn bytes(repo: &Repo, src: &AssetSource) -> Result<(Vec<u8>, String), String> {
    let (bytes, path) = match src {
        AssetSource::Working { path, source } => (repo.working_file_bytes(path, source), path),
        AssetSource::Commit { id, path } => (repo.commit_file_bytes(id, path), path),
    };
    let bytes = bytes.map_err(|e| e.to_string())?;
    if bytes.starts_with(b"version https://git-lfs") {
        return Err("Stored in Git LFS and not downloaded yet".into());
    }
    Ok((bytes, path.rsplit('.').next().unwrap_or("toe").to_string()))
}

fn read(input: Option<Result<(Vec<u8>, String), String>>) -> Option<Loaded> {
    input.map(|r| r.and_then(|(b, ext)| werk_toe::read(&b, &ext).map_err(|e| e.to_string())))
}

/// Reads up to two versions of a TouchDesigner file. A missing side means the
/// file did not exist there (added or deleted).
#[tauri::command]
pub async fn touchdesigner_file(
    state: State<'_, AppState>,
    before: Option<AssetSource>,
    after: Option<AssetSource>,
    repo: Option<String>,
) -> CmdResult<ToeCompare> {
    with_repo_at(state, repo, move |repo| {
        let bb = before.as_ref().map(|src| bytes(repo, src));
        let ab = after.as_ref().map(|src| bytes(repo, src));
        // Each side runs toeexpand; unpack them at the same time.
        let (b, a) = std::thread::scope(|s| {
            let b = s.spawn(|| read(bb));
            let a = read(ab);
            (b.join().unwrap_or(None), a)
        });
        let side = |r: &Option<Loaded>| {
            r.as_ref().map(|r| match r {
                Ok(p) => ToeSide { build: p.build.clone(), operators: p.ops.len(), error: None },
                Err(e) => ToeSide { build: None, operators: 0, error: Some(e.clone()) },
            })
        };
        let project = |r: &Option<Loaded>| r.as_ref().and_then(|r| r.as_ref().ok().cloned());
        let readable = |r: &Option<Loaded>| r.as_ref().map_or(true, |r| r.is_ok());
        let diff = (readable(&b) && readable(&a)).then(|| werk_toe::compare(project(&b).as_deref(), project(&a).as_deref()));
        Ok(ToeCompare { before: side(&b), after: side(&a), diff })
    })
    .await
}
