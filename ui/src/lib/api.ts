// Typed wrappers around the Tauri commands defined in app/src/lib.rs.
// Types mirror crates/werk-git/src/types.rs (camelCase via serde).
import { invoke } from "@tauri-apps/api/core";
import type { TerminalOption } from "./settingsApi";

export type ChangeKind =
  | "added"
  | "modified"
  | "deleted"
  | "renamed"
  | "typechange"
  | "untracked"
  | "conflicted";
export type RefKind = "local" | "remote" | "tag";

export interface RepoInfo {
  path: string;
  name: string;
  headBranch: string | null;
  headCommit: string | null;
  isDetached: boolean;
  isUnborn: boolean;
  state: string | null;
  remotes: string[];
  /** Seconds since the epoch of the last fetch, pull or push, if known. */
  lastSynced: number | null;
}

export interface StatusEntry {
  path: string;
  oldPath: string | null;
  staged: ChangeKind | null;
  unstaged: ChangeKind | null;
  /** For conflicted files: which versions exist (base / yours-or-current / incoming). */
  conflict: ConflictSides | null;
}

/** git's index stages of a conflicted file: base (1), ours = HEAD (2), theirs (3). */
export interface ConflictSides {
  base: boolean;
  ours: boolean;
  theirs: boolean;
}

export interface StashInfo {
  /** Position in the stash list (stash@{index}), newest first. */
  index: number;
  id: string;
  message: string;
  branch: string | null;
  time: number;
}

export interface RemoteInfo {
  name: string;
  url: string;
  pushUrl: string | null;
}

export interface TagInfo {
  name: string;
  /** Commit the tag points at. */
  target: string;
  message: string | null;
  time: number;
}

export interface FileLogEntry {
  commit: CommitInfo;
  /** The file's path in this commit. */
  path: string;
  /** Its path before, when this commit renamed it. */
  oldPath: string | null;
  kind: ChangeKind;
}

export type ResetMode = "soft" | "mixed" | "hard";

export interface Signature {
  name: string;
  email: string;
  time: number;
}

export interface RefLabel {
  name: string;
  kind: RefKind;
  isHead: boolean;
}

export interface CommitInfo {
  id: string;
  shortId: string;
  summary: string;
  message: string;
  author: Signature;
  committer: Signature;
  parents: string[];
  refs: RefLabel[];
  /** False for local commits no remote-tracking branch contains yet. */
  pushed: boolean;
}

export type SegmentKind = "pass" | "in" | "out";
export interface Segment {
  from: number;
  to: number;
  kind: SegmentKind;
  color: number;
}

/** Commit id of the pseudo row for the uncommitted changes (`api.log(_, true)`). */
export const WORKTREE_ID = "WORKTREE";

export interface GraphRow {
  commit: CommitInfo;
  column: number;
  segments: Segment[];
  width: number;
}

export interface BranchInfo {
  name: string;
  kind: RefKind;
  isHead: boolean;
  target: string | null;
  upstream: string | null;
  /** The configured upstream was deleted on the remote. */
  upstreamGone: boolean;
  ahead: number;
  behind: number;
}

export interface DiffLine {
  origin: " " | "+" | "-";
  oldLineno: number | null;
  newLineno: number | null;
  content: string;
}

export interface Hunk {
  header: string;
  lines: DiffLine[];
}

export interface FileDiff {
  path: string;
  oldPath: string | null;
  kind: ChangeKind;
  isBinary: boolean;
  truncated: boolean;
  hunks: Hunk[];
}

export interface ChangedFile {
  path: string;
  oldPath: string | null;
  kind: ChangeKind;
}

export interface TreeEntry {
  name: string;
  path: string;
  kind: "dir" | "file" | "symlink" | "submodule";
  size: number | null;
}

export interface FileContent {
  path: string;
  size: number;
  isBinary: boolean;
  isLfsPointer: boolean;
  truncated: boolean;
  text: string | null;
}

/** Where one version of an Unreal asset is read from. */
export type AssetSource =
  | { kind: "working"; path: string; source: "head" | "index" | "workdir" }
  | { kind: "commit"; id: string; path: string };

// ---- Unreal levels (.umap), read by werk-uasset; Unity scenes and prefabs
// (.unity, .prefab), read by werk-unity, come in the same shape (Unreal axes
// and centimetres) with a few extras.

export type SceneCategory =
  | "geometry"
  | "character"
  | "light"
  | "camera"
  | "effect"
  | "audio"
  | "volume"
  | "gameplay"
  | "environment"
  | "brush"
  | "group"
  | "other"
  | "internal";

export type SceneShape =
  | { kind: "box"; extent: Vec3 }
  | { kind: "sphere"; radius: number }
  | { kind: "capsule"; radius: number; halfHeight: number };

/** Unreal units: centimetres, X forward, Y right, Z up. */
export type Vec3 = [number, number, number];

export interface SceneComponent {
  id: string;
  name: string;
  class: string;
  /** Component this one is attached to; null for the root. */
  parent: string | null;
  location: Vec3;
  /** Pitch, yaw, roll in degrees. */
  rotation: Vec3;
  scale: Vec3;
  /** Mesh object path, e.g. `/Game/Props/SM_Chair.SM_Chair`. */
  mesh: string | null;
  /** Override materials by slot; null keeps the mesh's own. */
  materials: (string | null)[];
  shape: SceneShape | null;
  visible: boolean;
}

export interface SceneActor {
  id: string;
  /** Name as the outliner shows it. */
  name: string;
  class: string;
  /** Package of the Blueprint this actor is an instance of. */
  blueprint: string | null;
  category: SceneCategory;
  folder: string | null;
  hidden: boolean;
  /** False for sky spheres and the like, which should not decide the view. */
  inBounds: boolean;
  root: string | null;
  components: SceneComponent[];
}

export interface SceneData {
  scene: { actors: SceneActor[]; blueprints: string[] } | null;
  /** Mesh bounds by mesh object path, in the mesh's own space. */
  bounds: Record<string, { origin: Vec3; extent: Vec3 }>;
  /** Editor thumbnails (data URLs): meshes and materials by object path, Blueprints by package. */
  thumbnails: Record<string, string>;
  /** Packages that could not be read, with the reason. */
  missing: Record<string, string>;
  error: string | null;
  /** Unity scenes say so; Unreal levels leave it out. */
  engine?: "unity";
  /** Unity: model files used as meshes, with their import scale; their bounds are measured here. */
  models?: Record<string, { globalScale: number; useFileScale: boolean }>;
  /** Unity: the transforms as Unity shows them (metres, Euler degrees), by component id. */
  local?: Record<string, { position: Vec3; rotation: Vec3; scale: Vec3 }>;
}

// ---- TouchDesigner (.toe / .tox), read by werk-toe

export type ToeStatus = "added" | "removed" | "changed";

/** Tile in network units; y points up and (x, y) is the lower left corner. */
export interface ToeRect {
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ToeParam {
  name: string;
  value: string;
  expr: string | null;
  /** Evaluates the expression rather than the constant. */
  expressionMode: boolean;
}

export interface ToeParamChange {
  name: string;
  before: ToeParam | null;
  after: ToeParam | null;
  changed: boolean;
}

export interface ToeDiffLine {
  /** " ", "+", "-", or "…" for skipped unchanged lines. */
  origin: string;
  text: string;
  oldNo: number | null;
  newNo: number | null;
}

export interface ToeDataChange {
  /** File kind: "text", "table", "cparm", "panel", "chop", … */
  kind: string;
  /** Written by the user (DAT contents, custom parameters) rather than runtime state. */
  content: boolean;
  status: ToeStatus | null;
  text: string | null;
  truncated: boolean;
  lines: ToeDiffLine[];
}

export interface ToeNode {
  name: string;
  path: string;
  /** TOP, CHOP, SOP, DAT, MAT, COMP, POP */
  family: string;
  opType: string;
  tile: ToeRect;
  oldTile: ToeRect | null;
  color: [number, number, number] | null;
  flags: string[];
  viewer: boolean;
  /** Operator this one is docked to. */
  dock: string | null;
  status: ToeStatus | null;
  moved: boolean;
  props: { name: string; before: string | null; after: string | null }[];
  params: ToeParamChange[];
  data: ToeDataChange[];
  innerChanges: number;
}

export interface ToeLink {
  from: string;
  /** `out1` when the wire leaves a COMP through one of its out operators. */
  fromOutput: string | null;
  to: string;
  index: number;
  comp: boolean;
  external: boolean;
  status: ToeStatus | null;
}

export interface ToeNetwork {
  /** COMP path; "" is the root. */
  path: string;
  status: ToeStatus | null;
  nodes: ToeNode[];
  links: ToeLink[];
  changes: number;
  totalChanges: number;
}

export interface ToeSide {
  build: string | null;
  operators: number;
  error: string | null;
}

export interface ToeCompare {
  before: ToeSide | null;
  after: ToeSide | null;
  diff: { networks: ToeNetwork[]; settings: ToeDataChange[] } | null;
}

export interface AssetObject {
  /** Path below the package, e.g. `BP_Door:EventGraph.K2Node_CallFunction_3`. */
  path: string;
  class: string;
}

export interface AssetInfo {
  assetClass: string | null;
  assetName: string | null;
  savedBy: string | null;
  fileVersionUe4: number;
  fileVersionUe5: number;
  objects: AssetObject[];
  references: string[];
  /** Material instances: parent and overridden parameters. */
  materialParameters: MaterialParameter[] | null;
  warnings: string[];
}

export type ParameterKind =
  | "parent"
  | "scalar"
  | "vector"
  | "doubleVector"
  | "texture"
  | "textureCollection"
  | "runtimeVirtualTexture"
  | "sparseVolumeTexture"
  | "font"
  | "staticSwitch"
  | "componentMask";

export interface MaterialParameter {
  kind: ParameterKind;
  name: string;
  value: string;
}

/** A material-instance parameter in both versions; null = not overridden (parent value). */
export interface ParameterChange {
  kind: ParameterKind;
  name: string;
  before: string | null;
  after: string | null;
  /** null: unchanged. */
  status: "added" | "removed" | "changed" | null;
}

export interface AssetSide {
  info: AssetInfo | null;
  /** Editor thumbnail as a data URL. */
  thumbnail: string | null;
  error: string | null;
}

export interface AssetChange {
  path: string;
  status: "added" | "removed" | "changed";
  class: string | null;
  oldClass: string | null;
}

export interface PropertyChange {
  /** Flattened path, e.g. `ScalarParameterValues[0].ParameterValue`. */
  name: string;
  /** null: not saved in that version (default value, or the object did not exist). */
  before: string | null;
  after: string | null;
}

export interface ObjectPropertyChanges {
  path: string;
  class: string;
  /** null when the object exists in both versions. */
  status: "added" | "removed" | "changed" | null;
  changes: PropertyChange[];
}

export interface GraphPin {
  /** Unique among the node's inputs (or outputs); links refer to it. */
  id: string;
  /** Label; empty for unlabeled pins (exec, single outputs). */
  name: string;
  /** Default/constant shown when nothing is connected. */
  value: string | null;
  /** Pin type for coloring: `exec`, `bool`, `real`, `struct:Vector`, … */
  kind: string | null;
}

export interface GraphNode {
  /** Stable across versions (expression GUID, else object path). */
  id: string;
  path: string;
  class: string;
  kind: "expression" | "result" | "comment";
  title: string;
  subtitle: string | null;
  /** Drawn without a header: the operator symbol (`+`, `<`, `AND`), empty for conversions. */
  compact: string | null;
  x: number;
  y: number;
  width: number | null;
  height: number | null;
  color: string | null;
  inputs: GraphPin[];
  outputs: GraphPin[];
  /** Blueprint comment bubble. */
  comment: string | null;
  /** null: unchanged (or a single version without comparison). */
  status: "added" | "removed" | "changed" | null;
  moved: boolean;
  changes: PropertyChange[];
}

export interface GraphLink {
  from: string;
  fromPin: string;
  to: string;
  toPin: string;
  status: "added" | "removed" | "changed" | null;
}

export interface GraphDiff {
  /** `Material Graph`, `EventGraph`, a function name, … */
  name: string;
  /** The whole graph was added or removed. */
  status: "added" | "removed" | "changed" | null;
  nodes: GraphNode[];
  links: GraphLink[];
}

export interface AssetCompare {
  before: AssetSide | null;
  after: AssetSide | null;
  diff: {
    objects: AssetChange[];
    references: AssetChange[];
    properties: ObjectPropertyChanges[];
    parameters: ParameterChange[];
    graphs: GraphDiff[];
  } | null;
}

export interface CommitDetails {
  commit: CommitInfo;
  files: ChangedFile[];
}

export type BuildChannel = "stable" | "nightly" | "dev";

export interface Environment {
  gitVersion: string | null;
  lfsVersion: string | null;
  /** werk.'s own version. */
  appVersion: string;
  channel: BuildChannel;
}

export type Provider = "github" | "gitlab" | "gitea" | "bitbucket" | "generic";

export interface Account {
  id: string;
  label: string;
  provider: Provider;
  host: string;
  username: string;
  authorName: string;
  authorEmail: string;
  sshKeyPath: string | null;
  hasToken: boolean;
}

export interface VerifiedIdentity {
  username: string;
  name: string | null;
  email: string | null;
}

export interface ProjectSettings {
  accountId: string | null;
  authorName: string | null;
  authorEmail: string | null;
  displayName: string | null;
  /** Editor id for "Open in text editor"; null = the default from Settings > General. */
  editor?: string | null;
  /** System git defaults were chosen on purpose (derived from accountId on save). */
  systemDefaults?: boolean;
}

/** A code / text editor installed on this machine. */
export interface EditorInfo {
  id: string;
  name: string;
  path: string;
  /** The program's own icon as a data URL; missing when it could not be read. */
  icon?: string;
}

let editorIconsPromise: Promise<Record<string, string>> | null = null;
/** Icons of the installed editors, read once per window; never rejects. */
export function editorIcons(): Promise<Record<string, string>> {
  editorIconsPromise ??= api.editorIcons().catch(() => {
    editorIconsPromise = null;
    return {};
  });
  return editorIconsPromise;
}

export interface ProjectSettingsView {
  settings: ProjectSettings;
  remotes: { name: string; url: string; host: string | null }[];
  suggestedAccountIds: string[];
  effectiveName: string | null;
  effectiveEmail: string | null;
}

export interface AppSettings {
  githubClientId: string | null;
}

export interface AppSettingsView {
  settings: AppSettings;
  githubLoginAvailable: boolean;
}

export interface DeviceCode {
  deviceCode: string;
  userCode: string;
  verificationUri: string;
  interval: number;
  expiresIn: number;
}

export const PROVIDERS: { id: Provider; label: string; host: string }[] = [
  { id: "github", label: "GitHub", host: "github.com" },
  { id: "gitlab", label: "GitLab", host: "gitlab.com" },
  { id: "gitea", label: "Gitea / Forgejo", host: "" },
  { id: "bitbucket", label: "Bitbucket", host: "bitbucket.org" },
  { id: "generic", label: "Other git server", host: "" },
];

/**
 * Entries offered in "Add account". Several entries can map to one backend
 * provider (GitHub Enterprise is a GitHub account on a custom host).
 */
export type EntryId = "github" | "github-enterprise" | "gitlab" | "gitea" | "bitbucket" | "generic";

export interface ProviderEntry {
  id: EntryId;
  provider: Provider;
  label: string;
  desc: string;
  icons: ("github" | "gitlab" | "gitea" | "forgejo" | "bitbucket" | "git")[];
  /** Fixed host; `null` means the user must enter the server. */
  host: string | null;
  tokenName: string;
}

export const ENTRIES: ProviderEntry[] = [
  { id: "github", provider: "github", label: "GitHub", desc: "github.com", icons: ["github"], host: "github.com", tokenName: "Personal access token" },
  { id: "github-enterprise", provider: "github", label: "GitHub Enterprise", desc: "Your company's GitHub Enterprise Server", icons: ["github"], host: null, tokenName: "Personal access token" },
  { id: "gitlab", provider: "gitlab", label: "GitLab", desc: "gitlab.com or self-hosted GitLab", icons: ["gitlab"], host: "gitlab.com", tokenName: "Personal access token" },
  { id: "gitea", provider: "gitea", label: "Gitea / Forgejo", desc: "Self-hosted Gitea, Forgejo or Codeberg", icons: ["gitea", "forgejo"], host: null, tokenName: "Access token" },
  { id: "bitbucket", provider: "bitbucket", label: "Bitbucket", desc: "bitbucket.org", icons: ["bitbucket"], host: "bitbucket.org", tokenName: "App password" },
  { id: "generic", provider: "generic", label: "Other git server", desc: "Any server via HTTPS or SSH", icons: ["git"], host: null, tokenName: "Password or token" },
];

/** The entry an existing account belongs to (GitHub on a custom host = Enterprise). */
export function entryOf(a: Pick<Account, "provider" | "host">): ProviderEntry {
  if (a.provider === "github" && a.host && a.host !== "github.com") return ENTRIES[1];
  if (a.provider === "gitea" && a.host === "codeberg.org") return { ...ENTRIES[3], icons: ["forgejo"] };
  return ENTRIES.find((e) => e.provider === a.provider) ?? ENTRIES[ENTRIES.length - 1];
}

export type HostIcon = ProviderEntry["icons"][number];

/**
 * Icon for a remote's host: from the host name for the well-known services,
 * else from an account on that host (self-hosted GitLab, GitHub Enterprise ...).
 */
export function hostIcon(host: string | null, accounts: Pick<Account, "provider" | "host">[] = []): HostIcon {
  const h = (host ?? "").toLowerCase();
  if (!h) return "git";
  if (h === "codeberg.org" || h.includes("forgejo")) return "forgejo";
  for (const name of ["github", "gitlab", "bitbucket", "gitea"] as const) if (h.includes(name)) return name;
  const a = accounts.find((a) => a.host.toLowerCase() === h);
  return a ? entryOf(a).icons[0] : "git";
}

/** A remote as shown in the history: name, address, host and host icon. */
export interface RemoteHost {
  name: string;
  url: string;
  host: string | null;
  icon: HostIcon;
}

/** Short web-style address of a remote, e.g. "github.com/owner/repo" (the raw URL if the host is unknown). */
export function remoteAddress(r: Pick<RemoteHost, "url" | "host">): string {
  const path = r.url
    .replace(/^[a-z+]+:\/\/(?:[^@/]*@)?[^/:]+(?::\d+)?\//i, "")
    .replace(/^[^@]+@[^:]+:/, "")
    .replace(/\.git$/, "")
    .replace(/\/$/, "");
  return r.host ? `${r.host}/${path}` : r.url;
}

/** Page where the user can create a suitable access token, if known. */
export function tokenUrl(provider: Provider, host: string): string | null {
  const h = host.trim() || PROVIDERS.find((p) => p.id === provider)?.host;
  if (!h) return null;
  switch (provider) {
    case "github":
      return h === "github.com"
        ? "https://github.com/settings/tokens/new?description=werk.&scopes=repo,read:user,user:email"
        : `https://${h}/settings/tokens/new?description=werk.&scopes=repo,read:user,user:email`;
    case "gitlab":
      return `https://${h}/-/user_settings/personal_access_tokens?name=werk.&scopes=read_api,read_user,read_repository,write_repository`;
    case "gitea":
      return `https://${h}/user/settings/applications`;
    case "bitbucket":
      return "https://bitbucket.org/account/settings/app-passwords/new";
    default:
      return null;
  }
}

/**
 * Windows bound to one project (file history) send its path with the commands
 * that support it, so they keep working when the main window switches projects.
 */
let boundRepo: string | null = null;
export function bindRepo(path: string | null) {
  boundRepo = path;
}

export const api = {
  environment: () => invoke<Environment>("environment"),
  openRepo: (path: string) => invoke<RepoInfo>("open_repo", { path }),
  initRepo: (path: string) => invoke<RepoInfo>("init_repo", { path }),
  repoInfo: () => invoke<RepoInfo>("repo_info"),
  showProjectFolder: () => invoke<void>("show_project_folder"),
  showProjectTerminal: () => invoke<void>("show_project_terminal"),
  showProjectEditor: () => invoke<void>("show_project_editor"),
  /** Editor "Open in text editor" uses for the open project (null = none installed). */
  projectEditor: () => invoke<EditorInfo | null>("project_editor"),
  listEditors: () => invoke<EditorInfo[]>("list_editors"),
  /** Installed terminals for the Settings > General picker (macOS: Ghostty, kitty, …). */
  listTerminalOptions: () => invoke<TerminalOption[]>("list_terminal_options"),
  /** Editor id → icon data URL; cached per window (see `editorIcons`). */
  editorIcons: () => invoke<Record<string, string>>("editor_icons"),
  status: () => invoke<StatusEntry[]>("status"),
  branches: () => invoke<BranchInfo[]>("branches"),
  /** worktree: the working tree has changes; adds a WORKTREE_ID row on top of HEAD. */
  log: (limit?: number, worktree = false) => invoke<GraphRow[]>("log", { limit, worktree }),
  commitDetails: (id: string) => invoke<CommitDetails>("commit_details", { id }),
  commitFileDiff: (id: string, path: string) =>
    invoke<FileDiff | null>("commit_file_diff", { id, path, repo: boundRepo }),
  commitTreeDir: (id: string, dir: string) => invoke<TreeEntry[]>("commit_tree_dir", { id, dir }),
  commitFileContent: (id: string, path: string) =>
    invoke<FileContent>("commit_file_content", { id, path, repo: boundRepo }),
  /** Raw bytes of a file in a commit (LFS objects resolved locally), for previews. */
  commitFileBytes: (id: string, path: string) =>
    invoke<ArrayBuffer>("commit_file_bytes", { id, path, repo: boundRepo }),
  /** A working-copy file as of the last commit, the index (staged) or on disk. */
  workingFileBytes: (path: string, source: "head" | "index" | "workdir") =>
    invoke<ArrayBuffer>("working_file_bytes", { path, source, repo: boundRepo }),
  /** Reads up to two versions of an Unreal asset; a null side did not exist. */
  unrealAsset: (before: AssetSource | null, after: AssetSource | null) =>
    invoke<AssetCompare>("unreal_asset", { before, after, repo: boundRepo }),
  /** Actors of an Unreal level with the bounds of the meshes they use. */
  unrealScene: (source: AssetSource) => invoke<SceneData>("unreal_scene", { source, repo: boundRepo }),
  /** Objects of a Unity scene or prefab, in the same shape as an Unreal level. */
  unityScene: (source: AssetSource) => invoke<SceneData>("unity_scene", { source, repo: boundRepo }),
  /** Reads up to two versions of a TouchDesigner .toe/.tox; a null side did not exist. */
  touchdesignerFile: (before: AssetSource | null, after: AssetSource | null) =>
    invoke<ToeCompare>("touchdesigner_file", { before, after, repo: boundRepo }),
  workingFileDiff: (path: string, staged: boolean) =>
    invoke<FileDiff | null>("working_file_diff", { path, staged }),
  stage: (paths: string[]) => invoke<void>("stage", { paths }),
  unstage: (paths: string[]) => invoke<void>("unstage", { paths }),
  discard: (paths: string[]) => invoke<void>("discard", { paths }),
  /** Stashes the changes to `paths` (every file when empty), untracked files included. */
  stashPush: (paths: string[], message: string) => invoke<void>("stash_push", { paths, message }),
  stashPop: () => invoke<string>("stash_pop"),
  stashList: () => invoke<StashInfo[]>("stash_list"),
  /** Re-applies stash@{index}; drop: remove it afterwards (pop). */
  stashApply: (index: number, drop: boolean) => invoke<string>("stash_apply", { index, drop }),
  stashDrop: (index: number) => invoke<void>("stash_drop", { index }),
  /** Takes one whole version of each conflicted file. */
  resolveConflicts: (paths: string[], keep: "mine" | "theirs") => invoke<void>("resolve_conflicts", { paths, keep }),
  /** Finishes the merge / rebase / cherry-pick / revert once no conflicts are left. */
  continueOperation: () => invoke<string>("continue_operation"),
  /** Merges a branch, remote branch or commit into the current branch. */
  merge: (rev: string, noFf = false) => invoke<string>("merge", { rev, noFf }),
  /** Creates a commit that undoes `id`. */
  revert: (id: string) => invoke<string>("revert", { id }),
  reset: (id: string, mode: ResetMode) => invoke<void>("reset", { id, mode }),
  /** Puts files back as they were in commit `id` (before: as they were before it). */
  restoreFiles: (id: string, paths: string[], before: boolean) =>
    invoke<void>("restore_files", { id, paths, before, repo: boundRepo }),
  /** Restores a file that was called `from` in that commit under its current name `to`. */
  restoreFileAs: (id: string, from: string, to: string, before: boolean) =>
    invoke<void>("restore_file_as", { id, from, to, before, repo: boundRepo }),
  fileLog: (path: string) => invoke<FileLogEntry[]>("file_log", { path, repo: boundRepo }),
  openFileHistory: (path: string) => invoke<void>("open_file_history", { path }),
  listTags: () => invoke<TagInfo[]>("list_tags"),
  pushTag: (remote: string, name: string) => invoke<string>("push_tag", { remote, name }),
  listRemotes: () => invoke<RemoteInfo[]>("list_remotes"),
  remoteAdd: (name: string, url: string) => invoke<void>("remote_add", { name, url }),
  remoteRemove: (name: string) => invoke<void>("remote_remove", { name }),
  remoteRename: (name: string, newName: string) => invoke<void>("remote_rename", { name, newName }),
  remoteSetUrl: (name: string, url: string) => invoke<void>("remote_set_url", { name, url }),
  fetchRemote: (name: string) => invoke<string>("fetch_remote", { name }),
  deleteRemoteBranch: (remote: string, branch: string) =>
    invoke<string>("delete_remote_branch", { remote, branch }),
  /** force uses --force-with-lease. */
  pushTo: (o: { remote: string; branch: string; remoteBranch: string; force: boolean; setUpstream: boolean; tags: boolean }) =>
    invoke<string>("push_to", o),
  /** Aborts the merge / rebase / cherry-pick / revert in progress. */
  abortOperation: () => invoke<void>("abort_operation"),
  commit: (message: string, amend: boolean) => invoke<void>("commit", { message, amend }),
  checkout: (branch: string, remote: boolean) => invoke<void>("checkout", { branch, remote }),
  createBranch: (name: string, start: string | null, checkout: boolean) =>
    invoke<void>("create_branch", { name, start, checkout }),
  deleteBranch: (name: string, force: boolean) =>
    invoke<void>("delete_branch", { name, force }),
  /** message: null = lightweight tag, otherwise annotated. push: also publish to the remote. */
  createTag: (name: string, target: string, message: string | null, push: boolean) =>
    invoke<void>("create_tag", { name, target, message, push }),
  deleteTag: (name: string, remote: boolean) => invoke<void>("delete_tag", { name, remote }),
  fetch: () => invoke<string>("fetch"),
  /** rebase: undefined follows git config, false merges, true rebases. */
  pull: (rebase?: boolean) => invoke<string>("pull", { rebase: rebase ?? null }),
  push: () => invoke<string>("push"),

  listAccounts: () => invoke<Account[]>("list_accounts"),
  /** token: undefined = keep stored token, "" = remove, otherwise replace. */
  saveAccount: (account: Account, token?: string) =>
    invoke<Account>("save_account", { account, token }),
  deleteAccount: (id: string) => invoke<void>("delete_account", { id }),
  verifyAccount: (a: { provider: Provider; host: string; username: string; token?: string; accountId?: string }) =>
    invoke<VerifiedIdentity>("verify_account", a),
  /** Verifies the token, then creates/updates the account (identity filled in automatically). */
  connectWithToken: (a: { provider: Provider; host: string; username: string; token: string; accountId?: string }) =>
    invoke<Account>("connect_with_token", a),
  appSettings: () => invoke<AppSettingsView>("app_settings"),
  saveAppSettings: (settings: AppSettings) => invoke<void>("save_app_settings", { settings }),
  githubLoginStart: (host: string) => invoke<DeviceCode>("github_login_start", { host }),
  githubLoginPoll: (host: string, deviceCode: string, accountId?: string) =>
    invoke<{ status: "pending" | "slow_down" | "done"; account: Account | null }>("github_login_poll", {
      host,
      deviceCode,
      accountId,
    }),
  projectSettings: () => invoke<ProjectSettingsView>("project_settings"),
  saveProjectSettings: (settings: ProjectSettings) =>
    invoke<void>("save_project_settings", { settings }),
  projectReadme: () => invoke<Readme | null>("project_readme"),
  readmeImage: (path: string) => invoke<string | null>("readme_image", { path }),
  repoStats: () => invoke<RepoStats>("repo_stats"),
  repoAccess: () => invoke<AccessView>("repo_access"),
  /** Invites people to the open project's hosted repository, each with their own role. */
  /** Takes away someone's access to the open project's repository, or withdraws their invitation. */
  removePerson: (p: { login: string; pending: boolean; id: string | null }) =>
    invoke<void>("remove_person", { login: p.login, pending: p.pending, id: p.id }),
  invitePeople: (invites: { who: string; role: Role }[]) => invoke<InviteResult[]>("invite_people", { invites }),
  trackerContext: () => invoke<TrackerContext>("tracker_context"),
  trackerList: (kind: TrackerKind, filter: StateFilter, search?: string) =>
    invoke<TrackerItem[]>("tracker_list", { kind, filter, search: search || null }),
  trackerDetail: (kind: TrackerKind, number: number) => invoke<TrackerDetail>("tracker_detail", { kind, number }),
  trackerComment: (kind: TrackerKind, number: number, body: string) =>
    invoke<TrackerComment>("tracker_comment", { kind, number, body }),
  trackerUpdate: (kind: TrackerKind, number: number, patch: TrackerPatch) =>
    invoke<TrackerItem>("tracker_update", { kind, number, patch }),
  trackerCreate: (kind: TrackerKind, item: NewTrackerItem) => invoke<TrackerItem>("tracker_create", { kind, item }),
  trackerMerge: (number: number, method: MergeMethod, deleteBranch: boolean) =>
    invoke<void>("tracker_merge", { number, method, deleteBranch }),
  trackerLabels: () => invoke<TrackerLabel[]>("tracker_labels"),
  trackerSetLabels: (kind: TrackerKind, number: number, labels: string[]) =>
    invoke<void>("tracker_set_labels", { kind, number, labels }),
  trackerCheckout: (branch: string) => invoke<void>("tracker_checkout", { branch }),
  releaseList: () => invoke<Release[]>("release_list"),
  releaseCreate: (release: ReleaseInput) => invoke<Release>("release_create", { release }),
  releaseUpdate: (id: string, release: ReleaseInput) => invoke<Release>("release_update", { id, release }),
  releaseDelete: (id: string) => invoke<void>("release_delete", { id }),
  releaseGenerateNotes: (tag: string, target: string | null, previous: string | null) =>
    invoke<{ name: string; body: string }>("release_generate_notes", { tag, target, previous }),
  localTags: () => invoke<string[]>("local_tags"),
  projectOverview: (path: string) => invoke<ProjectOverview>("project_overview", { path }),
  setupProject: (path: string) => invoke<ProjectOverview>("setup_project", { path }),
  /** Omitted flags stay as they are. */
  setProjectFlags: (path: string, flags: { favorite?: boolean; archived?: boolean }) =>
    invoke<void>("set_project_flags", { path, favorite: flags.favorite ?? null, archived: flags.archived ?? null }),
  /** Puts a project into one of the user's own start-screen groups; null takes it out. */
  setProjectGroup: (path: string, group: string | null) => invoke<void>("set_project_group", { path, group }),
  /** Renames a group in every project; `to` null dissolves it. */
  renameProjectGroup: (from: string, to: string | null) => invoke<void>("rename_project_group", { from, to }),
  projectMeta: () => invoke<ProjectMetaView>("project_meta"),
  saveProjectMeta: (meta: ProjectMeta) => invoke<void>("save_project_meta", { meta }),
  projectEngineStatus: () => invoke<EngineStatus>("project_engine_status"),
  launchProject: (installationId: string | null) => invoke<void>("launch_project", { installationId }),
  lfsStatus: () => invoke<LfsStatus>("lfs_status"),
  setLfsEnabled: (enabled: boolean) => invoke<LfsStatus>("set_lfs_enabled", { enabled }),
};

/** Git LFS in the open repository. */
export interface LfsStatus {
  /** `git lfs version`, null when Git LFS is not installed. */
  version: string | null;
  enabled: boolean;
  /** Patterns `.gitattributes` stores with LFS. */
  patterns: string[];
  /** Defaults added on enable when nothing is tracked yet. */
  suggested: string[];
  /** After enabling: `git lfs pull` downloaded the files. */
  pulled: boolean;
  /** After enabling: why `git lfs pull` failed (LFS itself is set up). */
  pullError: string | null;
}

// ---- project home ----

export interface Readme {
  name: string;
  content: string;
  markdown: boolean;
  truncated: boolean;
}

export interface RepoStats {
  commits: number;
  contributors: number;
  topContributors: { name: string; email: string; commits: number }[];
  firstCommit: number | null;
  lastCommit: number | null;
  localBranches: number;
  remoteBranches: number;
  tags: number;
  files: number;
  sizeBytes: number;
}

export type Role = "guest" | "read" | "triage" | "write" | "maintain" | "admin";

export interface Collaborator {
  login: string;
  name: string | null;
  avatarUrl: string | null;
  webUrl: string | null;
  role: string | null;
  pending: boolean;
  /** Pass back to `removePerson`. */
  id: string | null;
  /** False for owners and access inherited from a group/organisation. */
  removable: boolean;
}

export interface AccessView {
  status: "ok" | "noRemote" | "noAccount" | "unsupported" | "error";
  account: Account | null;
  repo: string | null;
  host: string | null;
  webUrl: string | null;
  canInvite: boolean;
  people: Collaborator[];
  error: string | null;
}

export interface InviteResult {
  who: string;
  ok: boolean;
  message: string;
}

// ---- issues and pull requests ----

export type TrackerKind = "issue" | "pull";
export type StateFilter = "open" | "closed" | "all";
export type MergeMethod = "merge" | "squash" | "rebase";

export interface TrackerContext {
  status: "ok" | "noRemote" | "noAccount" | "unsupported" | "error";
  account: Account | null;
  repo: string | null;
  host: string | null;
  webUrl: string | null;
  defaultBranch: string | null;
  mergeMethods: MergeMethod[];
  /** Releases: drafts and pre-releases exist on this host (not GitLab). */
  releaseDrafts: boolean;
  /** Releases: the host can write notes from merged pull requests (GitHub). */
  generateNotes: boolean;
  error: string | null;
}

export interface TrackerUser {
  login: string;
  avatarUrl: string | null;
  webUrl: string | null;
}

export interface TrackerLabel {
  name: string;
  color: string | null;
}

export interface TrackerItem {
  kind: TrackerKind;
  number: number;
  title: string;
  state: "open" | "closed" | "merged";
  draft: boolean;
  author: TrackerUser | null;
  /** ISO 8601 */
  createdAt: string;
  updatedAt: string;
  comments: number | null;
  labels: TrackerLabel[];
  assignees: TrackerUser[];
  webUrl: string | null;
  head: string | null;
  base: string | null;
  fromFork: boolean;
}

export interface TrackerComment {
  id: string;
  author: TrackerUser | null;
  body: string;
  createdAt: string;
  webUrl: string | null;
}

export interface TrackerDetail {
  item: TrackerItem;
  body: string;
  comments: TrackerComment[];
  mergeable: boolean | null;
  additions: number | null;
  deletions: number | null;
  changedFiles: number | null;
  commits: number | null;
}

export interface TrackerPatch {
  title?: string;
  body?: string;
  state?: "open" | "closed";
}

export interface NewTrackerItem {
  title: string;
  body: string;
  head?: string | null;
  base?: string | null;
  draft?: boolean;
}

/** Release "id" that opens the new-release form (git forbids ":" in tag names). */
export const NEW_RELEASE = ":new";

export interface ReleaseAsset {
  name: string;
  size: number | null;
  downloads: number | null;
  url: string;
  /** Generated source archive rather than an uploaded file. */
  source: boolean;
}

export interface Release {
  /** GitHub/Gitea: numeric id; GitLab: the tag. */
  id: string;
  tag: string;
  name: string;
  body: string;
  draft: boolean;
  prerelease: boolean;
  latest: boolean;
  createdAt: string;
  publishedAt: string | null;
  author: TrackerUser | null;
  webUrl: string | null;
  target: string | null;
  assets: ReleaseAsset[];
}

export interface ReleaseInput {
  tag: string;
  target: string | null;
  name: string;
  body: string;
  draft: boolean;
  prerelease: boolean;
}

export interface EngineStatus {
  engine: EngineInfo | null;
  /** installed: right version (for TouchDesigner also a newer build) · unknown: version unreadable · mismatch: only others · missing: none. */
  state: "installed" | "unknown" | "mismatch" | "missing";
  matched: { id: string; version: string | null; path: string; detected: boolean } | null;
  installations: { id: string; version: string | null; path: string; detected: boolean }[];
}

// ---- project metadata (.werk/project.toml) ----

export type EngineKind = "unreal" | "unity" | "touchdesigner" | "godot" | "generic";

export interface EngineInfo {
  kind: EngineKind;
  version: string | null;
  projectFile: string | null;
}

export interface ProjectOverview {
  path: string;
  folderName: string;
  name: string | null;
  icon: string | null;
  engine: EngineInfo | null;
  configured: boolean;
  /** Version the engine's own files report, when it differs from the project file. */
  detectedVersion: string | null;
  branch: string | null;
  missing: boolean;
  error: string | null;
  favorite: boolean;
  archived: boolean;
  /** The user's own start-screen group (a filter on the start screen). */
  group: string | null;
  /** The GitLab group (namespace) of the origin, e.g. `studio/clients`. */
  hostGroup: { host: string; path: string } | null;
  /** The `origin` remote, else the first one. */
  origin: { name: string; url: string; host: string | null; repo: string | null } | null;
  /** The werk. account assigned to the project. */
  account: { id: string; label: string; provider: Provider; host: string; username: string } | null;
  /** Identity git uses for commits, when no account is assigned. */
  gitUser: { name: string | null; email: string | null } | null;
}

export interface ProjectMeta {
  name: string | null;
  icon: string | null;
  engine: EngineInfo | null;
}

export interface ProjectMetaView {
  meta: ProjectMeta | null;
  detected: EngineInfo | null;
  iconPreview: string | null;
}

export const ENGINE_LABEL: Record<EngineKind, string> = {
  unreal: "Unreal",
  unity: "Unity",
  touchdesigner: "TouchDesigner",
  godot: "Godot",
  generic: "Generic",
};

/**
 * Short, familiar version for badges: Unity "6000.0.23f1" → "6.0",
 * "2022.3.40f1" → "2022.3"; other engines as written.
 */
export function shortVersion(kind: EngineKind, version: string | null): string | null {
  if (!version) return null;
  if (kind === "unity") {
    const m = version.match(/^(\d+)\.(\d+)/);
    if (!m) return version;
    // Unity 6 reports itself as 6000.x internally.
    return Number(m[1]) >= 6000 ? `${Number(m[1]) / 1000}.${m[2]}` : `${m[1]}.${m[2]}`;
  }
  return version;
}

/** "Unreal 5.4", "Unity 6.0", "TouchDesigner 2025.33230". */
export function engineLabel(engine: EngineInfo | null): string | null {
  if (!engine || engine.kind === "generic") return null;
  const v = shortVersion(engine.kind, engine.version);
  return v ? `${ENGINE_LABEL[engine.kind]} ${v}` : ENGINE_LABEL[engine.kind];
}

export const KIND_LETTER: Record<ChangeKind, string> = {
  added: "A",
  modified: "M",
  deleted: "D",
  renamed: "R",
  typechange: "T",
  untracked: "U",
  conflicted: "!",
};

/** "5 min ago" for recent times, a short date otherwise. */
export function relativeTime(seconds: number): string {
  const diff = Date.now() / 1000 - seconds;
  if (diff < 60) return "just now";
  if (diff < 3600) return `${Math.floor(diff / 60)} min ago`;
  if (diff < 86400) return `${Math.floor(diff / 3600)} h ago`;
  if (diff < 7 * 86400) return `${Math.floor(diff / 86400)} d ago`;
  return new Date(seconds * 1000).toLocaleDateString(undefined, {
    year: "numeric",
    month: "short",
    day: "numeric",
  });
}

export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}
