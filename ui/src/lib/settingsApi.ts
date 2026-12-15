// Typed wrappers for the settings window and the "New project" flow
// (commands in app/src/settings.rs and app/src/new_project.rs).
import { invoke } from "@tauri-apps/api/core";
import { emit, listen, type UnlistenFn } from "@tauri-apps/api/event";
import type { Account, EngineKind, Provider, Role } from "./api";
export type { Role } from "./api";

export type SettingsSection = "general" | "accounts" | "team" | "programs" | "templates" | "updates";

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

export type TerminalKind =
  | "system"
  | "powerShell"
  | "cmd"
  | "gitBash"
  | "wsl"
  | "iterm"
  | "ghostty"
  | "kitty"
  | "alacritty"
  | "wezTerm"
  | "warp"
  | "custom";

/** One terminal the picker offers, detected by the backend (macOS). */
export interface TerminalOption {
  kind: TerminalKind;
  label: string;
}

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
  invites: Invitee[];
}

/** Someone invited to a new repository, with their access level. */
export interface Invitee {
  /** Username on the host (GitLab: or an email address). */
  who: string;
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
  /** `section` may carry a query, e.g. `team?provider=github&username=alex` (see `teamPrefillSection`). */
  openSettings: (section?: SettingsSection | `${SettingsSection}?${string}`) => invoke<void>("open_settings", { section }),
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
  team: () => invoke<TeamMember[]>("list_team"),
  saveTeamMember: (member: TeamMember) => invoke<TeamMember>("save_team_member", { member }),
  deleteTeamMember: (id: string) => invoke<void>("delete_team_member", { id }),
  lookupHostUser: (provider: Provider, host: string, username: string, accountId?: string | null) =>
    invoke<LookupResult>("lookup_host_user", { provider, host, username, accountId: accountId ?? null }),
  /** Who has access to the known projects; `paths` = the start screen's projects. */
  scanTeamCandidates: (paths: string[]) => invoke<ScanResult>("scan_team_candidates", { paths }),
};

/** Someone with access to a known project (Settings › Team › Scan projects). */
export interface Candidate {
  provider: Provider;
  host: string;
  username: string;
  name: string | null;
  avatarUrl: string | null;
  webUrl: string | null;
  projects: string[];
  /** Team member who already has this account. */
  memberId: string | null;
}

export interface ScanResult {
  candidates: Candidate[];
  scanned: number;
  problems: { project: string; message: string }[];
}

/** Projects on the start screen (main window's localStorage, shared by all windows). */
export function knownProjectPaths(): string[] {
  try {
    const list = JSON.parse(localStorage.getItem("werk.recentRepos") ?? "[]");
    return Array.isArray(list) ? list.filter((p): p is string => typeof p === "string") : [];
  } catch {
    return [];
  }
}

// ---- team ------------------------------------------------------------------

/** One account of a team member on a git host. */
export interface TeamIdentity {
  provider: Provider;
  host: string;
  username: string;
  avatarUrl?: string | null;
  displayName?: string | null;
}

/** A person werk. knows (Settings › Team). */
export interface TeamMember {
  id: string;
  name: string;
  emails: string[];
  /** Own picture (`data:` or `https:` URL). */
  avatar?: string | null;
  identities: TeamIdentity[];
  note?: string;
}

export interface HostUser {
  username: string;
  name: string | null;
  avatarUrl: string | null;
  webUrl: string | null;
}

export interface LookupResult {
  user: HostUser | null;
  /** False if no connected account on that host could ask. */
  checked: boolean;
}

/** Same host (case-insensitive, port ignored) – mirrors `hosts_match` in Rust. */
export function sameHost(a: string, b: string): boolean {
  const norm = (h: string) => h.trim().replace(/\/+$/, "").toLowerCase();
  const [x, y] = [norm(a), norm(b)];
  return x === y || x.split(":")[0] === y.split(":")[0];
}

/** The member's account on the account's host, if any. */
export function identityOn(m: TeamMember, a: Pick<Account, "provider" | "host">): TeamIdentity | null {
  return m.identities.find((i) => i.provider === a.provider && sameHost(i.host, a.host)) ?? null;
}

/**
 * How `m` can be invited with account `a`: their username on that host, or
 * (GitLab only) an email address. `null` = not reachable through this account.
 */
export function inviteHandle(m: TeamMember, a: Pick<Account, "provider" | "host">): { who: string; viaEmail: boolean } | null {
  const id = identityOn(m, a);
  if (id) return { who: id.username, viaEmail: false };
  if (a.provider === "gitlab" && m.emails[0]) return { who: m.emails[0], viaEmail: true };
  return null;
}

/** Picture to show for a member: own picture, else the first one from a host. */
export function memberAvatar(m: TeamMember): string | null {
  return m.avatar || m.identities.find((i) => i.avatarUrl)?.avatarUrl || null;
}

/** Settings section that opens Team with a new person prefilled from a host account. */
export function teamPrefillSection(p: { provider: Provider; host: string; username: string }): `team?${string}` {
  return `team?${new URLSearchParams({ provider: p.provider, host: p.host, username: p.username })}`;
}

export interface TeamPrefill {
  provider: Provider;
  host: string;
  username: string;
}

export function parseTeamPrefill(query: string): TeamPrefill | null {
  const q = new URLSearchParams(query);
  const username = q.get("username")?.trim();
  const provider = q.get("provider") as Provider | null;
  if (!username || !provider) return null;
  return { provider, host: q.get("host") ?? "", username };
}

/** Access levels as the provider names them, lowest first. */
export function rolesFor(provider: Provider): { id: Role; label: string; hint: string }[] {
  switch (provider) {
    case "gitlab":
      return [
        { id: "guest", label: "Guest", hint: "Sees issues and the wiki, no code of private projects" },
        { id: "read", label: "Reporter", hint: "Clone and pull, manage issues" },
        { id: "write", label: "Developer", hint: "Push to unprotected branches" },
        { id: "maintain", label: "Maintainer", hint: "Push to protected branches, manage settings" },
      ];
    case "github":
      return [
        { id: "read", label: "Read", hint: "Clone and pull" },
        { id: "triage", label: "Triage", hint: "Read, plus manage issues and pull requests" },
        { id: "write", label: "Write", hint: "Push" },
        { id: "maintain", label: "Maintain", hint: "Push and manage the repository" },
        { id: "admin", label: "Admin", hint: "Full access, including deleting the repository" },
      ];
    default:
      return [
        { id: "read", label: "Read", hint: "Clone and pull" },
        { id: "write", label: "Write", hint: "Push" },
        { id: "admin", label: "Admin", hint: "Full access" },
      ];
  }
}

const ROLE_ORDER: Role[] = ["guest", "read", "triage", "write", "maintain", "admin"];

/** `role` if the provider has it, else the closest lower one (or its lowest). */
export function fitRole(role: Role, provider: Provider): Role {
  const ids = rolesFor(provider).map((r) => r.id);
  if (ids.includes(role)) return role;
  const below = ids.filter((id) => ROLE_ORDER.indexOf(id) < ROLE_ORDER.indexOf(role));
  return below[below.length - 1] ?? ids[0];
}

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
