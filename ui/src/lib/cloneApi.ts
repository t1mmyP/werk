// Wrappers for the clone commands in app/src/clone.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Account } from "./api";

export interface RemoteRepo {
  fullName: string;
  name: string;
  description: string;
  private: boolean;
  webUrl: string;
  httpsUrl: string;
  sshUrl: string;
  /** URL werk. clones with for this account. */
  cloneUrl: string;
  updatedAt: string;
}

export interface ClonePrefill {
  url?: string | null;
  accountId?: string | null;
  /** `url` came from the clipboard: only fill it into an empty field. */
  fromClipboard?: boolean;
}

export const cloneApi = {
  openWindow: (prefill: ClonePrefill = {}) =>
    invoke<void>("open_clone_window", { url: prefill.url ?? null, accountId: prefill.accountId ?? null }),
  accountRepos: (accountId: string) => invoke<RemoteRepo[]>("account_repos", { accountId }),
  folderName: (url: string) => invoke<string>("clone_folder_name", { url }),
  checkTarget: (parentDir: string, folderName: string) =>
    invoke<string | null>("check_clone_target", { parentDir, folderName }),
  clone: (request: { url: string; parentDir: string; folderName: string; accountId: string | null }) =>
    invoke<string>("clone_repo", { request }),
  /** Closes the clone window; with `path`, the main window opens that project. */
  finish: (path: string | null) => invoke<void>("finish_clone", { path }),
};

/** Accounts werk. can list repositories for (provider API + stored token). */
export const canBrowse = (a: Account) => a.provider !== "generic" && a.hasToken;

/** Host of a git URL (https://host/…, ssh://user@host/…, user@host:path), lowercase. */
export function hostOfUrl(url: string): string | null {
  const u = url.trim();
  const m = u.match(/^[a-z+]+:\/\/(?:[^@/]*@)?([^/:]+)/i) ?? u.match(/^(?:[^@/]+@)?([^/:\\]{2,}):/);
  return m ? m[1].toLowerCase() : null;
}

export const onCloneProgress = (cb: (line: string) => void): Promise<UnlistenFn> =>
  listen<{ line: string }>("werk://clone-progress", (e) => cb(e.payload.line));
export const onClonePrefill = (cb: (p: ClonePrefill) => void): Promise<UnlistenFn> =>
  listen<ClonePrefill>("werk://clone-prefill", (e) => cb(e.payload));
export const onProjectCloned = (cb: (path: string) => void): Promise<UnlistenFn> =>
  listen<string>("werk://project-cloned", (e) => cb(e.payload));
export const onOpenProject = (cb: (path: string) => void): Promise<UnlistenFn> =>
  listen<string>("werk://open-project", (e) => cb(e.payload));

/** "3 days ago" style, for repository lists. */
export function ago(iso: string): string {
  const t = Date.parse(iso);
  if (!t) return "";
  const s = Math.max(0, (Date.now() - t) / 1000);
  const units: [number, string][] = [
    [31536000, "year"],
    [2592000, "month"],
    [604800, "week"],
    [86400, "day"],
    [3600, "hour"],
    [60, "minute"],
  ];
  for (const [n, name] of units) {
    const v = Math.floor(s / n);
    if (v >= 1) return `${v} ${name}${v > 1 ? "s" : ""} ago`;
  }
  return "just now";
}
