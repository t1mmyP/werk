use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};

use git2::{
    BranchType, DiffFindOptions, DiffOptions, Oid, Repository, RepositoryState, Sort, Status,
    StatusOptions,
};

use crate::cli::{GitAuth, GitCli};
use crate::diff;
use crate::error::{Error, Result};
use crate::graph;
use crate::types::*;

/// Largest file the preview commands hand to the UI.
const MAX_PREVIEW_BYTES: u64 = 512 * 1024 * 1024;

/// Read access to a repository (libgit2) plus a [`GitCli`] for mutations.
///
/// `Repo` is cheap to open; callers may open one per operation instead of
/// sharing it across threads (`git2::Repository` is `Send` but not `Sync`).
pub struct Repo {
    pub(crate) inner: Repository,
    pub(crate) workdir: PathBuf,
    auth: GitAuth,
}

impl Repo {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        let inner = Repository::discover(path).map_err(|e| match e.code() {
            git2::ErrorCode::NotFound => Error::NotARepository(path.to_path_buf()),
            _ => Error::Git(e),
        })?;
        let workdir = inner
            .workdir()
            .ok_or_else(|| Error::Other("bare repositories are not supported yet".into()))?
            .to_path_buf();
        Ok(Self { inner, workdir, auth: GitAuth::default() })
    }

    /// Creates a new repository via `git init` and opens it.
    pub fn init(path: impl AsRef<Path>) -> Result<Self> {
        std::fs::create_dir_all(path.as_ref())?;
        GitCli::new(path.as_ref()).run(&["init"])?;
        Self::open(path)
    }

    pub fn workdir(&self) -> &Path {
        &self.workdir
    }

    /// Uses `auth` (account credentials, SSH key, ...) for all git CLI calls.
    pub fn with_auth(mut self, auth: GitAuth) -> Self {
        self.auth = auth;
        self
    }

    pub fn cli(&self) -> GitCli {
        GitCli::new(&self.workdir).with_auth(self.auth.clone())
    }

    /// URLs of all remotes, as `(name, fetch_url)`.
    pub fn remote_urls(&self) -> Result<Vec<(String, String)>> {
        let mut out = Vec::new();
        for name in self.inner.remotes()?.iter().flatten() {
            if let Ok(r) = self.inner.find_remote(name) {
                out.push((name.to_string(), r.url().unwrap_or_default().to_string()));
            }
        }
        Ok(out)
    }

    pub fn git2(&self) -> &Repository {
        &self.inner
    }

    /// Upstream of the current branch, e.g. `origin/main`, if configured.
    pub fn head_upstream(&self) -> Option<String> {
        let head = self.inner.head().ok()?;
        let name = head.shorthand()?;
        let branch = self.inner.find_branch(name, BranchType::Local).ok()?;
        let up = branch.upstream().ok()?;
        up.name().ok()?.map(String::from)
    }

    pub fn info(&self) -> Result<RepoInfo> {
        let repo = &self.inner;
        let is_unborn = repo.head().is_err();
        let is_detached = repo.head_detached().unwrap_or(false);
        let head_branch = if is_detached {
            None
        } else if let Ok(head) = repo.head() {
            head.shorthand().map(String::from)
        } else {
            // Unborn: read the symbolic target directly, e.g. refs/heads/main.
            repo.find_reference("HEAD").ok().and_then(|r| {
                r.symbolic_target().map(|t| t.trim_start_matches("refs/heads/").to_string())
            })
        };
        let head_commit = repo.head().ok().and_then(|h| h.target()).map(|o| o.to_string());
        let state = match repo.state() {
            RepositoryState::Clean => None,
            RepositoryState::Merge => Some("merge"),
            RepositoryState::Revert | RepositoryState::RevertSequence => Some("revert"),
            RepositoryState::CherryPick | RepositoryState::CherryPickSequence => Some("cherry-pick"),
            RepositoryState::Bisect => Some("bisect"),
            RepositoryState::Rebase
            | RepositoryState::RebaseInteractive
            | RepositoryState::RebaseMerge => Some("rebase"),
            RepositoryState::ApplyMailbox | RepositoryState::ApplyMailboxOrRebase => Some("am"),
        }
        .map(String::from);
        let remotes = repo.remotes()?.iter().flatten().map(String::from).collect();
        let path = self.workdir.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
        let name = Path::new(&path)
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.clone());
        let last_synced = last_synced(repo.path(), repo.commondir());
        Ok(RepoInfo { path, name, head_branch, head_commit, is_detached, is_unborn, state, remotes, last_synced })
    }

    pub fn status(&self) -> Result<Vec<StatusEntry>> {
        let mut opts = StatusOptions::new();
        opts.include_untracked(true)
            .recurse_untracked_dirs(true)
            .renames_head_to_index(true)
            .include_ignored(false);
        let statuses = self.inner.statuses(Some(&mut opts))?;
        let sides = self.conflict_sides().unwrap_or_default();
        let mut out = Vec::with_capacity(statuses.len());
        for entry in statuses.iter() {
            let s = entry.status();
            let path = entry.path().unwrap_or_default().to_string();

            if s.contains(Status::CONFLICTED) {
                let conflict = sides.get(&path).copied();
                out.push(StatusEntry {
                    path,
                    old_path: None,
                    staged: None,
                    unstaged: Some(ChangeKind::Conflicted),
                    conflict,
                });
                continue;
            }
            let old_path = entry
                .head_to_index()
                .filter(|_| s.contains(Status::INDEX_RENAMED))
                .and_then(|d| d.old_file().path().map(|p| p.to_string_lossy().replace('\\', "/")));

            let staged = if s.contains(Status::INDEX_NEW) {
                Some(ChangeKind::Added)
            } else if s.contains(Status::INDEX_MODIFIED) {
                Some(ChangeKind::Modified)
            } else if s.contains(Status::INDEX_DELETED) {
                Some(ChangeKind::Deleted)
            } else if s.contains(Status::INDEX_RENAMED) {
                Some(ChangeKind::Renamed)
            } else if s.contains(Status::INDEX_TYPECHANGE) {
                Some(ChangeKind::Typechange)
            } else {
                None
            };
            let unstaged = if s.contains(Status::WT_NEW) {
                Some(ChangeKind::Untracked)
            } else if s.contains(Status::WT_MODIFIED) {
                Some(ChangeKind::Modified)
            } else if s.contains(Status::WT_DELETED) {
                Some(ChangeKind::Deleted)
            } else if s.contains(Status::WT_RENAMED) {
                Some(ChangeKind::Renamed)
            } else if s.contains(Status::WT_TYPECHANGE) {
                Some(ChangeKind::Typechange)
            } else {
                None
            };
            if staged.is_some() || unstaged.is_some() {
                out.push(StatusEntry { path, old_path, staged, unstaged, conflict: None });
            }
        }
        out.sort_by(|a, b| a.path.cmp(&b.path));
        Ok(out)
    }

    /// For every conflicted path, which index stages (base / ours / theirs) exist.
    fn conflict_sides(&self) -> Result<HashMap<String, ConflictSides>> {
        let mut index = self.inner.index()?;
        // libgit2 caches the index; the git CLI may have changed it since.
        index.read(true)?;
        let mut out = HashMap::new();
        if !index.has_conflicts() {
            return Ok(out);
        }
        for c in index.conflicts()? {
            let c = c?;
            let Some(entry) = c.our.as_ref().or(c.their.as_ref()).or(c.ancestor.as_ref()) else { continue };
            let path = String::from_utf8_lossy(&entry.path).into_owned();
            out.insert(
                path,
                ConflictSides { base: c.ancestor.is_some(), ours: c.our.is_some(), theirs: c.their.is_some() },
            );
        }
        Ok(out)
    }

    pub fn branches(&self) -> Result<Vec<BranchInfo>> {
        let mut out = Vec::new();
        for item in self.inner.branches(None)? {
            let (branch, ty) = item?;
            let Some(name) = branch.name()?.map(String::from) else { continue };
            if ty == BranchType::Remote && name.ends_with("/HEAD") {
                continue;
            }
            let target = branch.get().target();
            let (mut upstream, mut upstream_gone, mut ahead, mut behind) = (None, false, 0, 0);
            if ty == BranchType::Local {
                if let Ok(up) = branch.upstream() {
                    upstream = up.name()?.map(String::from);
                    if let (Some(local), Some(remote)) = (target, up.get().target()) {
                        (ahead, behind) = self.inner.graph_ahead_behind(local, remote)?;
                    }
                } else if let Some(refname) = branch.get().name() {
                    // An upstream is configured but its ref is missing: deleted on the remote.
                    upstream_gone = self.inner.branch_upstream_name(refname).is_ok();
                }
            }
            out.push(BranchInfo {
                name,
                kind: if ty == BranchType::Local { RefKind::Local } else { RefKind::Remote },
                is_head: branch.is_head(),
                target: target.map(|o| o.to_string()),
                upstream,
                upstream_gone,
                ahead,
                behind,
            });
        }
        Ok(out)
    }

    /// History of all local and remote branches (plus HEAD), with graph layout.
    pub fn log(&self, limit: usize) -> Result<Vec<GraphRow>> {
        self.log_graph(limit, false)
    }

    /// Like [`Repo::log`]. With `worktree` set (the working tree has changes) the
    /// first row is a pseudo commit with the id [`WORKTREE_ID`] whose parent is
    /// HEAD, so the graph draws the uncommitted changes on HEAD's lane above it.
    pub fn log_graph(&self, limit: usize, worktree: bool) -> Result<Vec<GraphRow>> {
        let repo = &self.inner;
        let mut walk = repo.revwalk()?;
        walk.set_sorting(Sort::TOPOLOGICAL | Sort::TIME)?;
        let has_head = walk.push_head().is_ok();
        walk.push_glob("refs/heads/*")?;
        walk.push_glob("refs/remotes/*")?;
        if !has_head && repo.branches(None)?.next().is_none() {
            return Ok(vec![]);
        }

        let labels = self.ref_labels()?;
        let unpushed = self.unpushed()?;
        let mut commits = Vec::new();
        if worktree {
            if let Some(head) = repo.head().ok().and_then(|h| h.target()) {
                commits.push(worktree_commit(head.to_string()));
            }
        }
        for oid in walk.take(limit) {
            let commit = repo.find_commit(oid?)?;
            let mut info = self.commit_info(&commit, &labels);
            info.pushed = !unpushed.contains(&commit.id());
            commits.push(info);
        }
        Ok(graph::layout(commits))
    }

    /// Commits on local branches (or HEAD) that no remote-tracking branch has.
    /// Empty when the repository has no remote at all: there is nowhere to push.
    pub(crate) fn unpushed(&self) -> Result<HashSet<Oid>> {
        let repo = &self.inner;
        if repo.remotes()?.is_empty() {
            return Ok(HashSet::new());
        }
        let mut walk = repo.revwalk()?;
        let _ = walk.push_head();
        walk.push_glob("refs/heads/*")?;
        walk.hide_glob("refs/remotes/*")?;
        Ok(walk.filter_map(|o| o.ok()).collect())
    }

    pub(crate) fn ref_labels(&self) -> Result<HashMap<Oid, Vec<RefLabel>>> {
        let mut map: HashMap<Oid, Vec<RefLabel>> = HashMap::new();
        let head = self.inner.head().ok().and_then(|h| h.name().map(String::from));
        for r in self.inner.references()? {
            let r = r?;
            let Some(full) = r.name().map(String::from) else { continue };
            let kind = if r.is_branch() {
                RefKind::Local
            } else if r.is_remote() {
                if full.ends_with("/HEAD") {
                    continue;
                }
                RefKind::Remote
            } else if r.is_tag() {
                RefKind::Tag
            } else {
                continue;
            };
            let Ok(commit) = r.peel_to_commit() else { continue };
            map.entry(commit.id()).or_default().push(RefLabel {
                name: r.shorthand().unwrap_or(&full).to_string(),
                kind,
                is_head: head.as_deref() == Some(full.as_str()),
            });
        }
        Ok(map)
    }

    pub(crate) fn commit_info(&self, commit: &git2::Commit, labels: &HashMap<Oid, Vec<RefLabel>>) -> CommitInfo {
        let sig = |s: git2::Signature| Signature {
            name: s.name().unwrap_or_default().to_string(),
            email: s.email().unwrap_or_default().to_string(),
            time: s.when().seconds(),
        };
        let id = commit.id().to_string();
        CommitInfo {
            short_id: id[..7].to_string(),
            id,
            summary: commit.summary().unwrap_or_default().to_string(),
            message: commit.message().unwrap_or_default().to_string(),
            author: sig(commit.author()),
            committer: sig(commit.committer()),
            parents: commit.parent_ids().map(|p| p.to_string()).collect(),
            refs: labels.get(&commit.id()).cloned().unwrap_or_default(),
            pushed: true,
        }
    }

    fn commit_diff(&self, id: &str, path: Option<&str>) -> Result<git2::Diff<'_>> {
        let commit = self.inner.find_commit(Oid::from_str(id)?)?;
        let tree = commit.tree()?;
        let parent_tree = match commit.parent(0) {
            Ok(p) => Some(p.tree()?),
            Err(_) => None,
        };
        let mut opts = DiffOptions::new();
        if let Some(p) = path {
            opts.pathspec(p).disable_pathspec_match(true);
        }
        let mut diff =
            self.inner.diff_tree_to_tree(parent_tree.as_ref(), Some(&tree), Some(&mut opts))?;
        if path.is_none() {
            diff.find_similar(Some(DiffFindOptions::new().renames(true)))?;
        }
        Ok(diff)
    }

    /// Commit metadata plus the list of files it changed (vs. its first parent).
    pub fn commit_details(&self, id: &str) -> Result<CommitDetails> {
        let commit = self.inner.find_commit(Oid::from_str(id)?)?;
        let labels = self.ref_labels()?;
        let files = diff::changed_files(&self.commit_diff(id, None)?);
        let mut info = self.commit_info(&commit, &labels);
        info.pushed = !self.unpushed()?.contains(&commit.id());
        Ok(CommitDetails { commit: info, files })
    }

    pub fn commit_file_diff(&self, id: &str, path: &str) -> Result<Option<FileDiff>> {
        Ok(diff::file_diffs(&self.commit_diff(id, Some(path))?)?.into_iter().next())
    }

    /// A commit by id or any revision (`HEAD`, a branch name, ...).
    pub(crate) fn resolve_commit(&self, rev: &str) -> Result<git2::Commit<'_>> {
        Ok(self.inner.revparse_single(rev)?.peel_to_commit()?)
    }

    /// Entries of directory `dir` (`""` for the root) in the tree of commit `id`
    /// (a commit id or revision such as `HEAD`):
    /// directories first, then files, each sorted case-insensitively.
    pub fn commit_tree_dir(&self, id: &str, dir: &str) -> Result<Vec<TreeEntry>> {
        let root = self.resolve_commit(id)?.tree()?;
        let dir = dir.trim_matches('/');
        let tree = if dir.is_empty() {
            root
        } else {
            let entry = root.get_path(Path::new(dir))?;
            self.inner.find_tree(entry.id())?
        };
        let odb = self.inner.odb()?;
        let mut out: Vec<TreeEntry> = tree
            .iter()
            .map(|e| {
                let name = e.name().unwrap_or_default().to_string();
                let path = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
                let kind = match (e.kind(), e.filemode()) {
                    (Some(git2::ObjectType::Tree), _) => TreeEntryKind::Dir,
                    (Some(git2::ObjectType::Commit), _) => TreeEntryKind::Submodule,
                    (_, 0o120000) => TreeEntryKind::Symlink,
                    _ => TreeEntryKind::File,
                };
                let size = match kind {
                    TreeEntryKind::File | TreeEntryKind::Symlink => {
                        odb.read_header(e.id()).ok().map(|(len, _)| len as u64)
                    }
                    _ => None,
                };
                TreeEntry { name, path, kind, size }
            })
            .collect();
        out.sort_by(|a, b| {
            (a.kind != TreeEntryKind::Dir)
                .cmp(&(b.kind != TreeEntryKind::Dir))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    }

    /// Contents of `path` as it was in commit `id`. Text beyond 2 MB is cut off.
    pub fn commit_file_content(&self, id: &str, path: &str) -> Result<FileContent> {
        const MAX_BYTES: usize = 2 * 1024 * 1024;
        let entry = self.resolve_commit(id)?.tree()?.get_path(Path::new(path))?;
        let blob = self.inner.find_blob(entry.id())?;
        let data = blob.content();
        let is_binary = blob.is_binary();
        let is_lfs_pointer =
            !is_binary && data.len() < 1024 && data.starts_with(b"version https://git-lfs");
        let truncated = !is_binary && data.len() > MAX_BYTES;
        let text = (!is_binary)
            .then(|| String::from_utf8_lossy(&data[..data.len().min(MAX_BYTES)]).into_owned());
        Ok(FileContent {
            path: path.to_string(),
            size: data.len() as u64,
            is_binary,
            is_lfs_pointer,
            truncated,
            text,
        })
    }

    /// Raw bytes of a file as it was in commit `id`, for previews (images, 3D models).
    /// A Git LFS pointer is resolved to the real object when it is in the local
    /// LFS store; otherwise this fails, since previewing the pointer is useless.
    pub fn commit_file_bytes(&self, id: &str, path: &str) -> Result<Vec<u8>> {
        let entry = self.resolve_commit(id)?.tree()?.get_path(Path::new(path))?;
        let blob = self.inner.find_blob(entry.id())?;
        self.preview_bytes(blob.content())
    }

    /// Raw bytes of a file in the working copy, for previews in the changes view.
    /// `source` picks the version: `"head"` (last commit), `"index"` (staged) or
    /// `"workdir"` (on disk). LFS pointers are resolved like in [`Self::commit_file_bytes`].
    pub fn working_file_bytes(&self, path: &str, source: &str) -> Result<Vec<u8>> {
        let rel = Path::new(path);
        if rel.is_absolute() || rel.components().any(|c| !matches!(c, std::path::Component::Normal(_))) {
            return Err(Error::Other(format!("invalid path: {path}")));
        }
        match source {
            "head" => {
                let tree = self.inner.head()?.peel_to_tree()?;
                let blob = self.inner.find_blob(tree.get_path(rel)?.id())?;
                self.preview_bytes(blob.content())
            }
            "index" => {
                let index = self.inner.index()?;
                let entry = index
                    .get_path(rel, 0)
                    .ok_or_else(|| Error::Other(format!("{path} is not in the index")))?;
                let blob = self.inner.find_blob(entry.id)?;
                self.preview_bytes(blob.content())
            }
            "workdir" => {
                let full = self.workdir.join(rel);
                if std::fs::metadata(&full)?.len() > MAX_PREVIEW_BYTES {
                    return Err(Error::Other("file is too large to preview".into()));
                }
                self.preview_bytes(&std::fs::read(&full)?)
            }
            other => Err(Error::Other(format!("unknown file source: {other}"))),
        }
    }

    /// Turns stored file content into previewable bytes: resolves a Git LFS pointer
    /// to the real object when it is in the local LFS store (otherwise this fails,
    /// since previewing the pointer is useless) and enforces the size limit.
    fn preview_bytes(&self, data: &[u8]) -> Result<Vec<u8>> {
        if data.len() < 1024 && data.starts_with(b"version https://git-lfs") {
            let oid = std::str::from_utf8(data)
                .ok()
                .and_then(|t| t.lines().find_map(|l| l.strip_prefix("oid sha256:")))
                .map(str::trim)
                .filter(|h| h.len() == 64 && h.bytes().all(|b| b.is_ascii_hexdigit()))
                .ok_or_else(|| Error::Other("malformed Git LFS pointer".into()))?;
            let object = self
                .inner
                .commondir()
                .join("lfs")
                .join("objects")
                .join(&oid[0..2])
                .join(&oid[2..4])
                .join(oid);
            let len = std::fs::metadata(&object)
                .map_err(|_| {
                    Error::Other("this file is stored in Git LFS and has not been downloaded".into())
                })?
                .len();
            if len > MAX_PREVIEW_BYTES {
                return Err(Error::Other("file is too large to preview".into()));
            }
            return Ok(std::fs::read(&object)?);
        }
        if data.len() as u64 > MAX_PREVIEW_BYTES {
            return Err(Error::Other("file is too large to preview".into()));
        }
        Ok(data.to_vec())
    }

    // ---- mutations (delegated to the git CLI) -------------------------------

    pub fn stage(&self, paths: &[String]) -> Result<()> {
        self.cli().stage(paths)
    }

    pub fn unstage(&self, paths: &[String]) -> Result<()> {
        self.cli().unstage(paths, self.inner.head().is_err())
    }

    /// Throws away unstaged changes: restores tracked files, deletes untracked ones.
    pub fn discard(&self, paths: &[String]) -> Result<()> {
        let status = self.status()?;
        let (mut tracked, mut untracked) = (Vec::new(), Vec::new());
        for p in paths {
            match status.iter().find(|e| &e.path == p).and_then(|e| e.unstaged) {
                Some(ChangeKind::Untracked) => untracked.push(p.clone()),
                Some(_) => tracked.push(p.clone()),
                None => {}
            }
        }
        self.cli().restore_worktree(&tracked)?;
        self.cli().clean(&untracked)
    }

    pub fn commit(&self, message: &str, amend: bool) -> Result<()> {
        if message.trim().is_empty() {
            return Err(Error::Other("commit message must not be empty".into()));
        }
        self.cli().commit(message, amend).map(drop)
    }

    /// The remote tags are pushed to: `origin`, else the first one.
    pub(crate) fn default_remote(&self) -> Result<String> {
        let remotes = self.inner.remotes()?;
        let names: Vec<&str> = remotes.iter().flatten().collect();
        names
            .iter()
            .find(|r| **r == "origin")
            .or(names.first())
            .map(|r| r.to_string())
            .ok_or_else(|| Error::Other("no remote configured".into()))
    }

    /// Tags commit `target`; with `push`, also publishes the tag to the default remote.
    pub fn create_tag(&self, name: &str, target: &str, message: Option<&str>, push: bool) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            return Err(Error::Other("tag name must not be empty".into()));
        }
        self.cli().create_tag(name, target, message)?;
        if push {
            let remote = self.default_remote()?;
            self.cli().push_tag(&remote, name)?;
        }
        Ok(())
    }

    /// Deletes a local tag; with `remote`, also removes it from the default remote.
    pub fn delete_tag(&self, name: &str, remote: bool) -> Result<()> {
        if remote {
            let r = self.default_remote()?;
            self.cli().delete_remote_tag(&r, name)?;
        }
        self.cli().delete_tag(name)
    }

    /// Pushes HEAD; if the branch has no upstream yet, publishes it to `origin`
    /// (or the first remote) and sets the upstream.
    pub fn push(&self) -> Result<String> {
        if self.head_upstream().is_some() {
            return self.cli().push(None);
        }
        let info = self.info()?;
        let branch = info
            .head_branch
            .ok_or_else(|| Error::Other("cannot push a detached HEAD".into()))?;
        let remote = info
            .remotes
            .iter()
            .find(|r| *r == "origin")
            .or(info.remotes.first())
            .ok_or_else(|| Error::Other("no remote configured".into()))?;
        self.cli().push(Some((remote, &branch)))
    }

    /// Pushes `branch` to `remote_branch` on `remote` (see [`GitCli::push_to`]).
    pub fn push_to(
        &self,
        remote: &str,
        branch: &str,
        remote_branch: &str,
        force: bool,
        set_upstream: bool,
        tags: bool,
    ) -> Result<String> {
        if remote.trim().is_empty() || branch.trim().is_empty() || remote_branch.trim().is_empty() {
            return Err(Error::Other("remote and branch must not be empty".into()));
        }
        self.cli().push_to(remote, branch, remote_branch.trim(), force, set_upstream, tags)
    }

    // ---- stashes ------------------------------------------------------------

    /// The stash list, newest first.
    pub fn stashes(&self) -> Result<Vec<StashInfo>> {
        // %gs: reflog subject, "On main: message" or "WIP on main: abc1234 subject".
        let out = self.cli().run(&["stash", "list", "--format=%H%x1f%ct%x1f%gs"])?;
        Ok(out
            .lines()
            .filter(|l| !l.is_empty())
            .enumerate()
            .filter_map(|(index, line)| {
                let mut parts = line.splitn(3, '\x1f');
                let id = parts.next()?.to_string();
                let time = parts.next()?.parse().unwrap_or(0);
                let subject = parts.next().unwrap_or_default();
                let (branch, message) = parse_stash_subject(subject);
                Some(StashInfo { index, id, message, branch, time })
            })
            .collect())
    }

    /// Stashes the changes to `paths` (everything when empty), untracked files included.
    pub fn stash_push(&self, message: &str, paths: &[String]) -> Result<()> {
        if self.status()?.is_empty() {
            return Err(Error::Other("there are no changes to stash".into()));
        }
        self.cli().stash_push(message.trim(), paths)
    }

    // ---- remotes and tags ---------------------------------------------------

    pub fn remotes_info(&self) -> Result<Vec<RemoteInfo>> {
        let mut out = Vec::new();
        for name in self.inner.remotes()?.iter().flatten() {
            let Ok(r) = self.inner.find_remote(name) else { continue };
            let url = r.url().unwrap_or_default().to_string();
            let push_url = r.pushurl().map(String::from).filter(|p| *p != url);
            out.push(RemoteInfo { name: name.to_string(), url, push_url });
        }
        Ok(out)
    }

    /// All tags, newest first.
    pub fn tags(&self) -> Result<Vec<TagInfo>> {
        let repo = &self.inner;
        let mut out = Vec::new();
        for name in repo.tag_names(None)?.iter().flatten() {
            let Ok(obj) = repo.revparse_single(&format!("refs/tags/{name}")) else { continue };
            let Ok(commit) = obj.peel_to_commit() else { continue };
            let (message, time) = match obj.as_tag() {
                Some(t) => (
                    t.message().map(|m| m.trim().to_string()).filter(|m| !m.is_empty()),
                    t.tagger().map(|s| s.when().seconds()).unwrap_or_else(|| commit.time().seconds()),
                ),
                None => (None, commit.time().seconds()),
            };
            out.push(TagInfo { name: name.to_string(), target: commit.id().to_string(), message, time });
        }
        out.sort_by(|a, b| b.time.cmp(&a.time).then_with(|| a.name.cmp(&b.name)));
        Ok(out)
    }

    // ---- merge, revert, reset, restore --------------------------------------

    /// Merges a branch (local or remote) or commit into the current branch.
    pub fn merge(&self, rev: &str, no_ff: bool) -> Result<String> {
        if self.inner.head_detached().unwrap_or(false) {
            return Err(Error::Other("switch to a branch before merging into it".into()));
        }
        self.cli().merge(rev, no_ff)
    }

    /// Creates a new commit that undoes commit `id`.
    pub fn revert(&self, id: &str) -> Result<String> {
        let commit = self.resolve_commit(id)?;
        self.cli().revert(&commit.id().to_string(), commit.parent_count() > 1)
    }

    /// Moves the current branch to `id` (`mode`: "soft", "mixed" or "hard").
    pub fn reset(&self, id: &str, mode: &str) -> Result<()> {
        let commit = self.resolve_commit(id)?;
        self.cli().reset(&commit.id().to_string(), mode)
    }

    /// Puts `paths` back the way they were in commit `id` (or, with `before`,
    /// in its first parent: the change that commit made is undone). The result
    /// is an ordinary unstaged change.
    pub fn restore_files(&self, id: &str, paths: &[String], before: bool) -> Result<()> {
        let commit = self.resolve_commit(id)?;
        let source = if before {
            match commit.parent_ids().next() {
                Some(p) => p.to_string(),
                // Before the first commit nothing existed: delete the files.
                None => {
                    let existing: Vec<String> =
                        paths.iter().filter(|p| self.workdir.join(p).exists()).cloned().collect();
                    for p in &existing {
                        std::fs::remove_file(self.workdir.join(p))?;
                    }
                    return Ok(());
                }
            }
        } else {
            commit.id().to_string()
        };
        let tree = self.resolve_commit(&source)?.tree()?;
        // Files the source did not have are deleted, like git restore does for tracked ones.
        let (present, missing): (Vec<String>, Vec<String>) =
            paths.iter().cloned().partition(|p| tree.get_path(Path::new(p)).is_ok());
        self.cli().restore_from(&source, &present)?;
        for p in &missing {
            let full = self.workdir.join(p);
            if full.is_file() {
                std::fs::remove_file(full)?;
            }
        }
        Ok(())
    }

    /// Like [`Self::restore_files`] for one file that was called `from` back
    /// then and is called `to` now (renamed since): the old content is written
    /// to the current name.
    pub fn restore_file_as(&self, id: &str, from: &str, to: &str, before: bool) -> Result<()> {
        if from == to {
            return self.restore_files(id, &[to.to_string()], before);
        }
        let old = self.workdir.join(from);
        if old.exists() {
            return Err(Error::Other(format!("\"{from}\" exists again; restore it from the History tab instead")));
        }
        self.restore_files(id, &[from.to_string()], before)?;
        let new = self.workdir.join(to);
        if old.is_file() {
            if let Some(dir) = new.parent() {
                std::fs::create_dir_all(dir)?;
            }
            std::fs::rename(&old, &new)?;
        } else if new.is_file() {
            // The version restored did not have the file.
            std::fs::remove_file(&new)?;
        }
        Ok(())
    }

    // ---- conflicts ----------------------------------------------------------

    /// Resolves conflicts by taking one whole version of each file: `"mine"`
    /// (what you had) or `"theirs"` (what came in). Which git side that is
    /// depends on the operation: in a rebase or when a stash is re-applied,
    /// "yours" is git's `--theirs`. A side without the file resolves by deleting it.
    pub fn resolve_conflicts(&self, paths: &[String], keep: &str) -> Result<()> {
        let mine_is_ours = !matches!(self.info()?.state.as_deref(), Some("rebase") | None);
        let ours = match keep {
            "mine" => mine_is_ours,
            "theirs" => !mine_is_ours,
            other => return Err(Error::Other(format!("unknown side: {other}"))),
        };
        let sides = self.conflict_sides()?;
        let (mut take, mut delete) = (Vec::new(), Vec::new());
        for p in paths {
            let Some(s) = sides.get(p) else { continue };
            if if ours { s.ours } else { s.theirs } {
                take.push(p.clone());
            } else {
                delete.push(p.clone());
            }
        }
        let cli = self.cli();
        cli.checkout_side(if ours { "ours" } else { "theirs" }, &take)?;
        cli.stage(&take)?;
        cli.remove(&delete)
    }

    /// Finishes the merge / rebase / cherry-pick / revert in progress once no
    /// conflicts are left.
    pub fn continue_operation(&self) -> Result<String> {
        let what = match self.info()?.state.as_deref() {
            Some(s @ ("merge" | "rebase" | "cherry-pick" | "revert")) => s.to_string(),
            _ => return Err(Error::Other("no merge or rebase is in progress".into())),
        };
        if !self.conflict_sides()?.is_empty() {
            return Err(Error::Other("resolve all conflicts first".into()));
        }
        self.cli().continue_op(&what)
    }

    // ---- history of one file ------------------------------------------------

    /// Commits that changed `path`, newest first, following renames.
    pub fn file_log(&self, path: &str, limit: usize) -> Result<Vec<FileLogEntry>> {
        if self.inner.head().is_err() {
            return Ok(vec![]);
        }
        let max = format!("--max-count={limit}");
        let out = self.cli().run(&[
            "log",
            "--follow",
            "-M",
            &max,
            "--format=%x1e%H",
            "--name-status",
            "--",
            path,
        ])?;
        let labels = self.ref_labels()?;
        let unpushed = self.unpushed()?;
        let mut entries = Vec::new();
        for record in out.split('\x1e').filter(|r| !r.trim().is_empty()) {
            let mut lines = record.lines().filter(|l| !l.trim().is_empty());
            let Some(id) = lines.next().map(str::trim) else { continue };
            let Ok(oid) = Oid::from_str(id) else { continue };
            let Ok(commit) = self.inner.find_commit(oid) else { continue };
            // "M\tpath", "A\tpath", "R087\told\tnew", ...
            let (kind, file, old) = match lines.next().map(|l| l.split('\t').collect::<Vec<_>>()) {
                Some(f) if f.len() >= 3 && (f[0].starts_with('R') || f[0].starts_with('C')) => {
                    (ChangeKind::Renamed, f[2].to_string(), Some(f[1].to_string()))
                }
                Some(f) if f.len() >= 2 => {
                    let kind = match f[0].chars().next() {
                        Some('A') => ChangeKind::Added,
                        Some('D') => ChangeKind::Deleted,
                        Some('T') => ChangeKind::Typechange,
                        _ => ChangeKind::Modified,
                    };
                    (kind, f[1].to_string(), None)
                }
                _ => (ChangeKind::Modified, path.to_string(), None),
            };
            let mut info = self.commit_info(&commit, &labels);
            info.pushed = !unpushed.contains(&oid);
            entries.push(FileLogEntry { commit: info, path: file, old_path: old, kind });
        }
        Ok(entries)
    }

    /// Diff of a single file in the working copy, either staged (HEAD -> index)
    /// or unstaged (index -> working tree, including untracked files).
    pub fn working_file_diff(&self, path: &str, staged: bool) -> Result<Option<FileDiff>> {
        let repo = &self.inner;
        let mut opts = DiffOptions::new();
        opts.pathspec(path).disable_pathspec_match(true);
        let diff = if staged {
            let head_tree = repo.head().ok().and_then(|h| h.peel_to_tree().ok());
            repo.diff_tree_to_index(head_tree.as_ref(), None, Some(&mut opts))?
        } else {
            opts.include_untracked(true).recurse_untracked_dirs(true).show_untracked_content(true);
            repo.diff_index_to_workdir(None, Some(&mut opts))?
        };
        Ok(diff::file_diffs(&diff)?.into_iter().next())
    }
}

/// Splits a stash reflog subject into branch and message:
/// "On main: msg" -> (main, "msg"); "WIP on main: abc1234 subject" -> (main, "abc1234 subject").
fn parse_stash_subject(subject: &str) -> (Option<String>, String) {
    for prefix in ["WIP on ", "On "] {
        if let Some(rest) = subject.strip_prefix(prefix) {
            if let Some((branch, msg)) = rest.split_once(": ") {
                return (Some(branch.to_string()), msg.to_string());
            }
        }
    }
    (None, subject.to_string())
}

/// The pseudo commit for the uncommitted changes, child of HEAD.
fn worktree_commit(head: String) -> CommitInfo {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or_default();
    let sig = Signature { name: String::new(), email: String::new(), time: now };
    CommitInfo {
        id: WORKTREE_ID.to_string(),
        short_id: String::new(),
        summary: "Uncommitted changes".to_string(),
        message: String::new(),
        author: sig.clone(),
        committer: sig,
        parents: vec![head],
        refs: vec![],
        // Nothing to push yet, and drawn on its own anyway.
        pushed: true,
    }
}

/// When the repository last talked to a remote: fetch and pull write `FETCH_HEAD`,
/// push (and fetch) update the remote-tracking refs.
fn last_synced(git_dir: &std::path::Path, common_dir: &std::path::Path) -> Option<i64> {
    fn newest(path: &std::path::Path, out: &mut Option<std::time::SystemTime>) {
        let Ok(meta) = std::fs::metadata(path) else { return };
        if meta.is_dir() {
            if let Ok(entries) = std::fs::read_dir(path) {
                for e in entries.flatten() {
                    newest(&e.path(), out);
                }
            }
        } else if let Ok(t) = meta.modified() {
            *out = Some(out.map_or(t, |o| o.max(t)));
        }
    }
    let mut t = None;
    newest(&git_dir.join("FETCH_HEAD"), &mut t);
    newest(&common_dir.join("FETCH_HEAD"), &mut t);
    newest(&common_dir.join("refs").join("remotes"), &mut t);
    t.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_secs() as i64)
}
