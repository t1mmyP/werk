<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import {
    api,
    errorText,
    hostIcon,
    type Account,
    type BranchInfo,
    type Environment,
    type GraphRow,
    type RemoteHost,
    type RepoInfo,
    type StatusEntry,
    type TrackerKind,
  } from "./lib/api";
  import ChangesView from "./lib/ChangesView.svelte";
  import { cloneApi, onOpenProject, onProjectCloned } from "./lib/cloneApi";
  import HistoryView from "./lib/HistoryView.svelte";
  import HomeView from "./lib/HomeView.svelte";
  import NewProjectDialog from "./lib/NewProjectDialog.svelte";
  import ProjectSettingsView from "./lib/ProjectSettingsView.svelte";
  import Icon from "./lib/Icon.svelte";
  import Sidebar from "./lib/Sidebar.svelte";
  import StartScreen from "./lib/StartScreen.svelte";
  import StatusBar, { type Activity } from "./lib/StatusBar.svelte";
  import Tabs from "./lib/Tabs.svelte";
  import TrackerView from "./lib/TrackerView.svelte";
  import { listTracker, resetTrackerCounts, setOpenCount, tracker, TRACKER_PAGE } from "./lib/trackerStore.svelte";
  import ReleasesView from "./lib/ReleasesView.svelte";
  import TitleBar from "./lib/TitleBar.svelte";
  import { dragRegion } from "./lib/window";
  import { onSettingsChanged, settingsApi, type SettingsSection } from "./lib/settingsApi";

  const RECENT_KEY = "werk.recentRepos";

  let env = $state<Environment | null>(null);
  let info = $state<RepoInfo | null>(null);
  let status = $state<StatusEntry[]>([]);
  let branches = $state<BranchInfo[]>([]);
  let rows = $state<GraphRow[]>([]);
  /** The project's remotes with their host icon (history labels and header). */
  let remotes = $state<RemoteHost[]>([]);
  let tab = $state<"home" | "changes" | "history" | "pulls" | "issues" | "releases" | "settings">("home");
  /** Item to show when the Pull requests / Issues tab opens (-1: new item form). */
  let trackerOpen = $state<number | null>(null);
  /** Release to show when the Releases tab opens (NEW_RELEASE: new release form). */
  let releaseOpen = $state<string | null>(null);
  let showNewProject = $state(false);
  let projectAccount = $state<Account | null>(null);
  let displayName = $state<string | null>(null);
  let projectIcon = $state<string | null>(null);
  let busy = $state<string | null>(null);
  let error = $state<string | null>(null);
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
      if (e.key === "F5") {
        e.preventDefault();
        if (info) refresh();
      } else if (e.code === "KeyO" && !e.shiftKey && info && isCtrlAltChord(e)) {
        // Ctrl+Alt+O (Cmd+Alt+O on macOS) opens the project folder in Explorer / Finder.
        e.preventDefault();
        api.showProjectFolder().catch((err) => showError(errorText(err)));
      } else if (e.code === "KeyT" && !e.shiftKey && info && isCtrlAltChord(e)) {
        // Ctrl+Alt+T (Cmd+Alt+T on macOS) opens a terminal in the project folder.
        e.preventDefault();
        api.showProjectTerminal().catch((err) => showError(errorText(err)));
      }
    };
    window.addEventListener("keydown", onKey, true);
    // Accounts edited in the settings window change the header chip.
    const unSettings = onSettingsChanged((what) => what === "accounts" && info && loadProjectMeta());
    // From the clone window: list a finished clone, open it on request.
    const unCloned = onProjectCloned((path) => remember(path));
    const unOpen = onOpenProject((path) => openPath(path));
    return () => {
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

  function showError(msg: string) {
    error = msg;
  }

  function remember(path: string) {
    recent = dedupe([path, ...recent]).slice(0, 30);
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
      const [i, s, b, l] = await Promise.all([api.repoInfo(), api.status(), api.branches(), api.log(undefined, wasDirty)]);
      const dirty = s.length > 0;
      info = i;
      status = s;
      branches = b;
      rows = dirty === wasDirty ? l : await api.log(undefined, dirty);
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
    try {
      const [view, accounts, meta] = await Promise.all([
        api.projectSettings(),
        api.listAccounts(),
        api.projectMeta().catch(() => null),
      ]);
      projectAccount = accounts.find((a) => a.id === view.settings.accountId) ?? null;
      remotes = view.remotes.map((r) => ({ ...r, icon: hostIcon(r.host, accounts) }));
      // .werk/project.toml wins; the local setting is the pre-.werk fallback.
      displayName = meta?.meta?.name ?? view.settings.displayName;
      projectIcon = meta?.iconPreview ?? null;
    } catch {
      projectAccount = null;
      remotes = [];
    }
  }

  async function openPath(path: string, init = false) {
    error = null;
    try {
      info = init ? await api.initRepo(path) : await api.openRepo(path);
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

  async function network(label: string, op: () => Promise<string>) {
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
      showError(msg);
    }
    activity = done;
    // The result stays a little longer when something went wrong.
    setTimeout(() => activity === done && (activity = null), done.state === "failed" ? 15_000 : 6_000);
    busy = null;
    await refresh();
  }

  function closeRepo() {
    info = null;
    activity = null;
    status = [];
    branches = [];
    rows = [];
    projectAccount = null;
    remotes = [];
    displayName = null;
    projectIcon = null;
    resetTrackerCounts(null);
    releaseCount = null;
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

{#if showNewProject}
  <NewProjectDialog onClose={() => (showNewProject = false)} onCreated={projectCreated} onAdded={remember} />
{/if}

{#if !info}
  <StartScreen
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
    <TitleBar project={displayName || info.name} onHome={closeRepo} />
    <header use:dragRegion>
      <button class="back" onclick={closeRepo} title="Back to all projects" aria-label="Back to all projects">
        <Icon name="back" size={17} />
      </button>
      <span class="divider"></span>
      <Tabs
        tabs={[
          { id: "home", label: "Home", icon: "home" },
          { id: "history", label: "History", icon: "history" },
          { id: "changes", label: "Changes", icon: "changes", count: changeCount },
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
          onclick={() => network("Pull", api.pull)}
        >
          <span class="ico" class:bob-down={busy === "Pull"}><Icon name="pull" size={15} /></span>
          Pull
          {#if current?.behind}<span class="badge">{current.behind}</span>{/if}
        </button>
        <button
          title={current?.ahead ? `Push ${current.ahead} commit(s) to the remote` : "Push – upload your commits"}
          disabled={!!busy || !info.remotes.length || info.isUnborn}
          onclick={() => network("Push", api.push)}
        >
          <span class="ico" class:bob-up={busy === "Push"}><Icon name="push" size={15} /></span>
          Push
          {#if current?.ahead}<span class="badge strong">{current.ahead}</span>{/if}
        </button>
      </div>
      <button class="icon-btn" title="Settings" aria-label="Settings" onclick={() => openSettings()}>
        <Icon name="settings" size={19} />
      </button>
    </header>

    <div class="body">
      <Sidebar
        {info}
        {displayName}
        {projectIcon}
        {branches}
        onChanged={refresh}
        onError={showError}
        onManagePrograms={() => openSettings("programs")}
      />
      <main>
        {#if tab === "home"}
          <HomeView {info} onManageAccounts={() => openSettings("accounts")} onOpenTracker={openTracker} onOpenRelease={openRelease} />
        {:else if tab === "changes"}
          <ChangesView {info} {status} onChanged={refresh} onError={showError} />
        {:else if tab === "history"}
          <HistoryView
            {rows}
            {info}
            {status}
            {branches}
            {remotes}
            canPush={info.remotes.length > 0}
            onOpenChanges={() => (tab = "changes")}
            onChanged={refresh}
            onError={showError}
          />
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

    <StatusBar {info} {current} account={projectAccount} {activity} onAccount={() => (tab = "settings")} />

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
  .back {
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
  .back:hover:not(:disabled) {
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
    flex: 1;
    min-height: 0;
    display: flex;
  }
  main {
    flex: 1;
    min-width: 0;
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
