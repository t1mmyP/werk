use serde::Serialize;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoInfo {
    pub path: String,
    pub name: String,
    /// Short branch name, or `None` when HEAD is detached.
    pub head_branch: Option<String>,
    /// Commit HEAD points at; `None` for a freshly initialised repo.
    pub head_commit: Option<String>,
    pub is_detached: bool,
    pub is_unborn: bool,
    /// e.g. "merge", "rebase", "cherry-pick" when an operation is in progress.
    pub state: Option<String>,
    pub remotes: Vec<String>,
    /// Seconds since the epoch of the last fetch, pull or push, if known.
    pub last_synced: Option<i64>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Typechange,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusEntry {
    pub path: String,
    pub old_path: Option<String>,
    /// Change between HEAD and the index (what would be committed).
    pub staged: Option<ChangeKind>,
    /// Change between the index and the working tree.
    pub unstaged: Option<ChangeKind>,
    /// For conflicted files: which sides still have the file.
    pub conflict: Option<ConflictSides>,
}

/// Which versions of a conflicted file exist (git's index stages 1-3).
#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConflictSides {
    /// The common ancestor had the file.
    pub base: bool,
    /// Stage 2: the current branch (HEAD) side.
    pub ours: bool,
    /// Stage 3: the side being merged in (or the stash / replayed commit).
    pub theirs: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Signature {
    pub name: String,
    pub email: String,
    /// Seconds since the Unix epoch.
    pub time: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitInfo {
    pub id: String,
    pub short_id: String,
    pub summary: String,
    pub message: String,
    pub author: Signature,
    pub committer: Signature,
    pub parents: Vec<String>,
    /// Branch/tag names pointing at this commit.
    pub refs: Vec<RefLabel>,
    /// False for local commits that no remote-tracking branch contains yet.
    pub pushed: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RefLabel {
    pub name: String,
    pub kind: RefKind,
    pub is_head: bool,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum RefKind {
    Local,
    Remote,
    Tag,
}

/// One row of the history view: the commit plus how to draw its graph cell.
/// Id of the pseudo commit that stands for the uncommitted changes in the
/// history graph (see `Repo::log_graph`). Never a valid object id.
pub const WORKTREE_ID: &str = "WORKTREE";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GraphRow {
    pub commit: CommitInfo,
    /// Column of the commit dot.
    pub column: usize,
    pub segments: Vec<Segment>,
    /// Number of columns this row needs (for sizing the graph cell).
    pub width: usize,
}

/// A line inside a graph cell. Rows are split vertically into top -> center -> bottom.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Segment {
    pub from: usize,
    pub to: usize,
    pub kind: SegmentKind,
    /// Lane index used to pick a colour.
    pub color: usize,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum SegmentKind {
    /// top(from) -> bottom(to): a lane passing by this commit.
    Pass,
    /// top(from) -> center(to): a lane ending in this commit.
    In,
    /// center(from) -> bottom(to): an edge from this commit to a parent.
    Out,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BranchInfo {
    /// Short name, e.g. `main` or `origin/main`.
    pub name: String,
    pub kind: RefKind,
    pub is_head: bool,
    pub target: Option<String>,
    pub upstream: Option<String>,
    /// A local branch whose configured upstream no longer exists (deleted on the remote).
    pub upstream_gone: bool,
    pub ahead: usize,
    pub behind: usize,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileDiff {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ChangeKind,
    pub is_binary: bool,
    /// True when the diff was cut off because it is too large.
    pub truncated: bool,
    pub hunks: Vec<Hunk>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Hunk {
    pub header: String,
    pub lines: Vec<DiffLine>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffLine {
    /// ' ' context, '+' added, '-' removed.
    pub origin: char,
    pub old_lineno: Option<u32>,
    pub new_lineno: Option<u32>,
    pub content: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangedFile {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ChangeKind,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CommitDetails {
    pub commit: CommitInfo,
    pub files: Vec<ChangedFile>,
}

#[derive(Debug, Clone, Copy, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum TreeEntryKind {
    Dir,
    File,
    Symlink,
    Submodule,
}

/// One entry of a directory in a commit's tree.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TreeEntry {
    pub name: String,
    /// Full path from the repository root, with `/` separators.
    pub path: String,
    pub kind: TreeEntryKind,
    /// Blob size in bytes (files and symlinks only).
    pub size: Option<u64>,
}

/// Contents of a file as it was in a commit.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContent {
    pub path: String,
    pub size: u64,
    pub is_binary: bool,
    /// The blob is a Git LFS pointer; `text` holds the pointer itself.
    pub is_lfs_pointer: bool,
    /// True when `text` was cut off because the file is too large.
    pub truncated: bool,
    /// UTF-8 (lossy) text, `None` for binary files.
    pub text: Option<String>,
}

/// One entry of `git stash list`.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StashInfo {
    /// Position in the stash list (`stash@{index}`), newest first.
    pub index: usize,
    /// Commit id of the stash.
    pub id: String,
    /// The message, without git's "On <branch>: " prefix.
    pub message: String,
    /// Branch the stash was made on, if git recorded it.
    pub branch: Option<String>,
    /// Seconds since the epoch.
    pub time: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteInfo {
    pub name: String,
    pub url: String,
    /// Only set when it differs from `url`.
    pub push_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TagInfo {
    pub name: String,
    /// The commit the tag points at.
    pub target: String,
    /// Annotation of an annotated tag.
    pub message: Option<String>,
    /// Commit (or tag) time, seconds since the epoch.
    pub time: i64,
}

/// One commit in the history of a single file.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileLogEntry {
    pub commit: CommitInfo,
    /// The file's path in this commit (it may have been renamed since).
    pub path: String,
    /// Its path before this commit, when the commit renamed it.
    pub old_path: Option<String>,
    pub kind: ChangeKind,
}
