// Typed wrappers for self-update (commands in app/src/updater.rs).
import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

export interface UpdateInfo {
  version: string;
  /** Release notes (Markdown). */
  notes: string | null;
  /** Seconds since the epoch. */
  date: number | null;
}

/** "nightly" also offers automatic builds of main (see app/src/updater.rs). */
export type UpdateChannel = "stable" | "nightly";

export interface UpdateStatus {
  currentVersion: string;
  channel: UpdateChannel;
  /** False in builds without an updater key (local builds). */
  enabled: boolean;
  available: UpdateInfo | null;
  downloading: boolean;
  downloaded: boolean;
}

export interface UpdateProgress {
  downloaded: number;
  total: number | null;
}

export const updateApi = {
  status: () => invoke<UpdateStatus>("update_status"),
  check: () => invoke<UpdateStatus>("update_check"),
  /** Saves the channel and forgets an update found on the old one; check again afterwards. */
  setChannel: (channel: UpdateChannel) => invoke<UpdateStatus>("update_set_channel", { channel }),
  download: () => invoke<UpdateStatus>("update_download"),
  /** Installs and restarts werk.; only returns on failure. */
  apply: () => invoke<void>("update_apply"),
};

/** Fired by the background check (and manual checks) when a newer version exists. */
export function onUpdateAvailable(cb: (info: UpdateInfo) => void): Promise<UnlistenFn> {
  return listen<UpdateInfo>("werk://update-available", (e) => cb(e.payload));
}

export function onUpdateProgress(cb: (p: UpdateProgress) => void): Promise<UnlistenFn> {
  return listen<UpdateProgress>("werk://update-progress", (e) => cb(e.payload));
}
