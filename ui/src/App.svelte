<script lang="ts">
  import { ask, open } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { onMount, untrack } from "svelte";
  import {
    api,
    errorText,
    hostIcon,
    type Account,
    type BranchInfo,
    type Environment,
    type GraphRow,
    type RemoteHost,
    type RemoteInfo,
    type RepoInfo,
    type StashInfo,
    type StatusEntry,
    type TagInfo,
    type TrackerKind,
  } from "./lib/api";
  import PushDialog, { type PushOptions } from "./lib/PushDialog.svelte";
  import ChangesView from "./lib/ChangesView.svelte";
  import GitErrorDialog, { type ProblemAction } from "./lib/GitErrorDialog.svelte";
  import { parseGitError, type GitProblem } from "./lib/gitErrors";
  import { cloneApi, onOpenProject, onProjectCloned } from "./lib/cloneApi";
  import HistoryView from "./lib/HistoryView.svelte";
  import HomeView from "./lib/HomeView.svelte";
  import NewProjectDialog from "./lib/NewProjectDialog.svelte";
  import ProjectSettingsView from "./lib/ProjectSettingsView.svelte";
  import ProjectTabs, { type ProjectTab } from "./lib/ProjectTabs.svelte";
  import Icon from "./lib/Icon.svelte";
  import Sidebar from "./lib/Sidebar.svelte";
  import StartScreen from "./lib/StartScreen.svelte";
  import StatusBar, { type Activity } from "./lib/StatusBar.svelte";
  import Tabs from "./lib/Tabs.svelte";
  import TrackerView from "./lib/TrackerView.svelte";
  import { listTracker, resetTrackerCounts, setOpenCount, tracker, TRACKER_PAGE } from "./lib/trackerStore.svelte";
  import ReleasesView from "./lib/ReleasesView.svelte";
  import AssetsView from "./lib/assets/AssetsView.svelte";
  import TestBanner from "./lib/assets/TestBanner.svelte";
  import { assetsApi, type AssetTestState } from "./lib/assetsApi";
  import TitleBar from "./lib/TitleBar.svelte";
  import { dragRegion, isMac } from "./lib/window";
  import { onSettingsChanged, onShowFirstBoot, settingsApi, type SettingsSection } from "./lib/settingsApi";
  import FirstBoot from "./lib/onboarding/FirstBoot.svelte";

  const RECENT_KEY = "werk.recentRepos";
  /** The start screen lists these; room for a whole projects folder found on first boot. */
  const RECENT_MAX = 200;

  let env = $state<Environment | null>(null);
  let info = $state<RepoInfo | null>(null);
  let status = $state<StatusEntry[]>([]);
  let branches = $state<BranchInfo[]>([]);
  let rows = $state<GraphRow[]>([]);
  let tags = $state<TagInfo[]>([]);
  let stashes = $state<StashInfo[]>([]);
  /** Remotes with their URLs (sidebar, push dialog). */
  let remoteList = $state<RemoteInfo[]>([]);
  /** The push dialog: which branch, and whether "Force push" starts ticked. */
  let pushing = $state<{ branch: string; force: boolean } | null>(null);
  /** Commit the History tab should select (sidebar clicks); a new object reveals again. */
  let historyFocus = $state<{ id: string } | null>(null);
  /** Branch picked in the sidebar or on a History label (full ref name, e.g. "main" or "origin/main"). */
  let selectedBranch = $state<string | null>(null);
  /** Cleared once the branch is gone (deleted, renamed, pruned on fetch). */
  const activeBranch = $derived(selectedBranch && branches.some((b) => b.name === selectedBranch) ? selectedBranch : null);
  /** The project's remotes with their host icon (history labels and header). */
  let remotes = $state<RemoteHost[]>([]);
  let tab = $state<"home" | "changes" | "history" | "assets" | "pulls" | "issues" | "releases" | "settings">("home");
  /** Item to show when the Pull requests / Issues tab opens (-1: new item form). */
  let trackerOpen = $state<number | null>(null);
  /** Release to show when the Releases tab opens (NEW_RELEASE: new release form). */
  let releaseOpen = $state<string | null>(null);
  let showNewProject = $state(false);
  /** The asset version being tested, shown in a bar on every tab. */
  let assetTest = $state<AssetTestState | null>(null);
  /** Bumped after every refresh so the Assets tab re-reads too. */
  let assetReload = $state(0);
  let projectAccount = $state<Account | null>(null);
  let displayName = $state<string | null>(null);
  let projectIcon = $state<string | null>(null);
  let busy = $state<string | null>(null);
  let error = $state<string | null>(null);
  /** A git error the dialog explains; `retry` repeats what failed. */
  let problem = $state<{ p: GitProblem; retry?: () => Promise<unknown> } | null>(null);
  /** File the Changes tab should select (set by the error dialog's file links). */
  let reveal = $state<{ path: string } | null>(null);
  let activity = $state<Activity | null>(null);
  /** Published releases, shown on the tab (null: unknown). */
  let releaseCount = $state<number | null>(null);
  /** Open pull requests / issues come from the tracker store, which the tabs' lists update too. */
  const openCount = (kind: TrackerKind) => (info && tracker.path === info.path ? tracker.open[kind] : null);
  let countsAt = 0;
  /**
   * One spelling per folder: the backend reports a path as `D:\x` (new project)
   * or `D:/x/` (libgit2 workdir), so normalise separators and trailing slashes.
   */
  function normPath(p: string): string {
    const win = /^[A-Za-z]:[\\/]|^\\\\/.test(p);
    let s = win ? p.replace(/\//g, "\\") : p;
    s = s.replace(/[\\/]+$/, "");
    if (/^[A-Za-z]:$/.test(s)) s += "\\";
    return s || p;
  }
  /** Windows paths are case-insensitive. */
  function pathKey(p: string): string {
    const s = normPath(p);
    return /^[A-Za-z]:\\|^\\\\/.test(s) ? s.toLowerCase() : s;
  }
  function dedupe(paths: string[]): string[] {
    const seen = new Set<string>();
    return paths.map(normPath).filter((p) => !seen.has(pathKey(p)) && !!seen.add(pathKey(p)));
  }

  // "strata.recentRepos" is the key from before the rename to werk.
  let recent = $state<string[]>(
    dedupe(JSON.parse(localStorage.getItem(RECENT_KEY) ?? localStorage.getItem("strata.recentRepos") ?? "[]")),
  );

  // First boot: shown once. Installs from before it existed (projects already
  // listed) count as set up. DEV builds can bring it back from Settings → General.
  const FIRST_BOOT_KEY = "werk.firstBootDone";
  if (!localStorage.getItem(FIRST_BOOT_KEY) && untrack(() => recent.length)) localStorage.setItem(FIRST_BOOT_KEY, "1");
  let firstBoot = $state(!localStorage.getItem(FIRST_BOOT_KEY));

  function closeFirstBoot() {
    firstBoot = false;
    localStorage.setItem(FIRST_BOOT_KEY, "1");
  }

  // Sidebar collapsed or not, remembered across projects and restarts.
  const SIDEBAR_KEY = "werk.sidebarCollapsed";
  let sidebarCollapsed = $state(localStorage.getItem(SIDEBAR_KEY) === "1");
  const sidebarChord = isMac ? "⌘B" : "Ctrl+B";

  function toggleSidebar() {
    sidebarCollapsed = !sidebarCollapsed;
    sidebarPeek = false;
    clearTimeout(peekTimer);
    localStorage.setItem(SIDEBAR_KEY, sidebarCollapsed ? "1" : "0");
  }

  // While collapsed, hovering the toggle slides the sidebar in over the page.
  // It stays while the pointer is on the toggle or the sidebar (menus and
  // dialogs it opens are part of it) and slides out shortly after leaving.
  let sidebarPeek = $state(false);
  let peekTimer: ReturnType<typeof setTimeout> | undefined;

  function openPeek() {
    clearTimeout(peekTimer);
    if (sidebarCollapsed) sidebarPeek = true;
  }
  function closePeekSoon() {
    clearTimeout(peekTimer);
    peekTimer = setTimeout(() => (sidebarPeek = false), 300);
  }

  // ---- Project tabs ----------------------------------------------------------
  // Every opened project gets a tab in the title bar. The host works on one
  // repository at a time, so switching tabs re-opens that repository there and
  // brings back what the tab showed (page, selected branch, last data) while
  // fresh data loads.

  type ProjectView = {
    info: RepoInfo;
    status: StatusEntry[];
    branches: BranchInfo[];
    rows: GraphRow[];
    tags: TagInfo[];
    stashes: StashInfo[];
    remoteList: RemoteInfo[];
    remotes: RemoteHost[];
    projectAccount: Account | null;
    displayName: string | null;
    projectIcon: string | null;
    releaseCount: number | null;
    tab: typeof tab;
    selectedBranch: string | null;
  };

  let openTabs = $state<ProjectTab[]>([]);
  /** What each tab in the background showed, by `pathKey`. */
  const parked = new Map<string, ProjectView>();
  /** Bumped whenever the shown project changes, so late answers for the previous one are dropped. */
  let viewGen = 0;

  const activeTab = $derived(info ? (openTabs.find((t) => pathKey(t.path) === pathKey(info!.path))?.path ?? null) : null);

  // The tab follows the project's display name and icon once they are loaded.
  $effect(() => {
    if (!info) return;
    const key = pathKey(info.path);
    const name = displayName || info.name;
    const icon = projectIcon;
    untrack(() => {
      const t = openTabs.find((t) => pathKey(t.path) === key);
      if (t && (t.name !== name || t.icon !== icon)) Object.assign(t, { name, icon });
    });
  });

  /** Remembers what the shown project looks like, so its tab can come back to it. */
  function park() {
    if (!info) return;
    parked.set(pathKey(info.path), {
      info,
      status,
      branches,
      rows,
      tags,
      stashes,
      remoteList,
      remotes,
      projectAccount,
      displayName,
      projectIcon,
      releaseCount,
      tab,
      selectedBranch,
    });
  }

  function unpark(v: ProjectView) {
    ({ status, branches, rows, tags, stashes, remoteList, remotes, projectAccount, displayName, projectIcon, releaseCount, tab, selectedBranch } = v);
  }

  /** Shows the project of an open tab. */
  async function switchTo(path: string, keepCurrent = true) {
    if (info && pathKey(info.path) === pathKey(path)) return;
    if (keepCurrent) park();
    error = null;
    const gen = ++viewGen;
    let fresh: RepoInfo;
    try {
      fresh = await api.openRepo(path);
    } catch (e) {
      if (gen === viewGen) showError(errorText(e));
      return;
    }
    if (gen !== viewGen) return;
    const before = parked.get(pathKey(path));
    clearProject();
    if (before) unpark(before);
    info = fresh;
    resetTrackerCounts(fresh.path);
    loadCounts();
    await Promise.all([refresh(), loadProjectMeta()]);
  }

  /** Back to the start screen; the open tabs stay. */
  function goHome() {
    park();
    viewGen++;
    clearProject();
  }

  function closeTab(path: string) {
    const key = pathKey(path);
    const i = openTabs.findIndex((t) => pathKey(t.path) === key);
    if (i < 0) return;
    openTabs.splice(i, 1);
    parked.delete(key);
    if (!info || pathKey(info.path) !== key) return;
    // The shown project closed: go to its neighbour, or home after the last one.
    const next = openTabs[i] ?? openTabs[i - 1];
    if (next) switchTo(next.path, false);
    else goHome();
  }

  /** Ctrl+Tab / Ctrl+Shift+Tab. */
  function cycleTabs(step: number) {
    if (!openTabs.length) return;
    const i = activeTab ? openTabs.findIndex((t) => t.path === activeTab) : -1;
    const next = openTabs[(i + step + openTabs.length) % openTabs.length];
    switchTo(next.path);
  }

  const current = $derived(branches.find((b) => b.isHead));
  const changeCount = $derived(status.length);

  onMount(() => {
    api.environment().then((e) => (env = e));
    const onFocus = () => {
      if (!info) return;
      refresh();
      // The host is asked at most every 30 s, focus changes are frequent.
      if (Date.now() - countsAt > 30_000) loadCounts();
    };
    window.addEventListener("focus", onFocus);
    // F5 re-reads the repository (the WebView would otherwise reload the page).
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Tab" && e.ctrlKey && !e.altKey && !e.metaKey && openTabs.length) {
        // Ctrl+Tab / Ctrl+Shift+Tab cycle through the open projects.
        e.preventDefault();
        cycleTabs(e.shiftKey ? -1 : 1);
      } else if (e.key === "F5") {
        e.preventDefault();
        if (info) refresh();
      } else if (e.code === "KeyB" && info && (isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey) && !e.altKey && !e.shiftKey) {
        // Ctrl+B (Cmd+B on macOS) shows or hides the sidebar.
        e.preventDefault();
        toggleSidebar();
      } else if (e.code === "KeyL" && info && (isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey) && !e.altKey && !e.shiftKey) {
        // Ctrl+L (Cmd+L on macOS) opens the project in its engine, like "Launch project".
        e.preventDefault();
        api.launchProject(null).catch((err) => showError(errorText(err)));
      } else if (e.code === "KeyO" && !e.shiftKey && info && isCtrlAltChord(e)) {
        // Ctrl+Alt+O (Cmd+Alt+O on macOS) opens the project folder in Explorer / Finder.
        e.preventDefault();
        api.showProjectFolder().catch((err) => showError(errorText(err)));
      } else if (e.code === "KeyT" && !e.shiftKey && info && isCtrlAltChord(e)) {
        // Ctrl+Alt+T (Cmd+Alt+T on macOS) opens a terminal in the project folder.
        e.preventDefault();
        api.showProjectTerminal().catch((err) => showError(errorText(err)));
      } else if (e.code === "KeyE" && !e.shiftKey && info && isCtrlAltChord(e)) {
        // Ctrl+Alt+E (Cmd+Alt+E on macOS) opens the project folder in its text editor.
        e.preventDefault();
        api.showProjectEditor().catch((err) => showError(errorText(err)));
      }
    };
    window.addEventListener("keydown", onKey, true);
    // Accounts edited in the settings window change the header chip.
    const unSettings = onSettingsChanged((what) => what === "accounts" && info && loadProjectMeta());
    // From the clone window: list a finished clone, open it on request.
    const unCloned = onProjectCloned((path) => remember(path));
    const unOpen = onOpenProject((path) => openPath(path));
    const unFirstBoot = onShowFirstBoot(() => {
      goHome();
      firstBoot = true;
    });
    return () => {
      unFirstBoot.then((f) => f());
      window.removeEventListener("focus", onFocus);
      window.removeEventListener("keydown", onKey, true);
      unSettings.then((f) => f());
      unCloned.then((f) => f());
      unOpen.then((f) => f());
    };
  });

  /**
   * Ctrl+Alt (Cmd+Alt on macOS). On Windows layouts with an AltGr key, WebView2
   * reports Ctrl+Alt as AltGraph with ctrlKey/altKey false. In a text field that
   * chord types a character (ó, ö, …), so it is left alone there.
   */
  function isCtrlAltChord(e: KeyboardEvent): boolean {
    if (e.altKey && (e.ctrlKey || e.metaKey)) return true;
    if (!e.getModifierState("AltGraph")) return false;
    const t = e.target as HTMLElement | null;
    return !(t && (t.isContentEditable || t.tagName === "INPUT" || t.tagName === "TEXTAREA"));
  }

  /**
   * Known git errors (files in the way, conflicts, rejected push, …) open a
   * dialog with fixes; anything else is shown as a toast. `retry` repeats the
   * failed operation for the dialog's "… & retry" buttons.
   */
  function showError(msg: string, retry?: () => Promise<unknown>) {
    const p = info ? parseGitError(msg) : null;
    if (p) {
      error = null;
      problem = { p, retry };
    } else {
      error = msg;
    }
  }

  // ---- Git error dialog ------------------------------------------------------

  const conflicted = $derived(
    status.filter((e) => e.staged === "conflicted" || e.unstaged === "conflicted").map((e) => e.path),
  );
  /** For conflicts git did not name, the files it still marks as conflicted. */
  const problemFiles = $derived(
    !problem
      ? []
      : problem.p.files.length || (problem.p.kind !== "conflict" && problem.p.kind !== "unmerged")
        ? problem.p.files
        : conflicted,
  );

  function showFile(path: string) {
    problem = null;
    tab = "changes";
    if (path) reveal = { path };
  }

  function revealFile(path: string) {
    if (!info) return;
    const sep = info.path.includes("\\") ? "\\" : "/";
    revealItemInDir(`${info.path}${sep}${path.split("/").join(sep)}`).catch((e) => showError(errorText(e)));
  }

  /** Runs `retry` again; a new failure opens its own dialog. */
  async function rerun(retry: () => Promise<unknown>) {
    try {
      await retry();
    } catch (e) {
      showError(errorText(e), retry);
    }
    await refresh();
  }

  /** Stashes `files`, repeats the operation and brings the changes back. */
  async function stashAndRetry(p: GitProblem, retry: () => Promise<unknown>) {
    try {
      await api.stashPush(p.files, `werk: set aside before ${p.command ?? "operation"}`);
    } catch (e) {
      return showError(errorText(e));
    }
    let failed: unknown = null;
    try {
      await retry();
    } catch (e) {
      failed = e;
    }
    try {
      await api.stashPop();
      if (failed) showError(errorText(failed), retry);
    } catch (e) {
      // Usually a conflict between the changes and what just came in: git keeps
      // the stash and the conflicts show up in Changes.
      showError(errorText(e));
    }
    await refresh();
  }

  async function discardAndRetry(p: GitProblem, retry: () => Promise<unknown>) {
    const n = p.files.length;
    const ok = await ask(
      `Discard your changes to ${n === 1 ? `"${p.files[0]}"` : `${n} files`}` +
        `${p.untracked.length ? " and delete the untracked ones" : ""}? This cannot be undone.`,
      { title: "Discard changes", kind: "warning" },
    );
    if (!ok) return;
    try {
      const untracked = new Set(p.untracked);
      const tracked = p.files.filter((f) => !untracked.has(f));
      if (tracked.length) await api.unstage(tracked);
      await api.discard(p.files);
    } catch (e) {
      return showError(errorText(e));
    }
    await rerun(retry);
  }

  async function abortOperation() {
    try {
      await api.abortOperation();
    } catch (e) {
      showError(errorText(e));
    }
    await refresh();
  }

  const ABORT_LABEL: Record<string, string> = {
    merge: "Abort merge",
    rebase: "Abort rebase",
    "cherry-pick": "Abort cherry-pick",
    revert: "Abort revert",
    am: "Abort apply",
  };

  const problemActions = $derived.by((): ProblemAction[] => {
    if (!problem) return [];
    const { p, retry } = problem;
    const out: ProblemAction[] = [];
    const abort = info?.state ? ABORT_LABEL[info.state] : undefined;
    switch (p.kind) {
      case "local-changes":
        out.push({ label: "Open Changes", run: () => showFile(p.files[0] ?? "") });
        if (retry) {
          out.push({
            label: "Discard & retry",
            danger: true,
            title: "Throw the changes to these files away, then try again",
            run: () => discardAndRetry(p, retry),
          });
          out.push({
            label: "Stash & retry",
            primary: true,
            title: "Set the changes aside, try again, then bring them back",
            run: () => stashAndRetry(p, retry),
          });
        }
        break;
      case "conflict":
      case "unmerged":
        if (abort) out.push({ label: abort, danger: true, title: "Go back to how things were before", run: abortOperation });
        out.push({ label: "Resolve in Changes", primary: true, run: () => showFile(problemFiles[0] ?? "") });
        break;
      case "push-rejected":
        out.push({
          label: "Force push…",
          danger: true,
          title: "Overwrite the remote branch with yours (e.g. after amending a pushed commit)",
          run: () => openPush(true),
        });
        out.push({
          label: "Pull, then push",
          primary: true,
          run: async () => {
            if (await network("Pull", () => api.pull())) await network("Push", api.push);
          },
        });
        break;
      case "divergent":
        out.push({ label: "Rebase", title: "git pull --rebase", run: () => network("Pull", () => api.pull(true)) });
        out.push({ label: "Merge", primary: true, title: "git pull --no-rebase", run: () => network("Pull", () => api.pull(false)) });
        break;
      case "auth":
        out.push({ label: "Accounts", run: () => openSettings("accounts") });
        out.push({ label: "Project account", run: () => (tab = "settings") });
        if (retry) out.push({ label: "Try again", primary: true, run: () => rerun(retry) });
        break;
      case "locked":
        if (retry) out.push({ label: "Try again", primary: true, run: () => rerun(retry) });
        break;
    }
    // The dialog closes after its action, unless that action opened a new one.
    return out.map((a) => ({
      ...a,
      run: async () => {
        const before = problem;
        await a.run();
        if (problem === before) problem = null;
      },
    }));
  });

  /** Opens the push dialog for `branch` (default: the current branch). */
  function openPush(force = false, branch?: string) {
    const name = branch ?? current?.name ?? info?.headBranch;
    if (name) pushing = { branch: name, force };
  }

  function push(o: PushOptions) {
    pushing = null;
    network(o.force ? "Force push" : "Push", () => api.pushTo(o));
  }

  function revealCommit(id: string) {
    tab = "history";
    historyFocus = { id };
  }

  /**
   * Selects a branch (null: none). From the sidebar its newest commit is revealed
   * in the History tab; History labels select their row themselves.
   */
  function selectBranch(name: string | null, reveal = true) {
    selectedBranch = name;
    const target = name ? branches.find((b) => b.name === name)?.target : null;
    if (reveal && target) revealCommit(target);
  }

  function remember(path: string) {
    recent = dedupe([path, ...recent]).slice(0, RECENT_MAX);
    localStorage.setItem(RECENT_KEY, JSON.stringify(recent));
  }

  /** Projects found by the first-boot scan, after the ones already listed. */
  function addProjects(paths: string[]) {
    recent = dedupe([...recent, ...paths]).slice(0, RECENT_MAX);
    localStorage.setItem(RECENT_KEY, JSON.stringify(recent));
  }

  function forget(path: string) {
    recent = recent.filter((p) => pathKey(p) !== pathKey(path));
    localStorage.setItem(RECENT_KEY, JSON.stringify(recent));
  }

  async function refresh() {
    try {
      // The history gets an "Uncommitted changes" row while the working tree is
      // dirty. Guess from the last status so the reads stay parallel, and ask
      // again only when that guess turned out wrong.
      const wasDirty = status.length > 0;
      const gen = viewGen;
      const [i, s, b, l, t, st, rl, at] = await Promise.all([
        api.repoInfo(),
        api.status(),
        api.branches(),
        api.log(undefined, wasDirty),
        api.listTags().catch(() => []),
        api.stashList().catch(() => []),
        api.listRemotes().catch(() => []),
        assetsApi.testState().catch(() => null),
      ]);
      // Another project was shown meanwhile: these answers are not for it.
      if (gen !== viewGen) return;
      const dirty = s.length > 0;
      info = i;
      status = s;
      branches = b;
      tags = t;
      stashes = st;
      remoteList = rl;
      assetTest = at;
      const log = dirty === wasDirty ? l : await api.log(undefined, dirty);
      if (gen !== viewGen) return;
      rows = log;
      assetReload++;
    } catch (e) {
      showError(errorText(e));
    }
  }

  /** Asks the host for the tab counts; tabs stay without a number when it cannot answer. */
  async function loadCounts() {
    countsAt = Date.now();
    const path = info?.path;
    if (!path) return;
    const ctx = await api.trackerContext().catch(() => null);
    if (ctx?.status !== "ok") {
      if (info?.path === path) {
        resetTrackerCounts(path);
        releaseCount = null;
      }
      return;
    }
    // An unfiltered open list sets the store's count itself.
    const one = (kind: TrackerKind) => listTracker(path, kind, "open").catch(() => setOpenCount(path, kind, null));
    const [, , releases] = await Promise.all([
      one("pull"),
      one("issue"),
      api.releaseList().then((l) => l.filter((r) => !r.draft).length, () => null),
    ]);
    if (info?.path === path) releaseCount = releases;
  }

  /** The host returns one page (50 items), so a full page means "at least". */
  function countLabel(n: number | null, page: number): number | string | undefined {
    return n === null ? undefined : n >= page ? `${page}+` : n;
  }

  /** Loads the project's account (header chip) and display name (sidebar). */
  async function loadProjectMeta() {
    const gen = viewGen;
    try {
      const [view, accounts, meta] = await Promise.all([
        api.projectSettings(),
        api.listAccounts(),
        api.projectMeta().catch(() => null),
      ]);
      if (gen !== viewGen) return;
      projectAccount = accounts.find((a) => a.id === view.settings.accountId) ?? null;
      remotes = view.remotes.map((r) => ({ ...r, icon: hostIcon(r.host, accounts) }));
      // .werk/project.toml wins; the local setting is the pre-.werk fallback.
      displayName = meta?.meta?.name ?? view.settings.displayName;
      projectIcon = meta?.iconPreview ?? null;
    } catch {
      if (gen !== viewGen) return;
      projectAccount = null;
      remotes = [];
    }
  }

  async function openPath(path: string, init = false) {
    // Already open in a tab: show that one.
    const open = openTabs.find((t) => pathKey(t.path) === pathKey(path));
    if (open && !init) return switchTo(open.path);
    error = null;
    park();
    const gen = ++viewGen;
    try {
      const fresh = init ? await api.initRepo(path) : await api.openRepo(path);
      if (gen !== viewGen) return;
      // The new tab goes right after the one that was shown.
      const at = activeTab ? openTabs.findIndex((t) => t.path === activeTab) + 1 : openTabs.length;
      clearProject();
      info = fresh;
      if (!openTabs.some((t) => pathKey(t.path) === pathKey(fresh.path)))
        openTabs.splice(at, 0, { path: fresh.path, name: fresh.name, icon: null });
      remember(info.path);
      tab = "home";
      resetTrackerCounts(info.path);
      releaseCount = null;
      loadCounts();
      await Promise.all([refresh(), loadProjectMeta()]);
    } catch (e) {
      showError(errorText(e));
    }
  }

  async function pickFolder(init = false) {
    const path = await open({ directory: true, title: init ? "Create repository in…" : "Open project" });
    if (typeof path === "string") await openPath(path, init);
  }

  /** Runs a sync operation with progress in the status bar; true when it worked. */
  async function network(label: string, op: () => Promise<string>): Promise<boolean> {
    busy = label;
    error = null;
    const run: Activity = { label, state: "running", started: Date.now() };
    activity = run;
    let done: Activity;
    try {
      const out = await op();
      done = { ...run, state: "done", ended: Date.now(), detail: out };
    } catch (e) {
      const msg = errorText(e);
      done = { ...run, state: "failed", ended: Date.now(), detail: msg };
      showError(msg, () => network(label, op));
    }
    activity = done;
    // The result stays a little longer when something went wrong.
    setTimeout(() => activity === done && (activity = null), done.state === "failed" ? 15_000 : 6_000);
    busy = null;
    await refresh();
    return done.state === "done";
  }

  /** Empties the project view (start screen); open tabs are not touched. */
  function clearProject() {
    info = null;
    problem = null;
    reveal = null;
    selectedBranch = null;
    activity = null;
    status = [];
    branches = [];
    rows = [];
    tags = [];
    stashes = [];
    remoteList = [];
    assetTest = null;
    pushing = null;
    historyFocus = null;
    projectAccount = null;
    remotes = [];
    displayName = null;
    projectIcon = null;
    resetTrackerCounts(null);
    releaseCount = null;
    tab = "home";
  }

  /** Settings (incl. git accounts) live in their own window. */
  function openSettings(section?: SettingsSection) {
    settingsApi.openSettings(section).catch((e) => showError(errorText(e)));
  }

  function openTracker(kind: TrackerKind, number: number | null) {
    trackerOpen = number;
    tab = kind === "pull" ? "pulls" : "issues";
  }

  function openRelease(id: string | null) {
    releaseOpen = id;
    tab = "releases";
  }

  async function projectCreated(path: string) {
    showNewProject = false;
    await openPath(path);
  }
</script>

{#if firstBoot}
  <FirstBoot {recent} onAdd={addProjects} onClose={closeFirstBoot} />
{/if}

{#if showNewProject}
  <NewProjectDialog onClose={() => (showNewProject = false)} onCreated={projectCreated} onAdded={remember} />
{/if}

{#snippet projectTabs()}
  <ProjectTabs
    tabs={openTabs}
    active={activeTab}
    onSelect={(p) => switchTo(p)}
    onClose={closeTab}
    onNew={info ? goHome : undefined}
  />
{/snippet}

{#if !info}
  <StartScreen
    tabs={openTabs.length ? projectTabs : undefined}
    {recent}
    {env}
    {error}
    onOpen={(p) => openPath(p)}
    onPick={() => pickFolder()}
    onRemove={forget}
    onSettings={() => openSettings()}
    onNewProject={() => (showNewProject = true)}
    onClone={() => cloneApi.openWindow().catch((e) => showError(errorText(e)))}
  />
{:else}
  <div class="shell">
    <TitleBar onHome={goHome} tabs={projectTabs} />
    <header use:dragRegion>
      <button class="back" onclick={goHome} title="Back to all projects" aria-label="Back to all projects">
        <Icon name="back" size={17} />
      </button>
      <button
        class="sidebar-toggle"
        onclick={toggleSidebar}
        onmouseenter={openPeek}
        onmouseleave={closePeekSoon}
        title={`${sidebarCollapsed ? "Show" : "Hide"} sidebar (${sidebarChord})`}
        aria-label={sidebarCollapsed ? "Show sidebar" : "Hide sidebar"}
        aria-expanded={!sidebarCollapsed}
        aria-controls="sidebar"
      >
        <Icon name="sidebar" size={17} />
      </button>
      <span class="divider"></span>
      <Tabs
        tabs={[
          { id: "home", label: "Home", icon: "home" },
          { id: "history", label: "History", icon: "history" },
          { id: "changes", label: "Changes", icon: "changes", count: changeCount },
          { id: "assets", label: "Assets", icon: "layers" },
          { id: "pulls", label: "Pull requests", icon: "pr", count: countLabel(openCount("pull"), TRACKER_PAGE) },
          { id: "issues", label: "Issues", icon: "issue", count: countLabel(openCount("issue"), TRACKER_PAGE) },
          { id: "releases", label: "Releases", icon: "release", count: countLabel(releaseCount, 30) },
          { id: "settings", label: "Project settings", icon: "sliders" },
        ]}
        active={tab}
        onSelect={(t) => ((tab = t), (trackerOpen = null), (releaseOpen = null), loadCounts())}
      />
      <span class="spacer"></span>
      <div class="sync btn-group" role="group" aria-label="Sync with remote">
        <button
          title="Fetch – download what changed on the remote, without touching your files"
          disabled={!!busy || !info.remotes.length}
          onclick={() => network("Fetch", api.fetch)}
        >
          <span class="ico" class:spin={busy === "Fetch"}><Icon name="fetch" size={15} /></span>
          Fetch
        </button>
        <button
          title={current?.behind ? `Pull ${current.behind} commit(s) into your branch` : "Pull – bring remote commits into your branch"}
          disabled={!!busy || !current?.upstream}
          onclick={() => network("Pull", () => api.pull())}
        >
          <span class="ico" class:bob-down={busy === "Pull"}><Icon name="pull" size={15} /></span>
          Pull
          {#if current?.behind}<span class="badge">{current.behind}</span>{/if}
        </button>
        <button
          title={current?.ahead ? `Push ${current.ahead} commit(s) to the remote` : "Push – upload your commits"}
          disabled={!!busy || !info.remotes.length || info.isUnborn || info.isDetached}
          onclick={() => openPush()}
        >
          <span class="ico" class:bob-up={busy === "Push" || busy === "Force push"}><Icon name="push" size={15} /></span>
          Push
          {#if current?.ahead}<span class="badge strong">{current.ahead}</span>{/if}
        </button>
      </div>
      <button class="icon-btn" title="Settings" aria-label="Settings" onclick={() => openSettings()}>
        <Icon name="settings" size={19} />
      </button>
    </header>

    {#if assetTest}
      <TestBanner test={assetTest} onEnded={refresh} onError={(m) => showError(m)} onOpen={() => (tab = "assets")} />
    {/if}

    <!-- A fresh view per project, so no page carries state over from another tab. -->
    {#key pathKey(info.path)}
    <div class="body">
      <div class="side-slot" class:collapsed={sidebarCollapsed}></div>
      <div
        class="side"
        id="sidebar"
        role="region"
        aria-label="Sidebar"
        class:collapsed={sidebarCollapsed}
        class:peek={sidebarCollapsed && sidebarPeek}
        inert={sidebarCollapsed && !sidebarPeek}
        onmouseenter={openPeek}
        onmouseleave={() => sidebarCollapsed && closePeekSoon()}
      >
      <Sidebar
        {info}
        {displayName}
        {projectIcon}
        {branches}
        {tags}
        {stashes}
        remotes={remoteList}
        remoteHosts={remotes}
        onChanged={refresh}
        onError={showError}
        onManagePrograms={() => openSettings("programs")}
        onReveal={revealCommit}
        selectedBranch={activeBranch}
        onSelectBranch={selectBranch}
        onPush={(b) => openPush(false, b)}
      />
      </div>
      <main>
        {#if tab === "home"}
          <HomeView {info} onManageAccounts={() => openSettings("accounts")} onOpenTracker={openTracker} onOpenRelease={openRelease} />
        {:else if tab === "changes"}
          <ChangesView {info} {status} {reveal} onChanged={refresh} onError={showError} />
        {:else if tab === "history"}
          <HistoryView
            {rows}
            {info}
            {status}
            {branches}
            {remotes}
            canPush={info.remotes.length > 0}
            focus={historyFocus}
            selectedBranch={activeBranch}
            onSelectBranch={(name) => selectBranch(name, false)}
            onOpenChanges={() => (tab = "changes")}
            onChanged={refresh}
            onError={showError}
          />
        {:else if tab === "assets"}
          <AssetsView {info} reload={assetReload} onChanged={refresh} />
        {:else if tab === "pulls"}
          <TrackerView kind="pull" {info} {branches} open={trackerOpen} onChanged={refresh} onManageAccounts={() => openSettings("accounts")} />
        {:else if tab === "releases"}
          <ReleasesView {info} {branches} open={releaseOpen} onManageAccounts={() => openSettings("accounts")} />
        {:else if tab === "issues"}
          <TrackerView kind="issue" {info} {branches} open={trackerOpen} onChanged={refresh} onManageAccounts={() => openSettings("accounts")} />
        {:else}
          <ProjectSettingsView
            {info}
            onSaved={loadProjectMeta}
            onManageAccounts={() => openSettings("accounts")}
          />
        {/if}
      </main>
    </div>
    {/key}

    <StatusBar {info} {current} account={projectAccount} {activity} onAccount={() => (tab = "settings")} />

    {#if pushing}
      <PushDialog
        {branches}
        remotes={remoteList}
        branch={pushing.branch}
        force={pushing.force}
        onPush={push}
        onClose={() => (pushing = null)}
      />
    {/if}

    {#if problem}
      <GitErrorDialog
        problem={{ ...problem.p, files: problemFiles }}
        actions={problemActions}
        onShowFile={showFile}
        onRevealFile={revealFile}
        onClose={() => (problem = null)}
      />
    {/if}

    {#if error}
      <div class="toast error" role="alert">
        <pre>{error}</pre>
        <button class="ghost" onclick={() => (error = null)}>×</button>
      </div>
    {/if}
  </div>
{/if}

<style>
  .shell {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 46px;
    flex: none;
    padding: 0 10px 0 8px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-2);
    user-select: none;
  }
  .back,
  .sidebar-toggle {
    width: 32px;
    height: 32px;
    display: grid;
    place-items: center;
    padding: 0;
    border-radius: 8px;
    background: var(--bg-3);
    border-color: #2e2e35;
    color: var(--text);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
    transition: background 0.12s, color 0.12s;
  }
  .back:hover:not(:disabled),
  .sidebar-toggle:hover:not(:disabled) {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
  }
  .divider {
    width: 1px;
    height: 22px;
    margin: 0 4px;
    background: var(--border);
  }
  .spacer {
    flex: 1;
    align-self: stretch;
  }
  .sync {
    margin-left: 4px;
  }
  .badge {
    min-width: 18px;
    padding: 0 5px;
    border-radius: 9px;
    font-size: 11px;
    line-height: 17px;
    text-align: center;
    font-weight: 700;
    background: var(--border);
    color: var(--text);
  }
  .badge.strong {
    background: var(--unpushed);
    color: #fff;
  }
  .spin {
    animation: spin 0.9s linear infinite;
  }
  .bob-down {
    animation: bob-down 0.9s ease-in-out infinite;
  }
  .bob-up {
    animation: bob-up 0.9s ease-in-out infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  @keyframes bob-down {
    50% {
      transform: translateY(2px);
    }
  }
  @keyframes bob-up {
    50% {
      transform: translateY(-2px);
    }
  }
  .icon-btn {
    width: 34px;
    height: 34px;
    display: grid;
    place-items: center;
    padding: 0;
    margin-left: 2px;
    border-color: transparent;
    border-radius: 8px;
    background: transparent;
    color: var(--text);
  }
  .icon-btn:hover:not(:disabled) {
    background: var(--bg-3);
    border-color: var(--border);
  }
  .icon-btn :global(svg) {
    transition: transform 0.3s ease;
  }
  .icon-btn:hover :global(svg) {
    transform: rotate(60deg);
  }
  .body {
    position: relative;
    flex: 1;
    min-height: 0;
    display: flex;
  }
  main {
    flex: 1;
    min-width: 0;
  }
  /* Holds the sidebar's room in the layout; shrinks to 0 when collapsed. */
  .side-slot {
    flex: none;
    width: 240px;
    transition: width 0.18s ease;
  }
  .side-slot.collapsed {
    width: 0;
  }
  /* The sidebar itself floats over the slot, so it can also slide in over the
     page (peek). Moved with `left`, not `transform`: a transform would become
     the containing block of its fixed-position menus and dialogs. */
  .side {
    position: absolute;
    top: 0;
    bottom: 0;
    left: 0;
    z-index: 20;
    display: flex;
    transition: left 0.18s ease, box-shadow 0.18s ease;
  }
  .side.collapsed {
    left: -260px;
  }
  .side.peek {
    left: 0;
    box-shadow: 8px 0 24px rgba(0, 0, 0, 0.45);
  }
  @media (prefers-reduced-motion: reduce) {
    .side-slot,
    .side {
      transition: none;
    }
  }
  .toast {
    position: fixed;
    right: 16px;
    bottom: 40px;
    max-width: 560px;
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    display: flex;
    gap: 8px;
    align-items: flex-start;
    box-shadow: 0 6px 24px rgba(0, 0, 0, 0.4);
  }
  .error {
    border-color: var(--deleted);
    color: #ffb4b0;
    margin-top: 12px;
  }
  .toast pre {
    margin: 0;
    white-space: pre-wrap;
    font-family: var(--mono);
    font-size: 12px;
    max-height: 240px;
    overflow: auto;
  }
</style>
