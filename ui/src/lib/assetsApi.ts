// Typed wrappers around the asset commands in app/src/assets.rs.
// Types mirror crates/werk-assets and crates/werk-git/src/assets.rs (camelCase via serde).
import { invoke } from "@tauri-apps/api/core";
import type { CommitInfo } from "./api";

export interface AssetVersion {
  number: number;
  /** "v003" */
  label: string;
  commit: string;
  shortCommit: string;
  author: string;
  email: string;
  time: number;
  note: string;
  /** The asset's name when this version was published. */
  assetName: string | null;
  /** Whether the remote has it; null without a remote. */
  published: boolean | null;
}

export interface AssetSummary {
  id: string;
  name: string;
  kind: string;
  description: string | null;
  members: string[];
  includes: string[];
  thumbnail: string | null;
  /** Repo-relative path of the manifest. */
  path: string;
  latest: AssetVersion | null;
  versionCount: number;
  /** Commits changed the asset's files since the latest version. */
  changedSinceLatest: boolean;
  /** Asset files with uncommitted changes. */
  dirty: string[];
  manifestDirty: boolean;
}

export interface AssetTestState {
  assetId: string;
  assetName: string;
  number: number;
  label: string;
  commit: string;
  stash: string | null;
  paths: string[];
  started: number;
}

export interface AssetList {
  assets: AssetSummary[];
  /** Manifests that could not be read: [path, error]. */
  broken: [string, string][];
  test: AssetTestState | null;
  kinds: string[];
  hasRemote: boolean;
}

export interface MemberPreview {
  /** Files as shown: a Unity `.meta` file counts with its file. */
  count: number;
  paths: string[];
}

export interface AssetDetail {
  asset: AssetSummary;
  versions: AssetVersion[];
  commits: CommitInfo[];
  files: MemberPreview;
}

export interface AssetInput {
  name: string;
  kind: string;
  description: string | null;
  members: string[];
  /** Project file shown as the picture (null: automatic). */
  thumbnail: string | null;
  /** A new custom picture (PNG/JPEG data URL); replaces `thumbnail`. */
  thumbnailImage?: string | null;
}

/** The picture an asset gets from its files. */
export interface AutoThumbnail {
  url: string;
  /** Repo-relative file it was taken from. */
  source: string | null;
}

/** Custom pictures live here (managed by werk., removed with the asset). */
export const CUSTOM_THUMBNAIL_DIR = ".werk/assets/thumbnails/";

export interface AssetSyncReport {
  remote: boolean;
  fetched: number;
  pushed: number;
  /** [asset id, old number, new number] */
  renumbered: [string, number, number][];
}

export type DepKind = "asset" | "file" | "missing" | "external";

/** File `from` uses `to` (a path, or a package name when it is not a project file). */
export interface DepLink {
  from: string;
  to: string;
  soft: boolean;
}

export interface DepNode {
  kind: DepKind;
  /** Asset id, file path or package name. */
  id: string;
  name: string;
  assetKind: string | null;
  latest: string | null;
  /** Listed in the manifest's includes. */
  included: boolean;
  links: DepLink[];
}

export interface Dependencies {
  uses: DepNode[];
  usedBy: DepNode[];
  /** References between the asset's own files. */
  internal: DepLink[];
  scanned: number;
  failed: [string, string][];
  truncated: boolean;
  /** An Unreal project was found. */
  unreal: boolean;
  /** A Unity project was found. */
  unity: boolean;
}

export interface BrowseEntry {
  name: string;
  path: string;
  dir: boolean;
  size: number;
  ignored: boolean;
}

export type RestoreMode = "test" | "overwrite";
export type DirtyAction = "abort" | "stash" | "discard";

/** Asset windows are bound to one project and send its path with every command. */
let boundRepo: string | null = null;
export function bindAssetsRepo(path: string | null) {
  boundRepo = path;
}
const call = <T>(cmd: string, args: Record<string, unknown> = {}) => invoke<T>(cmd, { ...args, repo: boundRepo });

export const assetsApi = {
  list: () => call<AssetList>("assets_list"),
  detail: (id: string) => call<AssetDetail>("asset_detail", { id }),
  previewMembers: (members: string[]) => call<MemberPreview>("asset_preview_members", { members }),
  create: (input: AssetInput) => call<AssetSummary>("asset_create", { input }),
  update: (id: string, input: AssetInput) => call<AssetSummary>("asset_update", { id, input }),
  remove: (id: string) => call<void>("asset_delete", { id }),
  publish: (id: string, note: string, commitMessage: string | null, push: boolean) =>
    call<{ version: AssetVersion; pushError: string | null }>("asset_publish", { id, note, commitMessage, push }),
  sync: (push: boolean) => call<AssetSyncReport>("asset_sync", { push }),
  restore: (id: string, number: number, mode: RestoreMode, dirty: DirtyAction) =>
    call<{ changed: number; stashed: boolean }>("asset_restore", { id, number, mode, dirty }),
  testState: () => call<AssetTestState | null>("asset_test_state"),
  keepTest: () => call<void>("asset_test_keep"),
  discardTest: () => call<void>("asset_test_discard"),
  /** A picked file or folder as a repo-relative member entry (null: outside the project). */
  memberPath: (path: string) => call<string | null>("asset_member_path", { path }),
  thumbnail: (id: string) => call<string | null>("asset_thumbnail", { id }),
  /** The picture found in the files `members` cover (Unreal thumbnail, Unity main texture, image). */
  autoThumbnail: (members: string[]) => call<AutoThumbnail | null>("asset_thumbnail_auto", { members }),
  /** An image file from disk (any path) as a PNG data URL for cropping. */
  imageFile: (path: string) => invoke<string>("asset_image_file", { path }),
  /** The image on the clipboard as a PNG data URL. */
  clipboardImage: () => invoke<string | null>("asset_clipboard_image"),
  dependencies: (id: string) => call<Dependencies>("asset_dependencies", { id }),
  /** One folder of the working copy ("" = project root). */
  browseDir: (dir: string) => call<BrowseEntry[]>("asset_browse_dir", { dir }),
  /** A file's picture (image or Unreal thumbnail) as a data URL. */
  filePicture: (path: string) => call<string | null>("asset_file_picture", { path }),
  remoteHost: () => call<string | null>("asset_remote_host"),
  /** Opens (or focuses) the asset's own window. */
  openWindow: (id: string, name: string) => call<void>("open_asset_window", { id, name }),
};

export const KIND_LABELS: Record<string, string> = {
  character: "Character",
  prop: "Prop",
  environment: "Environment",
  material: "Material",
  vfx: "VFX",
  level: "Level",
  other: "Other",
};

export function kindLabel(kind: string): string {
  return KIND_LABELS[kind] ?? kind.charAt(0).toUpperCase() + kind.slice(1);
}

export function nextLabel(latest: AssetVersion | null): string {
  return `v${String((latest?.number ?? 0) + 1).padStart(3, "0")}`;
}
