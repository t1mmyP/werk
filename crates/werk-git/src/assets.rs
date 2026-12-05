//! Git side of werk. assets: which files belong to an asset (member patterns),
//! published versions (refs under `refs/werk/assets/<id>/vNNN`), syncing them
//! with the remote, and restoring an asset's files from a version.
//!
//! A version is an annotated tag object (author, date, note) that points at a
//! commit. It lives in its own ref namespace so the project's tag list and
//! releases stay clean. Version numbers count up per asset; the remote decides
//! who gets a number: pushing a ref that already exists there is refused
//! (`--force-with-lease=<ref>:`), and the loser is renumbered.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

use git2::{DiffOptions, ObjectType, Oid, Sort, TreeWalkMode, TreeWalkResult};
use serde::Serialize;

use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::types::{ChangeKind, CommitInfo, StatusEntry};

/// Local versions: `refs/werk/assets/<asset id>/v003`.
pub const ASSET_REFS: &str = "refs/werk/assets/";
/// The remote's versions as last fetched: `refs/werk/remote/assets/<asset id>/v003`.
pub const REMOTE_ASSET_REFS: &str = "refs/werk/remote/assets/";

// ---- member patterns --------------------------------------------------------

/// The files an asset consists of, given as repo-relative paths, folders or
/// glob patterns (`*` and `?` within one path segment, `**` across segments).
///
/// A pattern that matches a folder includes everything below it, and Unity's
/// `.meta` file of a matched file or folder belongs to it automatically.
#[derive(Debug, Clone, Default)]
pub struct MemberSet {
    patterns: Vec<Vec<String>>,
}

impl MemberSet {
    pub fn new<S: AsRef<str>>(patterns: &[S]) -> Self {
        let patterns = patterns
            .iter()
            .map(|p| {
                p.as_ref()
                    .trim()
                    .replace('\\', "/")
                    .split('/')
                    .filter(|s| !s.is_empty() && *s != ".")
                    .map(String::from)
                    .collect::<Vec<_>>()
            })
            .filter(|segs| !segs.is_empty())
            .collect();
        Self { patterns }
    }

    /// Both sets together.
    pub fn union(&self, other: &MemberSet) -> MemberSet {
        let mut patterns = self.patterns.clone();
        for p in &other.patterns {
            if !patterns.contains(p) {
                patterns.push(p.clone());
            }
        }
        Self { patterns }
    }

    pub fn is_empty(&self) -> bool {
        self.patterns.is_empty()
    }

    pub fn matches(&self, path: &str) -> bool {
        let segs: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
        if segs.is_empty() {
            return false;
        }
        if self.patterns.iter().any(|p| matches_or_below(p, &segs)) {
            return true;
        }
        // `Hero.mat.meta` belongs to `Hero.mat`, `Hero.meta` to the folder `Hero`.
        if let Some(last) = segs.last().and_then(|l| l.strip_suffix(".meta")).filter(|l| !l.is_empty()) {
            let mut base = segs.clone();
            *base.last_mut().expect("not empty") = last;
            return self.patterns.iter().any(|p| matches_or_below(p, &base));
        }
        false
    }

    /// Folders to search for members (`""`: the whole tree). For a pattern
    /// without wildcards this is its parent folder, so `.meta` siblings are found.
    fn roots(&self) -> Vec<String> {
        let mut roots: Vec<String> = self
            .patterns
            .iter()
            .map(|p| {
                let literal = p.iter().take_while(|s| !has_wildcard(s)).count();
                let take = if literal == p.len() { literal - 1 } else { literal };
                p[..take].join("/")
            })
            .collect();
        roots.sort();
        roots.dedup();
        // Drop roots inside other roots.
        let all = roots.clone();
        roots.retain(|r| !all.iter().any(|o| o != r && (o.is_empty() || r.starts_with(&format!("{o}/")))));
        roots
    }
}

fn has_wildcard(s: &str) -> bool {
    s.contains(['*', '?', '['])
}

/// The pattern matches the path itself or one of the folders it lies in.
fn matches_or_below(pattern: &[String], segs: &[&str]) -> bool {
    (1..=segs.len()).any(|k| segments_match(pattern, &segs[..k]))
}

fn segments_match(pattern: &[String], segs: &[&str]) -> bool {
    match pattern.split_first() {
        None => segs.is_empty(),
        Some((first, rest)) if first == "**" => {
            segments_match(rest, segs) || (!segs.is_empty() && segments_match(pattern, &segs[1..]))
        }
        Some((first, rest)) => {
            !segs.is_empty() && segment_match(first.as_bytes(), segs[0].as_bytes()) && segments_match(rest, &segs[1..])
        }
    }
}

/// `*` and `?` within one segment.
fn segment_match(p: &[u8], s: &[u8]) -> bool {
    let (mut pi, mut si) = (0, 0);
    let (mut star, mut mark) = (None, 0);
    while si < s.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == s[si]) {
            pi += 1;
            si += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star = Some(pi);
            mark = si;
            pi += 1;
        } else if let Some(st) = star {
            pi = st + 1;
            mark += 1;
            si = mark;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

// ---- versions -----------------------------------------------------------------

/// One published version of an asset.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetVersion {
    pub number: u32,
    /// `v003`
    pub label: String,
    pub commit: String,
    pub short_commit: String,
    pub author: String,
    pub email: String,
    pub time: i64,
    /// What the author wrote when publishing (may be empty).
    pub note: String,
    /// The asset's name when this version was published.
    pub asset_name: Option<String>,
    /// Whether the remote has this version; `None` without a remote.
    pub published: Option<bool>,
}

pub fn version_label(number: u32) -> String {
    format!("v{number:03}")
}

fn parse_version_ref(name: &str, prefix: &str) -> Option<(String, u32)> {
    let rest = name.strip_prefix(prefix)?;
    let (id, version) = rest.split_once('/')?;
    let number = version.strip_prefix('v')?.parse().ok()?;
    Some((id.to_string(), number))
}

const TRAILER_ID: &str = "Werk-Asset: ";
const TRAILER_NAME: &str = "Werk-Asset-Name: ";
const TRAILER_VERSION: &str = "Werk-Version: ";

fn tag_message(note: &str, id: &str, name: &str, number: u32) -> String {
    let note = note.trim();
    let mut msg = String::new();
    if !note.is_empty() {
        msg.push_str(note);
        msg.push_str("\n\n");
    } else {
        msg.push_str(&format!("{name} {}\n\n", version_label(number)));
    }
    msg.push_str(&format!("{TRAILER_ID}{id}\n{TRAILER_NAME}{name}\n{TRAILER_VERSION}{number}\n"));
    msg
}

/// (note, asset name) from a version's tag message.
fn parse_tag_message(msg: &str) -> (String, Option<String>) {
    let mut name = None;
    let mut body = Vec::new();
    for line in msg.lines() {
        if let Some(n) = line.strip_prefix(TRAILER_NAME) {
            name = Some(n.trim().to_string());
        } else if line.starts_with(TRAILER_ID) || line.starts_with(TRAILER_VERSION) {
        } else {
            body.push(line);
        }
    }
    let note = body.join("\n").trim().to_string();
    // A version published without a note carries "<name> vNNN" as its subject.
    let generated = name.as_ref().is_some_and(|n| {
        note.strip_prefix(n.as_str()).and_then(|r| r.trim().strip_prefix('v')).is_some_and(|d| d.chars().all(|c| c.is_ascii_digit()))
    });
    (if generated { String::new() } else { note }, name)
}

/// What [`Repo::sync_asset_versions`] did.
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetSyncReport {
    /// False without a remote.
    pub remote: bool,
    /// Versions that came from the remote.
    pub fetched: usize,
    /// Versions uploaded to the remote.
    pub pushed: usize,
    /// Local versions that had to take a new number because someone else
    /// published that number first: (asset id, old number, new number).
    pub renumbered: Vec<(String, u32, u32)>,
}

impl Repo {
    // ---- members ------------------------------------------------------------

    /// Member files in the tree of commit `rev`, with their blob ids.
    pub fn member_paths_at(&self, rev: &str, members: &MemberSet) -> Result<BTreeMap<String, Oid>> {
        let tree = self.resolve_commit(rev)?.tree()?;
        let mut out = BTreeMap::new();
        for root in members.roots() {
            let sub = if root.is_empty() {
                tree.clone()
            } else {
                match tree.get_path(Path::new(&root)) {
                    Ok(e) if e.kind() == Some(ObjectType::Tree) => self.inner.find_tree(e.id())?,
                    _ => continue,
                }
            };
            let base = if root.is_empty() { String::new() } else { format!("{root}/") };
            sub.walk(TreeWalkMode::PreOrder, |dir, entry| {
                if entry.kind() == Some(ObjectType::Blob) {
                    if let Some(name) = entry.name() {
                        let path = format!("{base}{dir}{name}");
                        if members.matches(&path) {
                            out.insert(path, entry.id());
                        }
                    }
                }
                TreeWalkResult::Ok
            })?;
        }
        Ok(out)
    }

    /// Member files in the working copy: everything git knows (index) plus
    /// untracked files, with the index's blob id (`None` for untracked).
    pub fn member_paths_working(&self, members: &MemberSet) -> Result<BTreeMap<String, Option<Oid>>> {
        let mut out = BTreeMap::new();
        for entry in self.inner.index()?.iter() {
            let path = String::from_utf8_lossy(&entry.path).into_owned();
            if members.matches(&path) {
                out.insert(path, Some(entry.id));
            }
        }
        for e in self.status()? {
            if e.unstaged == Some(ChangeKind::Untracked) && members.matches(&e.path) {
                out.entry(e.path).or_insert(None);
            }
        }
        Ok(out)
    }

    /// Uncommitted changes to member files.
    pub fn member_status(&self, members: &MemberSet) -> Result<Vec<StatusEntry>> {
        Ok(self
            .status()?
            .into_iter()
            .filter(|e| members.matches(&e.path) || e.old_path.as_deref().is_some_and(|p| members.matches(p)))
            .collect())
    }

    /// Commits that changed member files, newest first (at most `limit`).
    pub fn member_commits(&self, members: &MemberSet, limit: usize) -> Result<Vec<CommitInfo>> {
        if self.inner.head().is_err() || members.is_empty() {
            return Ok(vec![]);
        }
        let roots = members.roots();
        let mut walk = self.inner.revwalk()?;
        walk.push_head()?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
        let labels = self.ref_labels()?;
        let unpushed = self.unpushed()?;
        let mut out = Vec::new();
        // Big histories: look at the newest commits only.
        for oid in walk.take(20_000) {
            let commit = self.inner.find_commit(oid?)?;
            let tree = commit.tree()?;
            let parent = commit.parents().next().map(|p| p.tree()).transpose()?;
            let mut opts = DiffOptions::new();
            if !roots.iter().any(String::is_empty) {
                for r in &roots {
                    opts.pathspec(r);
                }
            }
            let diff = self.inner.diff_tree_to_tree(parent.as_ref(), Some(&tree), Some(&mut opts))?;
            let touched = diff.deltas().any(|d| {
                [d.old_file().path(), d.new_file().path()]
                    .into_iter()
                    .flatten()
                    .any(|p| members.matches(&p.to_string_lossy().replace('\\', "/")))
            });
            if touched {
                let mut info = self.commit_info(&commit, &labels);
                info.pushed = !unpushed.contains(&commit.id());
                out.push(info);
                if out.len() >= limit {
                    break;
                }
            }
        }
        Ok(out)
    }

    /// Repo-relative path and content of every file directly in folder `dir`
    /// of commit `rev` (e.g. the asset manifests as they were back then).
    pub fn dir_files_at(&self, rev: &str, dir: &str) -> Result<Vec<(String, Vec<u8>)>> {
        let tree = self.resolve_commit(rev)?.tree()?;
        let Ok(entry) = tree.get_path(Path::new(dir)) else { return Ok(vec![]) };
        let Ok(sub) = self.inner.find_tree(entry.id()) else { return Ok(vec![]) };
        let mut out = Vec::new();
        for e in sub.iter() {
            if e.kind() == Some(ObjectType::Blob) {
                let blob = self.inner.find_blob(e.id())?;
                out.push((format!("{dir}/{}", e.name().unwrap_or_default()), blob.content().to_vec()));
            }
        }
        Ok(out)
    }

    // ---- restoring ------------------------------------------------------------

    /// Puts the member files back the way they were in commit `rev`, in the
    /// working copy only (an ordinary unstaged change). Files that are members
    /// now but did not exist back then are deleted. Only files that differ are
    /// written, so engines do not re-import the whole asset. Returns the paths
    /// that changed.
    pub fn restore_members(&self, rev: &str, members: &MemberSet) -> Result<Vec<String>> {
        let commit = self.resolve_commit(rev)?.id().to_string();
        let then = self.member_paths_at(&commit, members)?;
        let now = self.member_paths_working(members)?;
        let dirty: BTreeSet<String> = self
            .member_status(members)?
            .into_iter()
            .filter(|e| e.unstaged.is_some())
            .map(|e| e.path)
            .collect();
        let restore: Vec<String> = then
            .iter()
            .filter(|(p, oid)| dirty.contains(*p) || now.get(*p) != Some(&Some(**oid)))
            .map(|(p, _)| p.clone())
            .collect();
        let remove: Vec<String> =
            now.keys().filter(|p| !then.contains_key(*p) && self.workdir.join(p).is_file()).cloned().collect();
        if !restore.is_empty() {
            let src = format!("--source={commit}");
            self.cli().run_with_paths(&["restore", &src, "--worktree"], &restore)?;
        }
        for p in &remove {
            std::fs::remove_file(self.workdir.join(p))?;
        }
        let mut touched: Vec<String> = restore.into_iter().chain(remove).collect();
        touched.sort();
        Ok(touched)
    }

    /// Commits exactly `paths` (their state on disk, deletions included) and
    /// nothing else that may be staged.
    pub fn commit_paths(&self, paths: &[String], message: &str) -> Result<()> {
        if message.trim().is_empty() {
            return Err(Error::Other("commit message must not be empty".into()));
        }
        let head = self.inner.head().ok().and_then(|h| h.peel_to_tree().ok());
        let index = self.inner.index()?;
        // git refuses pathspecs it knows nothing about (e.g. an untracked file deleted again).
        let known: Vec<String> = paths
            .iter()
            .filter(|p| {
                self.workdir.join(p).exists()
                    || index.get_path(Path::new(p), 0).is_some()
                    || head.as_ref().is_some_and(|t| t.get_path(Path::new(p)).is_ok())
            })
            .cloned()
            .collect();
        if known.is_empty() {
            return Err(Error::Other("there is nothing to commit".into()));
        }
        let cli = self.cli();
        cli.stage(&known)?;
        cli.run_with_paths(&["commit", "--only", "--cleanup=strip", "-m", message.trim()], &known)?;
        Ok(())
    }

    // ---- versions -------------------------------------------------------------

    fn version_refs(&self, prefix: &str, id: Option<&str>) -> Result<BTreeMap<(String, u32), Oid>> {
        let glob = match id {
            Some(id) => format!("{prefix}{id}/*"),
            None => format!("{prefix}*"),
        };
        let mut out = BTreeMap::new();
        for r in self.inner.references_glob(&glob)? {
            let r = r?;
            let (Some(name), Some(target)) = (r.name(), r.target()) else { continue };
            if let Some(key) = parse_version_ref(name, prefix) {
                out.insert(key, target);
            }
        }
        Ok(out)
    }

    /// Whether a remote is configured (versions are synced with it).
    pub fn has_remote(&self) -> bool {
        self.default_remote().is_ok()
    }

    /// Whether HEAD points at a commit (false in a fresh repository).
    pub fn has_head(&self) -> bool {
        self.inner.head().ok().and_then(|h| h.peel_to_commit().ok()).is_some()
    }

    /// Whether `path` exists in the last commit.
    pub fn in_head(&self, path: &str) -> bool {
        self.inner.head().ok().and_then(|h| h.peel_to_tree().ok()).is_some_and(|t| t.get_path(Path::new(path)).is_ok())
    }

    /// The asset's versions, newest first.
    pub fn asset_versions(&self, id: &str) -> Result<Vec<AssetVersion>> {
        let local = self.version_refs(ASSET_REFS, Some(id))?;
        let remote = self.version_refs(REMOTE_ASSET_REFS, Some(id))?;
        let has_remote = self.has_remote();
        let mut out = Vec::new();
        for ((_, number), oid) in &local {
            let Ok(tag) = self.inner.find_tag(*oid) else { continue };
            let commit = tag.target_id().to_string();
            let (author, email, time) = tag
                .tagger()
                .map(|s| (s.name().unwrap_or_default().to_string(), s.email().unwrap_or_default().to_string(), s.when().seconds()))
                .unwrap_or_default();
            let (note, asset_name) = parse_tag_message(tag.message().unwrap_or_default());
            out.push(AssetVersion {
                number: *number,
                label: version_label(*number),
                short_commit: commit[..7.min(commit.len())].to_string(),
                commit,
                author,
                email,
                time,
                note,
                asset_name,
                published: has_remote.then(|| remote.get(&(id.to_string(), *number)) == Some(oid)),
            });
        }
        out.sort_by(|a, b| b.number.cmp(&a.number));
        Ok(out)
    }

    /// The number the next version of `id` gets, judging by the local and the
    /// last fetched remote versions.
    fn next_version_number(&self, id: &str) -> Result<u32> {
        let local = self.version_refs(ASSET_REFS, Some(id))?;
        let remote = self.version_refs(REMOTE_ASSET_REFS, Some(id))?;
        Ok(local.keys().chain(remote.keys()).map(|(_, n)| *n).max().unwrap_or(0) + 1)
    }

    /// Writes an annotated tag object for a version and points `refname` at it;
    /// fails when `refname` exists already.
    fn write_version(&self, refname: &str, commit: &str, message: &str) -> Result<Oid> {
        let cli = self.cli();
        let ident = cli.run(&["var", "GIT_COMMITTER_IDENT"])?;
        let tag_name = refname.trim_start_matches("refs/");
        let object = format!("object {commit}\ntype commit\ntag {tag_name}\ntagger {}\n\n{message}", ident.trim());
        let oid = cli.run_with_input(&["mktag"], Some(object.as_bytes()))?;
        let oid = oid.trim();
        cli.run(&["update-ref", "-m", "werk: asset version", refname, oid, ""])?;
        Ok(Oid::from_str(oid)?)
    }

    /// Publishes the current commit as the next version of asset `id`.
    ///
    /// With a remote, the remote's versions are fetched first (best effort:
    /// offline it just counts locally) and, with `push`, the new version is
    /// uploaded right away; if someone else took the number meanwhile, this one
    /// is renumbered. Returns the version and, when uploading failed, why.
    pub fn create_asset_version(
        &self,
        id: &str,
        name: &str,
        note: &str,
        push: bool,
    ) -> Result<(AssetVersion, Option<String>)> {
        if id.is_empty() || id.contains(['/', ' ', '*']) {
            return Err(Error::Other(format!("invalid asset id: {id}")));
        }
        let head = self
            .inner
            .head()
            .ok()
            .and_then(|h| h.peel_to_commit().ok())
            .ok_or_else(|| Error::Other("the project has no commit yet".into()))?
            .id()
            .to_string();
        let mut push_error = None;
        if self.has_remote() {
            if let Err(e) = self.fetch_asset_versions() {
                push_error = push.then(|| e.to_string());
            }
        }
        let number = self.next_version_number(id)?;
        let refname = format!("{ASSET_REFS}{id}/{}", version_label(number));
        let tag = self.write_version(&refname, &head, &tag_message(note, id, name, number))?;
        if push && push_error.is_none() && self.has_remote() {
            if let Err(e) = self.sync_asset_versions(true) {
                push_error = Some(e.to_string());
            }
        }
        // Renumbering writes a new tag object; find the version by its commit and note.
        let versions = self.asset_versions(id)?;
        let version = versions
            .iter()
            .find(|v| self.version_refs(ASSET_REFS, Some(id)).ok().and_then(|m| m.get(&(id.to_string(), v.number)).copied()) == Some(tag))
            .or_else(|| versions.iter().find(|v| v.commit == head && v.note == parse_tag_message(&tag_message(note, id, name, 0)).0))
            .cloned()
            .ok_or_else(|| Error::Other("the new version could not be read back".into()))?;
        Ok((version, push_error))
    }

    /// Fetches the remote's versions into [`REMOTE_ASSET_REFS`].
    fn fetch_asset_versions(&self) -> Result<()> {
        let remote = self.default_remote()?;
        let spec = format!("+{ASSET_REFS}*:{REMOTE_ASSET_REFS}*");
        self.cli().run(&["fetch", "--prune", "--no-tags", "--no-write-fetch-head", &remote, &spec])?;
        Ok(())
    }

    /// Brings local and remote versions together: versions only the remote
    /// has are added locally; a local version whose number the remote gave to
    /// a different version is renumbered; with `push`, versions only this
    /// machine has are uploaded. Without a remote this does nothing.
    pub fn sync_asset_versions(&self, push: bool) -> Result<AssetSyncReport> {
        let mut report = AssetSyncReport::default();
        let Ok(remote_name) = self.default_remote() else { return Ok(report) };
        report.remote = true;
        let cli = self.cli();
        let mut last_error = None;
        for _attempt in 0..3 {
            self.fetch_asset_versions()?;
            let remote = self.version_refs(REMOTE_ASSET_REFS, None)?;
            let mut local = self.version_refs(ASSET_REFS, None)?;

            for ((id, number), oid) in &remote {
                let refname = format!("{ASSET_REFS}{id}/{}", version_label(*number));
                match local.get(&(id.clone(), *number)) {
                    None => {
                        cli.run(&["update-ref", "-m", "werk: asset version from remote", &refname, &oid.to_string(), ""])?;
                        local.insert((id.clone(), *number), *oid);
                        report.fetched += 1;
                    }
                    Some(mine) if mine != oid => {
                        // Someone else published this number first: ours moves up.
                        let new = self.renumber(id, *number, *mine, &remote, &local)?;
                        local.insert((id.clone(), new), *mine);
                        local.insert((id.clone(), *number), *oid);
                        report.renumbered.push((id.clone(), *number, new));
                    }
                    Some(_) => {}
                }
            }
            if !push {
                return Ok(report);
            }
            let local = self.version_refs(ASSET_REFS, None)?;
            let pending: Vec<(String, Oid)> = local
                .iter()
                .filter(|(key, _)| !remote.contains_key(*key))
                .map(|((id, n), oid)| (format!("{ASSET_REFS}{id}/{}", version_label(*n)), *oid))
                .collect();
            if pending.is_empty() {
                return Ok(report);
            }
            let mut args: Vec<String> = vec!["push".into(), "--porcelain".into(), remote_name.clone()];
            // An empty expectation means: the ref must not exist on the remote yet.
            args.extend(pending.iter().map(|(r, _)| format!("--force-with-lease={r}:")));
            args.extend(pending.iter().map(|(r, _)| format!("{r}:{r}")));
            let argv: Vec<&str> = args.iter().map(String::as_str).collect();
            match cli.run(&argv) {
                Ok(_) => {
                    for (r, oid) in &pending {
                        let mirror = r.replacen(ASSET_REFS, REMOTE_ASSET_REFS, 1);
                        cli.run(&["update-ref", &mirror, &oid.to_string()])?;
                    }
                    report.pushed += pending.len();
                    return Ok(report);
                }
                // Someone published the same number meanwhile: fetch, renumber, retry.
                Err(e) => last_error = Some(e),
            }
        }
        Err(last_error.unwrap_or_else(|| Error::Other("could not publish asset versions".into())))
    }

    /// Moves local version `number` of `id` (tag object `oid`) to the next free
    /// number. Returns the new number.
    fn renumber(
        &self,
        id: &str,
        number: u32,
        oid: Oid,
        remote: &BTreeMap<(String, u32), Oid>,
        local: &BTreeMap<(String, u32), Oid>,
    ) -> Result<u32> {
        let new = local
            .keys()
            .chain(remote.keys())
            .filter(|(i, _)| i == id)
            .map(|(_, n)| *n)
            .max()
            .unwrap_or(number)
            + 1;
        let tag = self.inner.find_tag(oid)?;
        let (note, name) = parse_tag_message(tag.message().unwrap_or_default());
        let name = name.unwrap_or_else(|| id.to_string());
        let old_ref = format!("{ASSET_REFS}{id}/{}", version_label(number));
        let new_ref = format!("{ASSET_REFS}{id}/{}", version_label(new));
        self.write_version(&new_ref, &tag.target_id().to_string(), &tag_message(&note, id, &name, new))?;
        // The remote's version takes the old number (set by the caller's loop or the next sync).
        let theirs = remote.get(&(id.to_string(), number)).copied();
        match theirs {
            Some(t) => self.cli().run(&["update-ref", &old_ref, &t.to_string(), &oid.to_string()])?,
            None => self.cli().run(&["update-ref", "-d", &old_ref, &oid.to_string()])?,
        };
        Ok(new)
    }

    /// Versions of all assets, keyed by asset id (newest first per asset).
    pub fn all_asset_versions(&self) -> Result<HashMap<String, Vec<AssetVersion>>> {
        let ids: BTreeSet<String> = self.version_refs(ASSET_REFS, None)?.into_keys().map(|(id, _)| id).collect();
        let mut out = HashMap::new();
        for id in ids {
            out.insert(id.clone(), self.asset_versions(&id)?);
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn member_patterns() {
        let m = MemberSet::new(&["Content/Hero/**", "Assets/Props/Rock.prefab", "source/*.blend", "Maps/Level?"]);
        assert!(m.matches("Content/Hero/SK_Hero.uasset"));
        assert!(m.matches("Content/Hero/Materials/M_Skin.uasset"));
        assert!(!m.matches("Content/HeroOld/x.uasset"));
        assert!(m.matches("Assets/Props/Rock.prefab"));
        assert!(m.matches("Assets/Props/Rock.prefab.meta"));
        assert!(!m.matches("Assets/Props/Rock2.prefab"));
        assert!(m.matches("source/hero.blend"));
        assert!(!m.matches("source/old/hero.blend"));
        // A matched folder brings everything below it.
        assert!(m.matches("Maps/Level1/a.umap"));

        let folder = MemberSet::new(&["Assets/Hero/"]);
        assert!(folder.matches("Assets/Hero/Body.mat"));
        assert!(folder.matches("Assets/Hero.meta"));
        assert!(!folder.matches("Assets/HeroB/x"));
    }

    #[test]
    fn roots() {
        let m = MemberSet::new(&["Content/Hero/**", "Content/Hero/Mat/*.uasset", "Assets/Rock.prefab"]);
        assert_eq!(m.roots(), vec!["Assets".to_string(), "Content/Hero".to_string()]);
        assert_eq!(MemberSet::new(&["**/*.fbx", "a/b"]).roots(), vec![String::new()]);
    }

    #[test]
    fn tag_messages() {
        let msg = tag_message("Neue Haare\n\nmit Physik", "01ABC", "Hero", 3);
        assert_eq!(parse_tag_message(&msg), ("Neue Haare\n\nmit Physik".into(), Some("Hero".into())));
        let msg = tag_message("", "01ABC", "Hero", 3);
        assert_eq!(parse_tag_message(&msg), (String::new(), Some("Hero".into())));
    }
}
