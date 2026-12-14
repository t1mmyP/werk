<script lang="ts">
  import "@fontsource/bitcount-single/latin-500.css";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { onMount, type Snippet } from "svelte";
  import { api, engineLabel, entryOf, errorText, hostIcon, type EngineKind, type Environment, type ProjectOverview } from "./api";
  import Dialog from "./Dialog.svelte";
  import EngineIcon from "./EngineIcon.svelte";
  import FilterDropdown, { type FilterOption } from "./FilterDropdown.svelte";
  import Icon from "./Icon.svelte";
  import ProjectIcon from "./ProjectIcon.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import RemoteRepos from "./RemoteRepos.svelte";
  import Tabs from "./Tabs.svelte";
  import UpdateBanner from "./UpdateBanner.svelte";
  import TitleBar from "./TitleBar.svelte";

  let {
    recent,
    env,
    error,
    onOpen,
    onPick,
    onRemove,
    onSettings,
    onNewProject,
    onClone,
    tabs,
  }: {
    recent: string[];
    env: Environment | null;
    error: string | null;
    onOpen: (path: string) => void;
    onPick: () => void;
    onRemove: (path: string) => void;
    /** Optional: shown in the footer when set. */
    onSettings?: () => void;
    onNewProject?: () => void;
    onClone?: () => void;
    /** Open project tabs for the title bar (projects still open behind the start screen). */
    tabs?: Snippet;
  } = $props();

  let view = $state<"local" | "remote">("local");

  let overviews = $state<Record<string, ProjectOverview>>({});
  let query = $state("");
  let menuFor = $state<string | null>(null);
  let busyPath = $state<string | null>(null);
  let localError = $state<string | null>(null);

  // Also picks up projects added while the screen is open (e.g. a finished clone).
  const requested = new Set<string>();
  $effect(() => {
    for (const path of recent) {
      if (requested.has(path)) continue;
      requested.add(path);
      load(path);
    }
  });

  onMount(() => {
    const close = () => (menuFor = null);
    window.addEventListener("click", close);
    return () => window.removeEventListener("click", close);
  });

  async function load(path: string) {
    try {
      overviews[path] = await api.projectOverview(path);
    } catch (e) {
      localError = errorText(e);
    }
  }

  const title = (path: string) => overviews[path]?.name || overviews[path]?.folderName || path.split(/[\\/]/).pop()!;

  const originText = (o: ProjectOverview | undefined) =>
    o?.origin ? (o.origin.host && o.origin.repo ? `${o.origin.host}/${o.origin.repo}` : o.origin.url) : "";

  /** Key of a project's GitLab group, e.g. `gitlab.com/studio/clients`. */
  const hostKey = (o: ProjectOverview | undefined) => (o?.hostGroup ? `${o.hostGroup.host}/${o.hostGroup.path}` : null);

  // ---- filters ---------------------------------------------------------------
  // Group ("c:<name>" for own groups, "h:<host>/<path>" for GitLab groups),
  // werk. account (id, or "none") and program (engine kind, or "none").
  type Filters = { group: string | null; account: string | null; engine: string | null };
  const FILTERS_KEY = "werk.startFilters";
  let filters = $state<Filters>(readFilters());
  function readFilters(): Filters {
    try {
      const f = JSON.parse(localStorage.getItem(FILTERS_KEY) ?? "{}");
      return { group: f.group ?? null, account: f.account ?? null, engine: f.engine ?? null };
    } catch {
      return { group: null, account: null, engine: null };
    }
  }
  function setFilter(key: keyof Filters, value: string | null) {
    filters = { ...filters, [key]: value };
    try {
      localStorage.setItem(FILTERS_KEY, JSON.stringify(filters));
    } catch {
      /* not remembered */
    }
  }

  const loaded = $derived(recent.map((p) => overviews[p]).filter((o): o is ProjectOverview => !!o));

  function countBy(keyOf: (o: ProjectOverview) => string | null) {
    const counts = new Map<string, { o: ProjectOverview; count: number }>();
    for (const o of loaded) {
      const k = keyOf(o);
      if (!k) continue;
      const c = counts.get(k);
      if (c) c.count++;
      else counts.set(k, { o, count: 1 });
    }
    return counts;
  }

  /** Names of the user's own groups, for the "Move to group" menu. */
  const customGroups = $derived(
    [...new Set(loaded.map((o) => o.group).filter((g): g is string => !!g))].sort((a, b) => a.localeCompare(b)),
  );

  // Own groups first; GitLab groups only once at least two projects share them.
  const groupOptions = $derived.by((): FilterOption[] => {
    const own = [...countBy((o) => o.group).entries()]
      .map(([name, { count }]) => ({ value: `c:${name}`, label: name, count }))
      .sort((a, b) => a.label.localeCompare(b.label));
    const hosted = [...countBy(hostKey).entries()]
      .filter(([, { count }]) => count >= 2)
      .map(([k, { o, count }]) => ({
        value: `h:${k}`,
        label: o.hostGroup!.path.split("/").pop()!,
        detail: k,
        count,
      }))
      .sort((a, b) => a.label.localeCompare(b.label) || a.value.localeCompare(b.value));
    return [...own, ...hosted];
  });

  const accountOptions = $derived.by((): FilterOption[] => {
    const list = [...countBy((o) => (o.missing ? null : (o.account?.id ?? "none"))).entries()].map(([id, { o, count }]) => ({
      value: id,
      label: id === "none" ? "No werk. account" : o.account!.label,
      detail: id === "none" ? null : `${o.account!.username}@${o.account!.host}`,
      count,
    }));
    return list.sort((a, b) => Number(a.value === "none") - Number(b.value === "none") || a.label.localeCompare(b.label));
  });

  const engineOptions = $derived.by((): FilterOption[] => {
    const list = [...countBy((o) => (o.missing ? null : (o.engine?.kind ?? "none"))).entries()].map(([kind, { o, count }]) => ({
      value: kind,
      label: kind === "none" ? "No program" : (engineLabel(o.engine) ?? kind),
      count,
    }));
    return list.sort((a, b) => Number(a.value === "none") - Number(b.value === "none") || a.label.localeCompare(b.label));
  });

  // A remembered value that no longer exists (renamed group, removed account) filters nothing.
  const active = $derived({
    group: groupOptions.some((o) => o.value === filters.group) ? filters.group : null,
    account: accountOptions.some((o) => o.value === filters.account) ? filters.account : null,
    engine: engineOptions.some((o) => o.value === filters.engine) ? filters.engine : null,
  });
  const filtering = $derived(!!(active.group || active.account || active.engine));

  function passes(o: ProjectOverview | undefined): boolean {
    const { group, account, engine } = active;
    if (!group && !account && !engine) return true;
    if (!o) return false;
    if (group && !(group.startsWith("c:") ? o.group === group.slice(2) : hostKey(o) === group.slice(2))) return false;
    if (account && (o.account?.id ?? "none") !== account) return false;
    if (engine && (o.engine?.kind ?? "none") !== engine) return false;
    return true;
  }

  const shown = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return recent.filter((p) => {
      const o = overviews[p];
      if (!passes(o)) return false;
      if (!q) return true;
      return [
        title(p),
        p,
        engineLabel(o?.engine ?? null) ?? "",
        originText(o),
        o?.account?.label ?? "",
        o?.account?.username ?? "",
        o?.gitUser?.name ?? "",
        o?.group ?? "",
        o?.hostGroup?.path ?? "",
      ].some((s) => s.toLowerCase().includes(q));
    });
  });

  function clearFilters() {
    query = "";
    filters = { group: null, account: null, engine: null };
    try {
      localStorage.removeItem(FILTERS_KEY);
    } catch {
      /* nothing stored */
    }
  }

  // Favorites first, then the other active projects, archived ones last
  // (each in the order they were last opened).
  const sections = $derived.by(() => {
    const favorites: string[] = [];
    const rest: string[] = [];
    const archived: string[] = [];
    for (const p of shown) {
      const o = overviews[p];
      if (o?.archived) archived.push(p);
      else if (o?.favorite) favorites.push(p);
      else rest.push(p);
    }
    return { favorites, active: rest, archived };
  });

  // ---- own groups ------------------------------------------------------------

  async function setGroup(path: string, group: string | null) {
    localError = null;
    try {
      await api.setProjectGroup(path, group);
      const o = overviews[path];
      if (o) overviews[path] = { ...o, group };
    } catch (e) {
      localError = errorText(e);
    }
  }

  async function renameGroup(from: string, to: string | null) {
    localError = null;
    try {
      await api.renameProjectGroup(from, to);
      for (const [path, o] of Object.entries(overviews)) {
        if (o.group === from) overviews[path] = { ...o, group: to };
      }
      if (filters.group === `c:${from}`) setFilter("group", to ? `c:${to}` : null);
    } catch (e) {
      localError = errorText(e);
    }
  }

  /** Asks for a group name: a new group for `path`, or a new name for `rename`. */
  let groupDialog = $state<{ path?: string; rename?: string; name: string } | null>(null);

  function submitGroupDialog() {
    const d = groupDialog;
    const name = d?.name.trim();
    if (!d || !name) return;
    groupDialog = null;
    if (d.rename) renameGroup(d.rename, name);
    else if (d.path) setGroup(d.path, name);
  }

  const ARCHIVE_OPEN_KEY = "werk.startArchivedOpen";
  let archivedOpen = $state(readFlag(ARCHIVE_OPEN_KEY));
  function readFlag(key: string): boolean {
    try {
      return localStorage.getItem(key) === "1";
    } catch {
      return false;
    }
  }
  function toggleArchived() {
    archivedOpen = !archivedOpen;
    try {
      localStorage.setItem(ARCHIVE_OPEN_KEY, archivedOpen ? "1" : "0");
    } catch {
      /* not remembered */
    }
  }

  async function setFlags(path: string, flags: { favorite?: boolean; archived?: boolean }) {
    localError = null;
    try {
      await api.setProjectFlags(path, flags);
      const o = overviews[path];
      if (o) overviews[path] = { ...o, ...flags };
    } catch (e) {
      localError = errorText(e);
    }
  }

  const CHANNEL_LABEL = { stable: "Stable", nightly: "Nightly", dev: "DEV" } as const;
  const CHANNEL_TITLE = {
    stable: "Stable release build",
    nightly: "Nightly build: newest changes, may be unstable",
    dev: "Development build (debug)",
  } as const;

  async function setup(path: string) {
    busyPath = path;
    localError = null;
    try {
      overviews[path] = await api.setupProject(path);
    } catch (e) {
      localError = errorText(e);
    } finally {
      busyPath = null;
    }
  }

  function openMenu(e: MouseEvent, path: string) {
    e.preventDefault();
    e.stopPropagation();
    menuFor = menuFor === path ? null : path;
  }

  function activate(path: string) {
    if (!overviews[path]?.missing) onOpen(path);
  }
</script>

{#snippet projectRow(path: string)}
  {@const o = overviews[path]}
  {@const engine = engineLabel(o?.engine ?? null)}
  <div
    class="row item"
    class:missing={o?.missing}
    class:archived={o?.archived}
    role="button"
    tabindex="0"
    title={path}
    onclick={() => activate(path)}
    onkeydown={(e) => e.key === "Enter" && activate(path)}
    oncontextmenu={(e) => openMenu(e, path)}
  >
    <ProjectIcon src={o?.icon ?? null} name={title(path)} colorKey={path} size={28} />
    <div class="namecol">
      <div class="name">
        <span class="title">{title(path)}</span>
        {#if o?.missing}
          <span class="warn tag">Folder not found</span>
        {:else if o?.error}
          <span class="warn tag" title={o.error}>project.toml invalid</span>
        {:else if o?.detectedVersion}
          <span class="warn tag">On {o.detectedVersion}</span>
          <button
            class="pill"
            disabled={busyPath === path}
            onclick={(e) => {
              e.stopPropagation();
              setup(path);
            }}>Update</button
          >
        {/if}
      </div>
      <div class="path dim">{path}</div>
    </div>
    <div class="cell">
      {#if engine && o?.engine}
        <span class="engine"><EngineIcon kind={o.engine.kind} size={13} />{engine}</span>
      {:else if o}
        <span class="dim">—</span>
      {/if}
    </div>
    <div class="cell mono dim branch">{o?.branch ?? (o ? "—" : "")}</div>
    <div class="cell">
      {#if !o}
        <span class="dim">…</span>
      {:else if o.origin}
        <span class="with-icon" title="{o.origin.name}: {o.origin.url}">
          <ProviderIcon name={o.account ? entryOf(o.account).icons[0] : hostIcon(o.origin.host)} size={13} />
          <span class="ellipsis">{originText(o)}</span>
        </span>
      {:else if !o.missing}
        <span class="dim">No remote</span>
      {/if}
    </div>
    <div class="cell">
      {#if o?.account}
        <span class="with-icon" title="werk. account: {o.account.username}@{o.account.host}">
          <ProviderIcon name={entryOf(o.account).icons[0]} size={13} />
          <span class="ellipsis">{o.account.label}</span>
        </span>
      {:else if o?.gitUser}
        <span
          class="with-icon dim"
          title="No werk. account assigned. Git commits as {o.gitUser.name ?? '?'}{o.gitUser.email ? ` <${o.gitUser.email}>` : ''}"
        >
          <ProviderIcon name="git" size={13} />
          <span class="ellipsis">{o.gitUser.name ?? o.gitUser.email}</span>
        </span>
      {:else if o && !o.missing}
        <span class="dim">—</span>
      {/if}
    </div>
    <div class="cell actions">
      {#if o && !o.archived}
        <button
          class="ghost star"
          class:on={o.favorite}
          title={o.favorite ? "Remove from favorites" : "Add to favorites"}
          aria-label={o.favorite ? "Remove from favorites" : "Add to favorites"}
          aria-pressed={o.favorite}
          onclick={(e) => {
            e.stopPropagation();
            setFlags(path, { favorite: !o.favorite });
          }}><Icon name="star" size={14} /></button
        >
      {/if}
      <button class="ghost more" title="More" onclick={(e) => openMenu(e, path)}>⋯</button>
      {#if menuFor === path}
        <div class="menu" role="menu">
          {#if o && !o.archived}
            <button class="ghost" onclick={(e) => { e.stopPropagation(); menuFor = null; setFlags(path, { favorite: !o.favorite }); }}>
              {o.favorite ? "Remove from favorites" : "Add to favorites"}
            </button>
          {/if}
          {#if o}
            <button class="ghost" onclick={(e) => { e.stopPropagation(); menuFor = null; setFlags(path, { archived: !o.archived }); }}>
              {o.archived ? "Unarchive" : "Archive"}
            </button>
          {/if}
          {#if o && !o.archived}
            <div class="menu-sep"></div>
            <div class="menu-label dim">Move to group</div>
            {#each customGroups.filter((g) => g !== o.group) as g (g)}
              <button class="ghost with-icon" onclick={(e) => { e.stopPropagation(); menuFor = null; setGroup(path, g); }}>
                <Icon name="folder" size={13} /><span class="ellipsis">{g}</span>
              </button>
            {/each}
            <button class="ghost with-icon" onclick={(e) => { e.stopPropagation(); menuFor = null; groupDialog = { path, name: "" }; }}>
              <Icon name="plus" size={13} />New group…
            </button>
            {#if o.group}
              <button class="ghost" onclick={(e) => { e.stopPropagation(); menuFor = null; setGroup(path, null); }}>
                Remove from "{o.group}"
              </button>
            {/if}
            <div class="menu-sep"></div>
          {/if}
          {#if !o?.missing}
            <button class="ghost" onclick={(e) => { e.stopPropagation(); menuFor = null; revealItemInDir(path); }}>
              Show in file manager
            </button>
            <button class="ghost" onclick={(e) => { e.stopPropagation(); menuFor = null; setup(path); }}>
              {o?.configured ? "Refresh engine info" : "Set up werk. project"}
            </button>
          {/if}
          <button class="ghost" onclick={(e) => { e.stopPropagation(); menuFor = null; onRemove(path); }}>
            Remove from list
          </button>
        </div>
      {/if}
    </div>
  </div>
{/snippet}

<div class="start">
  <TitleBar tagline="Version management for interactive projects" {tabs}>
    {#snippet actions()}
      <div class="btn-group" role="group" aria-label="Add a project">
        {#if onClone}
          <button onclick={onClone} title="Clone a repository from GitHub, GitLab, …">
            <span class="ico"><Icon name="clone" size={15} /></span>Clone
          </button>
        {/if}
        {#if onNewProject}
          <button onclick={onNewProject} title="Create a new project from a template">
            <span class="ico"><Icon name="plus" size={15} /></span>New project
          </button>
        {/if}
        <button class="primary" onclick={onPick} title="Open a project folder on this computer">
          <span class="ico"><Icon name="open" size={15} /></span>Open project
        </button>
      </div>
      {#if onSettings}
        <button class="icon-btn" title="Settings" aria-label="Settings" onclick={onSettings}>
          <Icon name="settings" size={19} />
        </button>
      {/if}
    {/snippet}
  </TitleBar>

  <main>
    <UpdateBanner style="margin: 14px 22px" />
    <div class="toolbar">
      <Tabs
        tabs={[
          { id: "local", label: "Projects", icon: "folder", count: recent.length },
          { id: "remote", label: "From accounts", icon: "cloud" },
        ]}
        active={view}
        onSelect={(v) => (view = v)}
      />
      {#if view === "local" && recent.length > 1}
        <div class="filters" role="group" aria-label="Filter projects">
          {#if groupOptions.length}
            <FilterDropdown
              label="Group"
              icon="folder"
              allLabel="All groups"
              options={groupOptions}
              value={active.group}
              onChange={(v) => setFilter("group", v)}
            >
              {#snippet optionIcon(o)}
                {#if o.value.startsWith("h:")}
                  <ProviderIcon name="gitlab" size={13} />
                {:else}
                  <Icon name="folder" size={13} />
                {/if}
              {/snippet}
              {#snippet optionActions(o, close)}
                {#if o.value.startsWith("c:")}
                  <button
                    class="ghost mini"
                    title="Rename group"
                    aria-label="Rename group {o.label}"
                    onclick={() => {
                      close();
                      groupDialog = { rename: o.label, name: o.label };
                    }}><Icon name="edit" size={12} /></button
                  >
                  <button
                    class="ghost mini"
                    title="Ungroup projects"
                    aria-label="Ungroup projects of {o.label}"
                    onclick={() => {
                      close();
                      renameGroup(o.label, null);
                    }}><Icon name="trash" size={12} /></button
                  >
                {/if}
              {/snippet}
            </FilterDropdown>
          {/if}
          {#if accountOptions.length > 1}
            <FilterDropdown
              label="Account"
              icon="users"
              allLabel="All accounts"
              options={accountOptions}
              value={active.account}
              onChange={(v) => setFilter("account", v)}
            >
              {#snippet optionIcon(o)}
                {@const a = loaded.find((p) => p.account?.id === o.value)?.account}
                <ProviderIcon name={a ? entryOf(a).icons[0] : "git"} size={13} />
              {/snippet}
            </FilterDropdown>
          {/if}
          {#if engineOptions.length > 1}
            <FilterDropdown
              label="Program"
              icon="code"
              allLabel="All programs"
              options={engineOptions}
              value={active.engine}
              onChange={(v) => setFilter("engine", v)}
            >
              {#snippet optionIcon(o)}
                {#if o.value === "none"}
                  <Icon name="file" size={13} />
                {:else}
                  <EngineIcon kind={o.value as EngineKind} size={13} />
                {/if}
              {/snippet}
            </FilterDropdown>
          {/if}
          {#if filtering}
            <button class="ghost link" onclick={clearFilters}>Clear</button>
          {/if}
        </div>
      {/if}
      <span class="spacer"></span>
      {#if view === "remote" || recent.length > 4}
        <input
          class="search"
          type="search"
          placeholder={view === "remote" ? "Filter repositories…" : "Filter projects…"}
          bind:value={query}
        />
      {/if}
    </div>

    {#if view === "remote"}
      <RemoteRepos {query} />
    {:else if recent.length}

      <div class="list">
        <div class="row head dim" aria-hidden="true">
          <span></span>
          <span>Name</span>
          <span>Engine</span>
          <span>Branch</span>
          <span>Origin</span>
          <span>Account</span>
          <span></span>
        </div>
        {#if sections.favorites.length}
          <div class="section dim"><Icon name="star" size={11} />Favorites</div>
          {#each sections.favorites as path (path)}
            {@render projectRow(path)}
          {/each}
        {/if}
        {#if sections.active.length && (sections.favorites.length || sections.archived.length)}
          <div class="section dim">Active</div>
        {/if}
        {#each sections.active as path (path)}
          {@render projectRow(path)}
        {/each}
        {#if sections.archived.length}
          <button class="section toggle dim" aria-expanded={archivedOpen} onclick={toggleArchived}>
            <span class="chev" class:open={archivedOpen}><Icon name="chevron" size={12} /></span>
            <Icon name="archive" size={11} />Archived
            <span class="count">{sections.archived.length}</span>
          </button>
          {#if archivedOpen}
            {#each sections.archived as path (path)}
              {@render projectRow(path)}
            {/each}
          {/if}
        {/if}
        {#if !shown.length}
          <p class="dim nomatch">
            {query.trim() ? `No project matches "${query.trim()}"` : "No project matches the filters"}.
            <button class="link" onclick={clearFilters}>Clear filters</button>
          </p>
        {/if}
      </div>
    {:else}
      <div class="empty">
        <h2>No projects yet</h2>
        <p class="dim">Open an existing project, clone one or create a new one to get started.</p>
        <div class="empty-actions">
          <div class="btn-group" role="group" aria-label="Add a project">
            {#if onClone}
              <button onclick={onClone} title="Clone a repository from GitHub, GitLab, …">
                <span class="ico"><Icon name="clone" size={15} /></span>Clone
              </button>
            {/if}
            {#if onNewProject}
              <button onclick={onNewProject} title="Create a new project from a template">
                <span class="ico"><Icon name="plus" size={15} /></span>New project
              </button>
            {/if}
            <button class="primary" onclick={onPick} title="Open a project folder on this computer">
              <span class="ico"><Icon name="open" size={15} /></span>Open project
            </button>
          </div>
        </div>
      </div>
    {/if}

    {#if error || localError}<div class="error">{error ?? localError}</div>{/if}
  </main>

  {#if groupDialog}
    {@const d = groupDialog}
    {@const taken = !d.rename || d.name.trim() !== d.rename ? customGroups.includes(d.name.trim()) : false}
    <Dialog
      title={d.rename ? `Rename group "${d.rename}"` : "New group"}
      icon="folder"
      submitLabel={d.rename ? "Rename" : "Create and move"}
      width={400}
      canSubmit={!!d.name.trim() && (!d.rename || d.name.trim() !== d.rename)}
      onSubmit={submitGroupDialog}
      onClose={() => (groupDialog = null)}
    >
      <label class="field">
        <span class="dim">Group name</span>
        <input type="text" bind:value={d.name} placeholder="e.g. Client work" maxlength="80" />
      </label>
      {#if taken}
        <p class="dim hint">
          {d.rename ? "A group with this name exists; the projects are merged into it." : "This group exists; the project is added to it."}
        </p>
      {/if}
    </Dialog>
  {/if}

  <footer class="dim">
    <span>
      {#if env}
        {env.gitVersion ?? "⚠ git not found on PATH — install git to commit and sync"}
        {#if env.gitVersion}· {env.lfsVersion ? "Git LFS available" : "Git LFS not installed"}{/if}
      {/if}
    </span>
    <span class="spacer"></span>
    {#if env}
      <span class="version">werk. {env.appVersion}</span>
      <span class="channel {env.channel}" title={CHANNEL_TITLE[env.channel]}>{CHANNEL_LABEL[env.channel]}</span>
    {/if}
  </footer>
</div>

<style>
  .start {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  .icon-btn {
    width: 34px;
    height: 34px;
    display: grid;
    place-items: center;
    padding: 0;
    margin-left: 4px;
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
  .spacer {
    flex: 1;
  }
  main {
    flex: 1;
    min-height: 0;
    overflow: auto;
    width: 100%;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 12px;
    height: 46px;
    padding: 0 24px 0 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-2);
  }
  h2 {
    margin: 0;
    font-size: 15px;
  }
  .search {
    width: 260px;
  }
  .row {
    display: grid;
    grid-template-columns:
      28px minmax(0, 2.2fr) minmax(110px, 0.8fr) minmax(80px, 0.6fr) minmax(140px, 1.2fr)
      minmax(110px, 0.9fr) 56px;
    gap: 16px;
    align-items: center;
    padding: 6px 24px;
  }
  .row.head {
    position: sticky;
    top: 0;
    z-index: 2;
    padding-top: 14px;
    padding-bottom: 5px;
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
  }
  .item {
    position: relative;
    cursor: pointer;
    border-bottom: 1px solid color-mix(in srgb, var(--border) 50%, transparent);
  }
  .item:hover,
  .item:focus-visible {
    background: var(--accent-soft);
    outline: none;
  }
  .item:focus-visible {
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .item.missing {
    opacity: 0.5;
    cursor: default;
  }
  .namecol {
    min-width: 0;
  }
  .name {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 600;
    font-size: 13.5px;
    color: #fff;
    white-space: nowrap;
  }
  .name .title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tag {
    flex: none;
    font-size: 11px;
    font-weight: 400;
  }
  .item.archived {
    opacity: 0.7;
  }
  .with-icon {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
  }
  .ellipsis {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .section {
    display: flex;
    align-items: center;
    gap: 6px;
    width: 100%;
    padding: 12px 24px 5px;
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    border: none;
    border-bottom: 1px solid color-mix(in srgb, var(--border) 50%, transparent);
    border-radius: 0;
    background: none;
    text-align: left;
  }
  .section.toggle {
    cursor: pointer;
    font: inherit;
    font-size: 10px;
  }
  .section.toggle:hover:not(:disabled) {
    color: var(--text);
    background: none;
  }
  .filters {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .mini {
    display: grid;
    padding: 3px;
  }
  .link {
    padding: 0 4px;
    border: none;
    background: none;
    color: var(--accent);
    font: inherit;
    font-size: 12px;
    cursor: pointer;
  }
  .link:hover:not(:disabled) {
    background: none;
    text-decoration: underline;
  }
  .menu-sep {
    height: 1px;
    margin: 4px 2px;
    background: var(--border);
  }
  .menu-label {
    padding: 4px 10px 2px;
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
  }
  .menu .with-icon {
    display: flex;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    font-size: 12px;
  }
  .hint {
    margin: 10px 0 0;
    font-size: 12px;
  }
  .chev {
    display: grid;
    transform: rotate(-90deg);
    transition: transform 0.15s ease;
  }
  .chev.open {
    transform: none;
  }
  .count {
    font-variant-numeric: tabular-nums;
  }
  .path {
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .cell {
    min-width: 0;
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .engine {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .branch {
    font-size: 11px;
  }
  .pill {
    font-size: 11px;
    padding: 1px 10px;
    border-radius: 10px;
  }
  .warn {
    color: var(--modified);
  }
  .actions {
    position: relative;
    overflow: visible;
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 2px;
  }
  .more,
  .star {
    padding: 0 6px;
    opacity: 0;
  }
  .star {
    display: grid;
    place-items: center;
    height: 22px;
  }
  .star.on {
    opacity: 1;
    color: #f5c451;
  }
  .star.on :global(path) {
    fill: currentColor;
  }
  .item:hover .more,
  .item:focus-within .more,
  .item:hover .star,
  .item:focus-within .star {
    opacity: 1;
  }
  .menu {
    position: absolute;
    top: 26px;
    right: 0;
    z-index: 10;
    display: flex;
    flex-direction: column;
    min-width: 190px;
    padding: 4px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 8px 28px rgba(0, 0, 0, 0.7);
  }
  .menu button {
    text-align: left;
    padding: 6px 10px;
  }
  .menu button:hover {
    background: var(--accent-soft);
  }
  .nomatch {
    padding: 14px 24px;
    margin: 0;
  }
  .empty {
    max-width: 440px;
    margin: 12vh auto 0;
    text-align: center;
  }
  .empty p {
    margin: 8px 0 20px;
  }
  .empty-actions {
    display: flex;
    gap: 8px;
    justify-content: center;
  }
  .error {
    margin: 16px 24px;
    padding: 8px 10px;
    border: 1px solid var(--deleted);
    border-radius: 6px;
    color: #ffb4b0;
    white-space: pre-wrap;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 26px;
    padding: 4px 12px 4px 24px;
    font-size: 11px;
    border-top: 1px solid var(--border);
  }
  .channel {
    padding: 0 7px;
    border-radius: 8px;
    font-size: 10px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    border: 1px solid currentColor;
  }
  .channel.stable {
    color: var(--added);
  }
  .channel.nightly {
    color: var(--nightly);
    background: var(--nightly-bg);
  }
  .channel.dev {
    color: var(--deleted);
  }
</style>
