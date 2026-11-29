<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import {
    api,
    entryOf,
    errorText,
    type Account,
    type BranchInfo,
    type Environment,
    type GraphRow,
    type RepoInfo,
    type StatusEntry,
  } from "./lib/api";
  import ChangesView from "./lib/ChangesView.svelte";
  import { cloneApi, onOpenProject, onProjectCloned } from "./lib/cloneApi";
  import HistoryView from "./lib/HistoryView.svelte";
  import NewProjectDialog from "./lib/NewProjectDialog.svelte";
  import ProjectSettingsView from "./lib/ProjectSettingsView.svelte";
  import ProviderIcon from "./lib/ProviderIcon.svelte";
  import Sidebar from "./lib/Sidebar.svelte";
  import StartScreen from "./lib/StartScreen.svelte";
  import { onSettingsChanged, settingsApi, type SettingsSection } from "./lib/settingsApi";

  const RECENT_KEY = "werk.recentRepos";

  let env = $state<Environment | null>(null);
  let info = $state<RepoInfo | null>(null);
  let status = $state<StatusEntry[]>([]);
  let branches = $state<BranchInfo[]>([]);
  let rows = $state<GraphRow[]>([]);
  let tab = $state<"changes" | "history" | "settings">("changes");
  let showNewProject = $state(false);
  let projectAccount = $state<Account | null>(null);
  let displayName = $state<string | null>(null);
  let projectIcon = $state<string | null>(null);
  let busy = $state<string | null>(null);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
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
    const onFocus = () => info && refresh();
    window.addEventListener("focus", onFocus);
    // Accounts edited in the settings window change the header chip.
    const unSettings = onSettingsChanged((what) => what === "accounts" && info && loadProjectMeta());
    // From the clone window: list a finished clone, open it on request.
    const unCloned = onProjectCloned((path) => remember(path));
    const unOpen = onOpenProject((path) => openPath(path));
    return () => {
      window.removeEventListener("focus", onFocus);
      unSettings.then((f) => f());
      unCloned.then((f) => f());
      unOpen.then((f) => f());
    };
  });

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
      const [i, s, b, l] = await Promise.all([api.repoInfo(), api.status(), api.branches(), api.log()]);
      info = i;
      status = s;
      branches = b;
      rows = l;
    } catch (e) {
      showError(errorText(e));
    }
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
      // .werk/project.toml wins; the local setting is the pre-.werk fallback.
      displayName = meta?.meta?.name ?? view.settings.displayName;
      projectIcon = meta?.iconPreview ?? null;
    } catch {
      projectAccount = null;
    }
  }

  async function openPath(path: string, init = false) {
    error = null;
    try {
      info = init ? await api.initRepo(path) : await api.openRepo(path);
      remember(info.path);
      tab = "changes";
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
    try {
      await op();
      notice = `${label} finished`;
      setTimeout(() => (notice = null), 2500);
    } catch (e) {
      showError(errorText(e));
    } finally {
      busy = null;
      await refresh();
    }
  }

  function closeRepo() {
    info = null;
    status = [];
    branches = [];
    rows = [];
    projectAccount = null;
    displayName = null;
    projectIcon = null;
  }

  /** Settings (incl. git accounts) live in their own window. */
  function openSettings(section?: SettingsSection) {
    settingsApi.openSettings(section).catch((e) => showError(errorText(e)));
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
    <header>
      <button class="ghost" onclick={closeRepo} title="Close repository">←</button>
      <div class="tabs">
        <button class:active={tab === "history"} onclick={() => (tab = "history")}>History</button>
        <button class:active={tab === "changes"} onclick={() => (tab = "changes")}>
          Changes{#if changeCount}<span class="count">{changeCount}</span>{/if}
        </button>
        <button class:active={tab === "settings"} onclick={() => (tab = "settings")}>Project settings</button>
      </div>
      <span class="spacer"></span>
      <button class="ghost chip" title="Git account for this project" onclick={() => (tab = "settings")}>
        <ProviderIcon name={projectAccount ? entryOf(projectAccount).icons[0] : "git"} size={14} />
        {projectAccount ? projectAccount.label : "System git account"}
      </button>
      <span class="branch dim">
        {info.headBranch ?? "detached"}
        {#if current?.upstream}→ {current.upstream}{/if}
      </span>
      <button disabled={!!busy || !info.remotes.length} onclick={() => network("Fetch", api.fetch)}>
        {busy === "Fetch" ? "Fetching…" : "Fetch"}
      </button>
      <button disabled={!!busy || !current?.upstream} onclick={() => network("Pull", api.pull)}>
        {busy === "Pull" ? "Pulling…" : `Pull${current?.behind ? ` ↓${current.behind}` : ""}`}
      </button>
      <button disabled={!!busy || !info.remotes.length || info.isUnborn} onclick={() => network("Push", api.push)}>
        {busy === "Push" ? "Pushing…" : `Push${current?.ahead ? ` ↑${current.ahead}` : ""}`}
      </button>
      <button class="ghost" title="Refresh" onclick={refresh}>⟳</button>
      <button class="ghost" title="Settings" onclick={() => openSettings()}>⚙</button>
    </header>

    <div class="body">
      <Sidebar {info} {displayName} {projectIcon} {branches} onChanged={refresh} onError={showError} />
      <main>
        {#if tab === "changes"}
          <ChangesView {info} {status} onChanged={refresh} onError={showError} />
        {:else if tab === "history"}
          <HistoryView {rows} onError={showError} />
        {:else}
          <ProjectSettingsView
            {info}
            onSaved={loadProjectMeta}
            onManageAccounts={() => openSettings("accounts")}
          />
        {/if}
      </main>
    </div>

    {#if error}
      <div class="toast error" role="alert">
        <pre>{error}</pre>
        <button class="ghost" onclick={() => (error = null)}>×</button>
      </div>
    {:else if notice}
      <div class="toast">{notice}</div>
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
    padding: 6px 10px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-2);
  }
  .tabs {
    display: flex;
    gap: 2px;
    margin-left: 8px;
  }
  .tabs button {
    background: transparent;
    border-color: transparent;
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .tabs button.active {
    background: var(--bg-3);
    border-color: var(--border);
  }
  .count {
    background: var(--accent);
    color: var(--accent-fg);
    font-weight: 600;
    border-radius: 8px;
    padding: 0 6px;
    font-size: 11px;
  }
  .spacer {
    flex: 1;
  }
  .branch {
    margin-right: 8px;
  }
  .chip {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    border: 1px solid var(--border);
    border-radius: 12px;
    padding: 2px 10px;
    color: var(--text-dim);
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
    bottom: 16px;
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
