<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { api, editorIcons, errorText, type BranchInfo, type EditorInfo, type RepoInfo } from "./api";
  import EnginePanel from "./EnginePanel.svelte";
  import Icon from "./Icon.svelte";
  import ProjectIcon from "./ProjectIcon.svelte";

  let {
    info,
    displayName = null,
    projectIcon = null,
    branches,
    onChanged,
    onError,
    onManagePrograms,
  }: {
    info: RepoInfo;
    displayName?: string | null;
    projectIcon?: string | null;
    branches: BranchInfo[];
    onChanged: () => Promise<void>;
    onError: (msg: string, retry?: () => Promise<unknown>) => void;
    onManagePrograms: () => void;
  } = $props();

  // ---- Project menu (click on the project name) ------------------------------

  const isMac = navigator.userAgent.includes("Mac");
  const fileManager = isMac ? "Finder" : navigator.userAgent.includes("Windows") ? "Explorer" : "file manager";
  const chord = (key: string) => (isMac ? `⌘⌥${key}` : `Ctrl+Alt+${key}`);

  let menuOpen = $state(false);
  /** Editor "Open in text editor" uses; undefined = not looked up yet, null = none installed. */
  let editor = $state<EditorInfo | null | undefined>(undefined);
  let editorIcon = $state<string | null>(null);
  let repoEl = $state<HTMLElement | null>(null);

  function toggleMenu() {
    menuOpen = !menuOpen;
    // Looked up on every open: the editor may have changed in the settings.
    if (menuOpen) {
      api.projectEditor().then(
        (e) => {
          editor = e;
          if (e) editorIcons().then((i) => (editorIcon = i[e.id] ?? null));
        },
        () => (editor = null),
      );
    }
  }

  function menuAction(op: () => Promise<void>) {
    menuOpen = false;
    op().catch((e) => onError(errorText(e)));
  }

  $effect(() => {
    if (!menuOpen) return;
    const onDown = (e: PointerEvent) => {
      if (repoEl && !repoEl.contains(e.target as Node)) menuOpen = false;
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") menuOpen = false;
    };
    window.addEventListener("pointerdown", onDown, true);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("keydown", onKey);
    };
  });

  let newBranch = $state("");
  let creating = $state(false);

  const local = $derived(branches.filter((b) => b.kind === "local"));
  const remote = $derived(branches.filter((b) => b.kind === "remote"));

  async function run(op: () => Promise<unknown>) {
    try {
      await op();
    } catch (e) {
      onError(errorText(e), () => op());
    }
    await onChanged();
  }

  async function checkoutRemote(b: BranchInfo) {
    // origin/feature -> switch to existing local "feature" or create a tracking branch.
    const short = b.name.slice(b.name.indexOf("/") + 1);
    const existing = local.find((l) => l.name === short);
    await run(() => (existing ? api.checkout(short, false) : api.checkout(b.name, true)));
  }

  async function remove(b: BranchInfo) {
    if (await ask(`Delete branch "${b.name}"?`, { title: "Delete branch", kind: "warning" })) {
      await run(async () => {
        try {
          await api.deleteBranch(b.name, false);
        } catch (e) {
          const msg = errorText(e);
          if (msg.includes("not fully merged") &&
              (await ask(`"${b.name}" is not fully merged. Delete anyway?`, { kind: "warning" }))) {
            await api.deleteBranch(b.name, true);
          } else throw e;
        }
      });
    }
  }

  async function create() {
    const name = newBranch.trim();
    if (!name) return;
    await run(() => api.createBranch(name, null, true));
    newBranch = "";
    creating = false;
  }
</script>

<aside>
  <div class="repo-wrap" bind:this={repoEl}>
    <button class="repo" class:open={menuOpen} aria-haspopup="menu" aria-expanded={menuOpen} onclick={toggleMenu}>
      <ProjectIcon src={projectIcon} name={displayName || info.name} colorKey={info.path} size={32} />
      <div class="repo-text">
        <div class="name">{displayName || info.name}</div>
        <div class="dim small path" title={info.path}>{info.path}</div>
      </div>
      <span class="caret"><Icon name="chevron" size={14} /></span>
    </button>
    {#if menuOpen}
      <div class="menu" role="menu">
        <button class="ghost" role="menuitem" onclick={() => menuAction(api.showProjectFolder)}>
          <Icon name="folder" size={14} /><span class="label">Open in {fileManager}</span><kbd>{chord("O")}</kbd>
        </button>
        <button class="ghost" role="menuitem" onclick={() => menuAction(api.showProjectTerminal)}>
          <Icon name="terminal" size={14} /><span class="label">Open in terminal</span><kbd>{chord("T")}</kbd>
        </button>
        <button class="ghost" role="menuitem" onclick={() => menuAction(api.showProjectEditor)}>
          {#if editor && editorIcon}<img class="app-icon" src={editorIcon} alt="" />{:else}<Icon name="code" size={14} />{/if}
          <span class="label">
            Open in {editor ? editor.name : "text editor"}
          </span>
          <kbd>{chord("E")}</kbd>
        </button>
        {#if editor === null}
          <div class="menu-hint dim">No editor found. Install VS Code, Rider, … to use this.</div>
        {/if}
      </div>
    {/if}
  </div>

  <div class="scroll">
  <div class="pane-title">
    Branches
    <span class="spacer"></span>
    <button class="ghost tiny" title="New branch" onclick={() => (creating = !creating)}>+</button>
  </div>
  {#if creating}
    <form class="new" onsubmit={(e) => { e.preventDefault(); create(); }}>
      <!-- svelte-ignore a11y_autofocus -->
      <input placeholder="new-branch-name" bind:value={newBranch} autofocus />
    </form>
  {/if}
  <ul>
    {#if info.isUnborn && info.headBranch}
      <li class="head"><span class="dot">●</span>{info.headBranch}<span class="dim small">(no commits)</span></li>
    {/if}
    {#each local as b (b.name)}
      <li class:head={b.isHead} ondblclick={() => !b.isHead && run(() => api.checkout(b.name, false))}
        title={b.upstream ? `tracks ${b.upstream}` : "no upstream"}>
        <span class="dot">{b.isHead ? "●" : ""}</span>
        <span class="bname">{b.name}</span>
        {#if b.ahead}<span class="badge">↑{b.ahead}</span>{/if}
        {#if b.behind}<span class="badge">↓{b.behind}</span>{/if}
        {#if !b.isHead}
          <button class="ghost tiny row-btn" title="Delete" onclick={() => remove(b)}>×</button>
        {/if}
      </li>
    {/each}
  </ul>

  {#if remote.length}
    <div class="pane-title">Remotes</div>
    <ul>
      {#each remote as b (b.name)}
        <li ondblclick={() => checkoutRemote(b)} title="Double-click to check out">
          <span class="dot"></span><span class="bname dim">{b.name}</span>
        </li>
      {/each}
    </ul>
  {/if}

  {#if info.isDetached}
    <div class="warn">HEAD is detached at {info.headCommit?.slice(0, 7)}</div>
  {/if}
  {#if info.state}
    <div class="warn">{info.state} in progress</div>
  {/if}
  </div>

  <EnginePanel path={info.path} {onError} {onManagePrograms} />
</aside>

<style>
  aside {
    width: 240px;
    flex: none;
    background: var(--bg-2);
    border-right: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    min-height: 0;
    user-select: none;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .repo-wrap {
    position: relative;
    border-bottom: 1px solid var(--border);
  }
  .repo {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    padding: 12px 10px 8px;
    border: none;
    border-radius: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .repo:hover,
  .repo.open {
    background: var(--bg-3);
  }
  .repo-text {
    min-width: 0;
    flex: 1;
  }
  .caret {
    flex: none;
    display: flex;
    color: var(--text-dim);
    transition: transform 0.12s;
  }
  .repo.open .caret {
    transform: rotate(180deg);
  }
  .menu {
    position: absolute;
    top: calc(100% - 2px);
    left: 8px;
    right: 8px;
    z-index: 20;
    display: flex;
    flex-direction: column;
    padding: 4px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 8px 28px rgba(0, 0, 0, 0.7);
  }
  .menu button {
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 6px 8px;
  }
  .menu button:hover {
    background: var(--accent-soft);
  }
  .menu .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .app-icon {
    width: 14px;
    height: 14px;
    flex: none;
  }
  .menu kbd {
    font: inherit;
    font-size: 10px;
    color: var(--text-dim);
  }
  .menu-hint {
    padding: 2px 8px 6px 30px;
    font-size: 11px;
  }
  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-weight: 700;
    font-size: 15px;
  }
  .small {
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
  .tiny {
    padding: 0 6px;
    line-height: 1.2;
  }
  .new {
    padding: 2px 10px 6px;
  }
  .new input {
    width: 100%;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 0 8px;
  }
  li {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 3px 10px;
    cursor: default;
  }
  li:hover {
    background: var(--bg-3);
  }
  li.head {
    font-weight: 700;
  }
  .dot {
    width: 12px;
    color: var(--accent);
    font-size: 9px;
  }
  .bname {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .badge {
    font-size: 10px;
    background: var(--bg-3);
    border-radius: 6px;
    padding: 0 5px;
    font-weight: 400;
  }
  .row-btn {
    visibility: hidden;
  }
  li:hover .row-btn {
    visibility: visible;
  }
  .warn {
    margin: 8px 10px;
    padding: 6px 8px;
    border-radius: 5px;
    background: rgba(227, 179, 65, 0.15);
    color: var(--modified);
  }
</style>
