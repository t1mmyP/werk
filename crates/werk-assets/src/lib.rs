//! werk. assets: named groups of files that are versioned as a whole, like
//! assets in a classic CG pipeline (ShotGrid and co.).
//!
//! - The **manifest** (`.werk/assets/<slug>.toml`, see [`werk_project::assets`])
//!   says which files belong to an asset. It is committed, so changes to an
//!   asset's definition are versioned too.
//! - A **version** (v001, v002, …) is a named commit, limited to the asset's
//!   files (see [`werk_git::assets`]).
//! - **Restoring** a version either *tests* it (the files change in the working
//!   copy only, and the test can be kept or discarded) or *overwrites* the
//!   asset right away with a commit. History is never rewritten.
//!
//! Only one test runs at a time; its state lives in `.git/werk/asset-test.json`
//! so it survives restarting the app.

mod deps;
pub mod thumbs;

pub use deps::{dependencies, DepKind, DepLink, DepNode, Dependencies};

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use werk_git::{AssetSyncReport, AssetVersion, CommitInfo, MemberSet, Repo, StatusEntry};
use werk_project::assets::{self as manifest, AssetEntry, AssetManifest};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Git(#[from] werk_git::Error),
    #[error(transparent)]
    Project(#[from] werk_project::Error),
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

fn other<T>(msg: impl Into<String>) -> Result<T> {
    Err(Error::Other(msg.into()))
}

/// The asset kinds the UI offers; manifests may hold any other word too.
pub const KINDS: &[&str] = &["character", "prop", "environment", "material", "vfx", "level", "other"];

// ---- views ------------------------------------------------------------------

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetSummary {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub description: Option<String>,
    pub members: Vec<String>,
    pub includes: Vec<String>,
    pub thumbnail: Option<String>,
    /// Repo-relative path of the manifest.
    pub path: String,
    pub latest: Option<AssetVersion>,
    pub version_count: usize,
    /// The last commit changed member files since the latest version.
    pub changed_since_latest: bool,
    /// Member files with uncommitted changes.
    pub dirty: Vec<String>,
    /// The manifest itself has uncommitted changes (or was never committed).
    pub manifest_dirty: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetList {
    pub assets: Vec<AssetSummary>,
    /// Manifests that could not be read: (path, error).
    pub broken: Vec<(String, String)>,
    pub test: Option<TestState>,
    pub kinds: Vec<String>,
    pub has_remote: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetDetail {
    pub asset: AssetSummary,
    pub versions: Vec<AssetVersion>,
    /// Commits that changed member files (newest first).
    pub commits: Vec<CommitInfo>,
    pub files: MemberPreview,
}

/// Which files a set of member patterns covers in the working copy.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MemberPreview {
    /// Files as the UI shows them: a Unity `.meta` file counts as part of the
    /// file (or folder) it belongs to when that is covered too.
    pub count: usize,
    /// The first files (sorted), `.meta` files included.
    pub paths: Vec<String>,
}

/// What the user types when creating or editing an asset.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetInput {
    pub name: String,
    pub kind: String,
    #[serde(default)]
    pub description: Option<String>,
    pub members: Vec<String>,
    /// Repo-relative image or Unreal package shown as the asset's picture;
    /// none: found in the asset's files (see [`thumbs`]).
    #[serde(default)]
    pub thumbnail: Option<String>,
    /// A new custom picture (PNG or JPEG, as a `data:` URL). It is stored as
    /// `.werk/assets/thumbnails/<id>-<time>.<ext>` and replaces `thumbnail`.
    #[serde(default)]
    pub thumbnail_image: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RestoreMode {
    /// Working copy only; keep or discard later.
    Test,
    /// Restore and commit right away.
    Overwrite,
}

/// What to do with uncommitted changes to the asset's files before restoring.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DirtyAction {
    /// Refuse (the UI asks first).
    #[default]
    Abort,
    /// Put them in a stash; a discarded test brings them back.
    Stash,
    /// Throw them away.
    Discard,
}

/// A test in progress: an asset's files show an old version in the working copy.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TestState {
    pub asset_id: String,
    pub asset_name: String,
    pub number: u32,
    pub label: String,
    pub commit: String,
    /// Message of the stash holding the changes from before the test.
    pub stash: Option<String>,
    /// Files the test changed.
    pub paths: Vec<String>,
    pub started: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RestoreResult {
    pub changed: usize,
    pub stashed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublishResult {
    pub version: AssetVersion,
    /// Set when the version was made but could not be uploaded.
    pub push_error: Option<String>,
}

// ---- reading ----------------------------------------------------------------

fn root(repo: &Repo) -> PathBuf {
    repo.workdir().to_path_buf()
}

fn find(repo: &Repo, id: &str) -> Result<AssetEntry> {
    manifest::find(&root(repo), id)?.ok_or_else(|| Error::Other(format!("asset {id} does not exist")))
}

fn has_head(repo: &Repo) -> bool {
    repo.has_head()
}

fn dirty_in(status: &[StatusEntry], members: &MemberSet) -> Vec<String> {
    let mut out: Vec<String> = status
        .iter()
        .filter(|e| members.matches(&e.path) || e.old_path.as_deref().is_some_and(|p| members.matches(p)))
        .map(|e| e.path.clone())
        .collect();
    out.sort();
    out
}

fn summarize(
    repo: &Repo,
    entry: AssetEntry,
    versions: Vec<AssetVersion>,
    status: &[StatusEntry],
) -> Result<AssetSummary> {
    let m = entry.manifest;
    let members = MemberSet::new(&m.members);
    let latest = versions.first().cloned();
    let changed_since_latest = match &latest {
        Some(v) if has_head(repo) => {
            repo.member_paths_at(&v.commit, &members)? != repo.member_paths_at("HEAD", &members)?
        }
        _ => false,
    };
    let manifest_dirty = status.iter().any(|e| e.path == entry.path) || !repo.in_head(&entry.path);
    Ok(AssetSummary {
        dirty: dirty_in(status, &members),
        id: m.id,
        name: m.name,
        kind: m.kind,
        description: m.description,
        members: m.members,
        includes: m.includes,
        thumbnail: m.thumbnail,
        path: entry.path,
        version_count: versions.len(),
        latest,
        changed_since_latest,
        manifest_dirty,
    })
}

pub fn list(repo: &Repo) -> Result<AssetList> {
    let (entries, broken) = manifest::list(&root(repo))?;
    let status = repo.status()?;
    let mut versions = repo.all_asset_versions()?;
    let assets = entries
        .into_iter()
        .map(|e| {
            let v = versions.remove(&e.manifest.id).unwrap_or_default();
            summarize(repo, e, v, &status)
        })
        .collect::<Result<_>>()?;
    Ok(AssetList {
        assets,
        broken,
        test: test_state(repo)?,
        kinds: KINDS.iter().map(|k| k.to_string()).collect(),
        has_remote: repo.has_remote(),
    })
}

pub fn detail(repo: &Repo, id: &str) -> Result<AssetDetail> {
    let entry = find(repo, id)?;
    let members = MemberSet::new(&entry.manifest.members);
    let versions = repo.asset_versions(id)?;
    let status = repo.status()?;
    let commits = repo.member_commits(&members, 100)?;
    let files = preview(repo, &members, DETAIL_LIMIT)?;
    Ok(AssetDetail { asset: summarize(repo, entry, versions.clone(), &status)?, versions, commits, files })
}

/// Files listed while editing the member patterns.
const PREVIEW_LIMIT: usize = 300;
/// Files listed in an asset's window.
const DETAIL_LIMIT: usize = 5000;

fn preview(repo: &Repo, members: &MemberSet, limit: usize) -> Result<MemberPreview> {
    let paths = repo.member_paths_working(members)?;
    let count = shown_count(paths.keys());
    Ok(MemberPreview { count, paths: paths.into_keys().take(limit).collect() })
}

/// How many files there are when each Unity `.meta` file goes with the file or
/// folder it belongs to (`Rock.fbx.meta` with `Rock.fbx`, `Props.meta` with
/// the files in `Props/`). A `.meta` whose file is missing counts on its own.
fn shown_count<'a>(paths: impl Iterator<Item = &'a String> + Clone) -> usize {
    let listed: BTreeSet<&str> = paths.clone().map(String::as_str).collect();
    let mut dirs: BTreeSet<&str> = BTreeSet::new();
    for p in &listed {
        let mut d = *p;
        while let Some((parent, _)) = d.rsplit_once('/') {
            if !dirs.insert(parent) {
                break;
            }
            d = parent;
        }
    }
    paths
        .filter(|p| !werk_unity::meta_target(p).is_some_and(|t| listed.contains(t) || dirs.contains(t)))
        .count()
}

/// Which files `members` would cover in the working copy (while editing).
pub fn preview_members(repo: &Repo, members: &[String]) -> Result<MemberPreview> {
    let members = check_members(members)?;
    preview(repo, &MemberSet::new(&members), PREVIEW_LIMIT)
}

/// The asset's manifest as it was in commit `rev` (it may have been renamed
/// or had other members back then).
fn manifest_at(repo: &Repo, rev: &str, id: &str) -> Result<Option<AssetManifest>> {
    Ok(repo
        .dir_files_at(rev, &manifest::assets_dir_rel())?
        .into_iter()
        .filter(|(p, _)| p.ends_with(".toml"))
        .filter_map(|(_, bytes)| manifest::parse(&String::from_utf8_lossy(&bytes)).ok())
        .find(|m| m.id == id))
}

// ---- editing ----------------------------------------------------------------

fn check_members(members: &[String]) -> Result<Vec<String>> {
    let mut out = Vec::new();
    for m in members {
        let m = manifest::normalize_member(m);
        if m.is_empty() {
            continue;
        }
        if m.split('/').any(|s| s == "..") || m.contains(':') {
            return other(format!("\"{m}\" lies outside the project"));
        }
        if m == "**" || m == "*" {
            return other("an asset cannot contain the whole project");
        }
        if !out.contains(&m) {
            out.push(m);
        }
    }
    if out.is_empty() {
        return other("add at least one file, folder or pattern");
    }
    Ok(out)
}

fn apply_input(m: &mut AssetManifest, input: AssetInput) -> Result<()> {
    let name = input.name.trim();
    if name.is_empty() {
        return other("the asset needs a name");
    }
    m.name = name.to_string();
    m.kind = match input.kind.trim() {
        "" => "other".into(),
        k => k.to_lowercase(),
    };
    m.description = input.description.map(|d| d.trim().to_string()).filter(|d| !d.is_empty());
    m.members = check_members(&input.members)?;
    m.thumbnail = input.thumbnail.map(|t| manifest::normalize_member(&t)).filter(|t| !t.is_empty());
    if m.thumbnail.as_deref().is_some_and(|t| t.split('/').any(|s| s == "..") || t.contains(':')) {
        return other("the picture must be a file in the project");
    }
    Ok(())
}

/// Writes a new custom picture (see [`AssetInput::thumbnail_image`]) for
/// `m` and points its manifest there; returns its path.
fn write_custom_picture(root: &std::path::Path, m: &mut AssetManifest, image: (&str, Vec<u8>)) -> Result<String> {
    let (ext, bytes) = image;
    let path = thumbs::custom_path(&m.id, ext);
    let full = root.join(&path);
    if let Some(dir) = full.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(&full, bytes)?;
    m.thumbnail = Some(path.clone());
    Ok(path)
}

/// Creates an asset and commits its manifest.
pub fn create(repo: &Repo, input: AssetInput) -> Result<AssetSummary> {
    let root = root(repo);
    let image = input.thumbnail_image.as_deref().map(thumbs::decode_upload).transpose()?;
    let mut m = AssetManifest {
        id: manifest::new_id(),
        name: String::new(),
        kind: String::new(),
        description: None,
        members: vec![],
        includes: vec![],
        thumbnail: None,
    };
    apply_input(&mut m, input)?;
    let (entries, _) = manifest::list(&root)?;
    if entries.iter().any(|e| e.manifest.name.eq_ignore_ascii_case(&m.name)) {
        return other(format!("there already is an asset called \"{}\"", m.name));
    }
    let path = manifest::path_for(&root, &m.name, None)?;
    let mut paths = vec![path.clone()];
    if let Some(image) = image {
        paths.push(write_custom_picture(&root, &mut m, image)?);
    }
    manifest::write(&root, &path, &m)?;
    repo.commit_paths(&paths, &format!("Add asset {}", m.name))?;
    let id = m.id.clone();
    detail(repo, &id).map(|d| d.asset)
}

/// Changes an asset's name, kind, description or members and commits it.
/// A new name also renames the manifest file; versions are kept (they refer to the id).
pub fn update(repo: &Repo, id: &str, input: AssetInput) -> Result<AssetSummary> {
    let root = root(repo);
    let entry = find(repo, id)?;
    let old_name = entry.manifest.name.clone();
    let mut m = entry.manifest.clone();
    let image = input.thumbnail_image.as_deref().map(thumbs::decode_upload).transpose()?;
    apply_input(&mut m, input)?;
    if image.is_some() {
        m.thumbnail = entry.manifest.thumbnail.clone().filter(|t| thumbs::is_custom(t));
    }
    let (entries, _) = manifest::list(&root)?;
    if entries.iter().any(|e| e.manifest.id != id && e.manifest.name.eq_ignore_ascii_case(&m.name)) {
        return other(format!("there already is an asset called \"{}\"", m.name));
    }
    if m == entry.manifest && image.is_none() {
        return detail(repo, id).map(|d| d.asset);
    }
    let mut pictures = Vec::new();
    if let Some(image) = image {
        pictures.push(write_custom_picture(&root, &mut m, image)?);
    }
    // A custom picture that is no longer used goes away.
    if let Some(old) = entry.manifest.thumbnail.as_deref().filter(|t| thumbs::is_custom(t)) {
        if m.thumbnail.as_deref() != Some(old) {
            match std::fs::remove_file(root.join(old)) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
                _ => pictures.push(old.to_string()),
            }
        }
    }
    let path = manifest::path_for(&root, &m.name, Some(&entry.path))?;
    manifest::write(&root, &path, &m)?;
    if path != entry.path {
        std::fs::remove_file(root.join(&entry.path))?;
    }
    let only_picture = {
        let mut before = entry.manifest.clone();
        before.thumbnail = m.thumbnail.clone();
        before == m
    };
    let message = if old_name != m.name {
        format!("Rename asset {old_name} to {}", m.name)
    } else if only_picture {
        format!("Change the picture of asset {}", m.name)
    } else {
        format!("Update asset {}", m.name)
    };
    let mut paths = vec![entry.path.clone()];
    if path != entry.path {
        paths.push(path);
    }
    paths.extend(pictures);
    paths.dedup();
    repo.commit_paths(&paths, &message)?;
    detail(repo, id).map(|d| d.asset)
}

/// Removes an asset's manifest (its files and versions stay) and commits that.
pub fn delete(repo: &Repo, id: &str) -> Result<()> {
    let entry = find(repo, id)?;
    if test_state(repo)?.is_some_and(|t| t.asset_id == id) {
        return other("finish the running test of this asset first");
    }
    std::fs::remove_file(root(repo).join(&entry.path))?;
    let mut paths = vec![entry.path.clone()];
    if let Some(picture) = entry.manifest.thumbnail.as_deref().filter(|t| thumbs::is_custom(t)) {
        if std::fs::remove_file(root(repo).join(picture)).is_ok() {
            paths.push(picture.to_string());
        }
    }
    repo.commit_paths(&paths, &format!("Remove asset {}", entry.manifest.name))?;
    Ok(())
}

// ---- versions ---------------------------------------------------------------

/// Publishes the current state of the asset as its next version. Uncommitted
/// changes to its files (and its manifest) are committed first with
/// `commit_message`; without one they make this fail.
pub fn publish(
    repo: &Repo,
    id: &str,
    note: &str,
    commit_message: Option<&str>,
    push: bool,
) -> Result<PublishResult> {
    let entry = find(repo, id)?;
    if test_state(repo)?.is_some_and(|t| t.asset_id == id) {
        return other("keep or discard the running test of this asset first");
    }
    let members = MemberSet::new(&entry.manifest.members);
    let status = repo.status()?;
    let mut pending = dirty_in(&status, &members);
    let manifest_committed = repo.in_head(&entry.path) && !status.iter().any(|e| e.path == entry.path);
    if !manifest_committed {
        pending.push(entry.path.clone());
    }
    if !pending.is_empty() {
        match commit_message.map(str::trim).filter(|m| !m.is_empty()) {
            Some(msg) => repo.commit_paths(&pending, msg)?,
            None => return other(format!("{} has uncommitted changes; commit them first", entry.manifest.name)),
        }
    }
    let (version, push_error) = repo.create_asset_version(id, &entry.manifest.name, note, push)?;
    Ok(PublishResult { version, push_error })
}

/// Fetches versions others published and, with `push`, uploads local ones.
pub fn sync(repo: &Repo, push: bool) -> Result<AssetSyncReport> {
    Ok(repo.sync_asset_versions(push)?)
}

// ---- restoring --------------------------------------------------------------

fn test_file(repo: &Repo) -> PathBuf {
    repo.git2().path().join("werk").join("asset-test.json")
}

pub fn test_state(repo: &Repo) -> Result<Option<TestState>> {
    match std::fs::read_to_string(test_file(repo)) {
        Ok(text) => Ok(serde_json::from_str(&text).ok()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

fn save_test_state(repo: &Repo, state: Option<&TestState>) -> Result<()> {
    let file = test_file(repo);
    match state {
        Some(s) => {
            std::fs::create_dir_all(file.parent().expect("has parent"))?;
            std::fs::write(&file, serde_json::to_string_pretty(s).map_err(|e| Error::Other(e.to_string()))?)?;
        }
        None => match std::fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e.into()),
            _ => {}
        },
    }
    Ok(())
}

/// Files of the asset now and when `commit` was made (members may have changed).
fn members_with(repo: &Repo, entry: &AssetEntry, commit: &str) -> Result<MemberSet> {
    let now = MemberSet::new(&entry.manifest.members);
    Ok(match manifest_at(repo, commit, &entry.manifest.id)? {
        Some(then) => now.union(&MemberSet::new(&then.members)),
        None => now,
    })
}

fn now_secs() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

fn restore_message(name: &str, label: &str) -> String {
    format!("Restore {name} to {label}")
}

/// Brings back version `number` of asset `id`, as a test or overwriting it.
pub fn restore(repo: &Repo, id: &str, number: u32, mode: RestoreMode, dirty: DirtyAction) -> Result<RestoreResult> {
    if let Some(t) = test_state(repo)? {
        return other(format!("{} {} is being tested; keep or discard that first", t.asset_name, t.label));
    }
    let entry = find(repo, id)?;
    let name = entry.manifest.name.clone();
    let version = repo
        .asset_versions(id)?
        .into_iter()
        .find(|v| v.number == number)
        .ok_or_else(|| Error::Other(format!("{name} has no version {number}")))?;
    let members = members_with(repo, &entry, &version.commit)?;

    let changes = repo.member_status(&members)?;
    let mut stash = None;
    if !changes.is_empty() {
        let paths: Vec<String> = changes
            .iter()
            .flat_map(|e| std::iter::once(e.path.clone()).chain(e.old_path.clone()))
            .collect::<BTreeSet<_>>()
            .into_iter()
            .collect();
        match dirty {
            DirtyAction::Abort => {
                return other(format!("{name} has {} uncommitted change(s)", changes.len()));
            }
            DirtyAction::Stash => {
                let msg = format!("werk: {name} before {} ({})", version.label, now_secs());
                repo.stash_push(&msg, &paths)?;
                stash = Some(msg);
            }
            DirtyAction::Discard => {
                let staged: Vec<String> =
                    changes.iter().filter(|e| e.staged.is_some()).map(|e| e.path.clone()).collect();
                repo.unstage(&staged)?;
                let left: Vec<String> = repo.member_status(&members)?.into_iter().map(|e| e.path).collect();
                repo.discard(&left)?;
            }
        }
    }

    let touched = repo.restore_members(&version.commit, &members)?;
    if touched.is_empty() {
        if let Some(msg) = &stash {
            unstash(repo, msg)?;
        }
        return other(format!("{name} already is at the state of {}", version.label));
    }
    match mode {
        RestoreMode::Test => save_test_state(
            repo,
            Some(&TestState {
                asset_id: id.to_string(),
                asset_name: name,
                number,
                label: version.label,
                commit: version.commit,
                stash: stash.clone(),
                paths: touched.clone(),
                started: now_secs(),
            }),
        )?,
        RestoreMode::Overwrite => repo.commit_paths(&touched, &restore_message(&name, &version.label))?,
    }
    Ok(RestoreResult { changed: touched.len(), stashed: stash.is_some() })
}

/// Re-applies and drops the stash with message `msg`.
fn unstash(repo: &Repo, msg: &str) -> Result<()> {
    let Some(s) = repo.stashes()?.into_iter().find(|s| s.message == msg) else {
        return other("the stash with your earlier changes is gone");
    };
    repo.cli().stash_apply(s.index, true)?;
    Ok(())
}

/// Ends the running test by committing what the asset's files look like now.
pub fn keep_test(repo: &Repo) -> Result<()> {
    let Some(t) = test_state(repo)? else { return other("no test is running") };
    let members = match manifest::find(&root(repo), &t.asset_id)? {
        Some(entry) => members_with(repo, &entry, &t.commit)?,
        None => MemberSet::new(&t.paths),
    };
    let paths: BTreeSet<String> = t.paths.iter().cloned().chain(dirty_in(&repo.status()?, &members)).collect();
    let paths: Vec<String> = paths.into_iter().collect();
    repo.commit_paths(&paths, &restore_message(&t.asset_name, &t.label))?;
    save_test_state(repo, None)
}

/// Ends the running test by putting the asset's files back to the last commit
/// and re-applying the changes that were stashed when the test began.
pub fn discard_test(repo: &Repo) -> Result<()> {
    let Some(t) = test_state(repo)? else { return other("no test is running") };
    let members = match manifest::find(&root(repo), &t.asset_id)? {
        Some(entry) => members_with(repo, &entry, &t.commit)?,
        None => MemberSet::new(&t.paths),
    };
    let changes = repo.member_status(&members)?;
    let staged: Vec<String> = changes.iter().filter(|e| e.staged.is_some()).map(|e| e.path.clone()).collect();
    repo.unstage(&staged)?;
    let left: Vec<String> = repo.member_status(&members)?.into_iter().map(|e| e.path).collect();
    repo.discard(&left)?;
    save_test_state(repo, None)?;
    if let Some(msg) = &t.stash {
        unstash(repo, msg)?;
    }
    Ok(())
}

/// Member files of `id` in the working copy (for thumbnails and the like).
pub fn member_files(repo: &Repo, id: &str) -> Result<Vec<String>> {
    let entry = find(repo, id)?;
    Ok(repo.member_paths_working(&MemberSet::new(&entry.manifest.members))?.into_keys().collect())
}

/// Manifest of `id` in the working copy.
pub fn manifest_of(repo: &Repo, id: &str) -> Result<AssetManifest> {
    Ok(find(repo, id)?.manifest)
}


#[cfg(test)]
mod meta_count {
    #[test]
    fn meta_files_count_with_their_file() {
        let paths: Vec<String> = [
            "A/Props.meta",
            "A/Props/Rock.fbx",
            "A/Props/Rock.fbx.meta",
            "A/Props/M.mat",
            "A/Props/M.mat.meta",
            "A/Props/Gone.png.meta",
        ]
        .map(String::from)
        .into();
        // Rock.fbx, M.mat and the orphaned Gone.png.meta.
        assert_eq!(super::shown_count(paths.iter()), 3);
    }
}
