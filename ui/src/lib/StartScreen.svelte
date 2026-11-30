<script lang="ts">
  import "@fontsource/bitcount-single/latin-500.css";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { onMount } from "svelte";
  import { api, engineLabel, errorText, type Environment, type ProjectOverview } from "./api";
  import EngineIcon from "./EngineIcon.svelte";
  import Icon from "./Icon.svelte";
  import ProjectIcon from "./ProjectIcon.svelte";
  import RemoteRepos from "./RemoteRepos.svelte";
  import Tabs from "./Tabs.svelte";
  import UpdateBanner from "./UpdateBanner.svelte";
  import WindowControls from "./WindowControls.svelte";
  import { dragRegion, isMac } from "./window";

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

  const shown = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!q) return recent;
    return recent.filter((p) => {
      const o = overviews[p];
      return [title(p), p, engineLabel(o?.engine ?? null) ?? ""].some((s) => s.toLowerCase().includes(q));
    });
  });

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

<div class="start">
  <header use:dragRegion class:mac={isMac}>
    <div class="brand">
      <span class="logo">werk.</span>
      <span class="dim tagline">Version management for interactive projects</span>
    </div>
    <span class="spacer"></span>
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
    <WindowControls />
  </header>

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
          <span>Status</span>
          <span></span>
        </div>
        {#each shown as path (path)}
          {@const o = overviews[path]}
          {@const engine = engineLabel(o?.engine ?? null)}
          <div
            class="row item"
            class:missing={o?.missing}
            role="button"
            tabindex="0"
            title={path}
            onclick={() => activate(path)}
            onkeydown={(e) => e.key === "Enter" && activate(path)}
            oncontextmenu={(e) => openMenu(e, path)}
          >
            <ProjectIcon src={o?.icon ?? null} name={title(path)} colorKey={path} size={28} />
            <div class="namecol">
              <div class="name">{title(path)}</div>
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
            <div class="cell status">
              {#if !o}
                <span class="dim">…</span>
              {:else if o.missing}
                <span class="warn">Folder not found</span>
              {:else if o.error}
                <span class="warn" title={o.error}>project.toml invalid</span>
              {:else if !o.configured}
                <button
                  class="pill"
                  disabled={busyPath === path}
                  onclick={(e) => {
                    e.stopPropagation();
                    setup(path);
                  }}>{busyPath === path ? "Setting up…" : "Set up"}</button
                >
              {:else if o.detectedVersion}
                <span class="warn">On {o.detectedVersion}</span>
                <button
                  class="pill"
                  disabled={busyPath === path}
                  onclick={(e) => {
                    e.stopPropagation();
                    setup(path);
                  }}>Update</button
                >
              {:else}
                <span class="dim">Ready</span>
              {/if}
            </div>
            <div class="cell actions">
              <button class="ghost more" title="More" onclick={(e) => openMenu(e, path)}>⋯</button>
              {#if menuFor === path}
                <div class="menu" role="menu">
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
        {:else}
          <p class="dim nomatch">No project matches "{query}".</p>
        {/each}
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

  <footer class="dim">
    <span>
      {#if env}
        {env.gitVersion ?? "⚠ git not found on PATH — install git to commit and sync"}
        {#if env.gitVersion}· {env.lfsVersion ? "Git LFS available" : "Git LFS not installed"}{/if}
      {/if}
    </span>
  </footer>
</div>

<style>
  .start {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 56px;
    flex: none;
    padding-left: 24px;
    border-bottom: 1px solid var(--border);
    user-select: none;
  }
  header.mac {
    padding-left: 84px;
    padding-right: 16px;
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
  .brand {
    display: flex;
    align-items: baseline;
    gap: 14px;
  }
  .logo {
    font-family: "Bitcount Single", var(--mono);
    font-size: 28px;
    font-weight: 500;
    line-height: 1;
    color: #fff;
    text-shadow: 0 0 18px rgba(255, 255, 255, 0.25);
  }
  .tagline {
    font-size: 12px;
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
    grid-template-columns: 28px minmax(0, 2.4fr) minmax(130px, 1fr) minmax(90px, 0.7fr) minmax(130px, 0.9fr) 28px;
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
    font-weight: 600;
    font-size: 13.5px;
    color: #fff;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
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
  .status {
    display: flex;
    gap: 8px;
    align-items: center;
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
  }
  .more {
    padding: 0 6px;
    opacity: 0;
  }
  .item:hover .more,
  .item:focus-within .more {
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
</style>
