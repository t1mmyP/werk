// Typed wrappers for the settings window and the "New project" flow
// (commands in app/src/settings.rs and app/src/new_project.rs).
import { invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { EngineKind } from "./api";

export type SettingsSection = "general" | "accounts" | "programs" | "templates" | "updates";

export interface Installation {
  id: string;
  version: string | null;
  path: string;
  detected: boolean;
}

export interface Program {
  kind: EngineKind;
  installations: Installation[];
  hiddenInstallations: string[];
  defaultInstallation: string | null;
  gitignore: string;
  lfsPatterns: string[];
  lockablePatterns: string[];
  customized: boolean;
}

export interface TemplateFile {
  path: string;
  content: string;
}

export interface Template {
  id: string;
  name: string;
  description: string;
  program: EngineKind;
  folders: string[];
  files: TemplateFile[];
  gitignoreExtra: string;
  lfsExtra: string[];
  sourceDir: string | null;
  engineFolder: string;
  createEngineProject: boolean;
  useLfs: boolean;
  builtin: boolean;
}

export interface Defaults {
  projectsDir: string | null;
  defaultBranch: string;
  defaultAccountId: string | null;
  privateRepos: boolean;
  lastTemplateId: string | null;
  /** Terminal opened in the project folder (Ctrl+Alt+T). */
  terminal: TerminalSetting;
  /** Editor id for "Open in text editor" when a project has none; null = first one found. */
  editor: string | null;
}

export type TerminalKind = "system" | "powerShell" | "cmd" | "gitBash" | "wsl" | "custom";

export interface TerminalSetting {
  kind: TerminalKind;
  /** For "custom": command line, `{path}` becomes the quoted project folder. */
  command: string;
}

export interface Namespace {
  id: string;
  path: string;
  displayName: string;
  personal: boolean;
}

export type Role = "read" | "write" | "maintain" | "admin";

export interface NewProjectRequest {
  name: string;
  parentDir: string;
  folderName: string;
  templateId: string;
  installationId: string | null;
  /** Engine preset (`enginePresets`); null = the template's own setup. */
  presetId: string | null;
  accountId: string | null;
  remote: { namespace: string | null; repoName: string; description: string; private: boolean } | null;
  invites: string[];
  role: Role;
}

export interface HostedRepo {
  fullName: string;
  webUrl: string;
  httpsUrl: string;
  sshUrl: string;
}

export interface NewProjectResult {
  path: string;
  remote: HostedRepo | null;
  invites: { who: string; ok: boolean; message: string }[];
  warnings: string[];
}

/** A starting point an installed engine version ships with (or Blank). */
export interface EnginePreset {
  id: string;
  name: string;
  description: string;
  category: string | null;
  cpp: boolean;
  blank: boolean;
  hasThumbnail: boolean;
}

export type StepId = "folder" | "git" | "remote" | "push" | "invite";
export interface Progress {
  step: StepId;
  state: "running" | "done" | "failed" | "skipped";
  message: string;
}

export const PROGRAM_KINDS: EngineKind[] = ["unity", "unreal", "touchdesigner", "godot", "generic"];

export const PROGRAM_INFO: Record<EngineKind, { label: string; hint: string; exe: string }> = {
  unity: { label: "Unity", hint: "Editors installed with Unity Hub are found automatically.", exe: "Unity.exe / Unity.app" },
  unreal: { label: "Unreal Engine", hint: "Engines installed with the Epic Games Launcher are found automatically.", exe: "UnrealEditor.exe" },
  touchdesigner: { label: "TouchDesigner", hint: "Installs under Program Files/Derivative or /Applications are found automatically.", exe: "TouchDesigner.exe" },
  godot: { label: "Godot", hint: "Godot has no installer – add the editor executable by hand.", exe: "Godot_v4…" },
  generic: { label: "No engine", hint: "Git defaults for projects without an engine (art libraries, tools, docs).", exe: "" },
};

/** Providers werk. can create repositories on / invite people for. */
export const CAN_CREATE = new Set(["github", "gitlab", "gitea", "bitbucket"]);
export const CAN_INVITE = new Set(["github", "gitlab", "gitea"]);

/** A git repository found in a folder (first-boot scan). */
export interface FoundRepo {
  path: string;
  name: string;
  origin: string | null;
}

export const settingsApi = {
  openSettings: (section?: SettingsSection) => invoke<void>("open_settings", { section }),
  programs: (scan = true) => invoke<Program[]>("list_programs", { scan }),
  saveProgram: (program: Program) => invoke<Program>("save_program", { program }),
  resetProgram: (kind: EngineKind) => invoke<Program>("reset_program", { kind }),
  addInstallation: (kind: EngineKind, path: string, version?: string) =>
    invoke<Program>("add_installation", { kind, path, version }),
  removeInstallation: (kind: EngineKind, id: string) => invoke<Program>("remove_installation", { kind, id }),
  unhideInstallations: (kind: EngineKind) => invoke<Program>("unhide_installations", { kind }),
  templates: () => invoke<Template[]>("list_templates"),
  saveTemplate: (template: Template) => invoke<Template>("save_template", { template }),
  deleteTemplate: (id: string) => invoke<void>("delete_template", { id }),
  defaults: () => invoke<Defaults>("get_defaults"),
  saveDefaults: (defaults: Defaults) => invoke<void>("save_defaults", { defaults }),
  namespaces: (accountId: string) => invoke<Namespace[]>("hosting_namespaces", { accountId }),
  checkTarget: (parentDir: string, folderName: string) =>
    invoke<string | null>("check_project_target", { parentDir, folderName }),
  slug: (name: string) => invoke<string>("project_slug", { name }),
  enginePresets: (kind: EngineKind, installationId: string | null) =>
    invoke<EnginePreset[]>("engine_presets", { kind, installationId }),
  enginePresetThumbnail: (kind: EngineKind, installationId: string | null, presetId: string) =>
    invoke<string | null>("engine_preset_thumbnail", { kind, installationId, presetId }),
  createProject: (request: NewProjectRequest) => invoke<NewProjectResult>("create_project", { request }),
  scanGitRepos: (root: string) => invoke<FoundRepo[]>("scan_git_repos", { root }),
};

const FIRST_BOOT = "werk://show-first-boot";

/** Asks the main window to show the first-boot screen again (DEV builds). */
export function showFirstBoot() {
  return emit(FIRST_BOOT);
}

export function onShowFirstBoot(cb: () => void): Promise<UnlistenFn> {
  return listen(FIRST_BOOT, () => cb());
}

const CHANGED = "werk://settings-changed";

/** Tells every window that settings changed (accounts, programs, templates, defaults). */
export function announceSettingsChanged(what: SettingsSection) {
  return emit(CHANGED, what);
}

export function onSettingsChanged(cb: (what: SettingsSection) => void): Promise<UnlistenFn> {
  return listen<SettingsSection>(CHANGED, (e) => cb(e.payload));
}

export function onProgress(cb: (p: Progress) => void): Promise<UnlistenFn> {
  return listen<Progress>("werk://new-project-progress", (e) => cb(e.payload));
}

/** Splits a textarea into trimmed, non-empty lines. */
export function lines(text: string): string[] {
  return text
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter(Boolean);
}
