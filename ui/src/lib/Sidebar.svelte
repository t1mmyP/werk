<script lang="ts">
  import { untrack, type Snippet } from "svelte";
  import { ask } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import {
    api,
    editorIcons,
    errorText,
    relativeTime,
    remoteAddress,
    type BranchInfo,
    type EditorInfo,
    type RemoteHost,
    type RemoteInfo,
    type RepoInfo,
    type StashInfo,
    type TagInfo,
  } from "./api";
  import ContextMenu, { menuAt, type MenuState } from "./ContextMenu.svelte";
  import Dialog from "./Dialog.svelte";
  import EnginePanel from "./EnginePanel.svelte";
  import Icon from "./Icon.svelte";
  import ProjectIcon from "./ProjectIcon.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";

  let {
    info,
    displayName = null,
    projectIcon = null,
    branches,
    tags = [],
    stashes = [],
    remotes = [],
    remoteHosts = [],
    onChanged,
    onError,
    onManagePrograms,
    onReveal,
    selectedBranch = null,
    onSelectBranch,
    onPush,
  }: {
    info: RepoInfo;
    displayName?: string | null;
    projectIcon?: string | null;
    branches: BranchInfo[];
    tags?: TagInfo[];
    stashes?: StashInfo[];
    remotes?: RemoteInfo[];
    /** The remotes with host and host icon, to show where each one points. */
    remoteHosts?: RemoteHost[];
    onChanged: () => Promise<void>;
    onError: (msg: string, retry?: () => Promise<unknown>) => void;
    onManagePrograms: () => void;
    /** Selects a commit in the History tab. */
    onReveal: (commitId: string) => void;
    /** The highlighted branch (full name, e.g. "origin/main"). */
    selectedBranch?: string | null;
    /** Selects a branch (null: none) and shows its newest commit in History. */
    onSelectBranch: (name: string | null) => void;
    /** Opens the push dialog for a local branch. */
    onPush: (branch: string) => void;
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
  const current = $derived(local.find((b) => b.isHead) ?? null);

  async function run(op: () => Promise<unknown>) {
    try {
      await op();
    } catch (e) {
      onError(errorText(e), () => op());
    }
    await onChanged();
  }

  /** Splits `origin/feature/x` into the remote and the branch name, longest remote name first. */
  function splitRemote(name: string): { remote: string; branch: string } {
    const r = [...remotes.map((x) => x.name), ...info.remotes]
      .filter((x) => name.startsWith(`${x}/`))
      .sort((a, b) => b.length - a.length)[0];
    return r ? { remote: r, branch: name.slice(r.length + 1) } : { remote: name.split("/")[0], branch: name.slice(name.indexOf("/") + 1) };
  }

  async function checkoutRemote(b: BranchInfo) {
    // origin/feature -> switch to existing local "feature" or create a tracking branch.
    const short = splitRemote(b.name).branch;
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

  async function removeOnRemote(b: BranchInfo) {
    const { remote: r, branch } = splitRemote(b.name);
    const ok = await ask(`Delete "${branch}" on ${r}? Other people will no longer see it there.`, {
      title: "Delete remote branch",
      kind: "warning",
      okLabel: "Delete on remote",
    });
    if (ok) await run(() => api.deleteRemoteBranch(r, branch));
  }

  async function create() {
    const name = newBranch.trim();
    if (!name) return;
    await run(() => api.createBranch(name, creatingFrom, true));
    newBranch = "";
    creating = false;
    creatingFrom = null;
  }

  /** Start point of the new-branch form (null: HEAD). */
  let creatingFrom = $state<string | null>(null);

  function startBranch(from: string | null) {
    creatingFrom = from;
    newBranch = "";
    creating = true;
    collapsed.delete("branches");
    saveCollapsed();
  }

  const copy = (text: string) => navigator.clipboard.writeText(text).catch((e) => onError(errorText(e)));

  // ---- Collapsible sections and folders (remembered across sessions) ---------

  const COLLAPSED_KEY = "werk.sidebar.collapsed";
  let collapsed = $state(new Set<string>(JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]")));

  function saveCollapsed() {
    collapsed = new Set(collapsed);
    localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...collapsed]));
  }

  function toggle(key: string) {
    if (!collapsed.delete(key)) collapsed.add(key);
    saveCollapsed();
  }

  // Folders that start closed store "open:<key>" in the same set once opened.
  const isOpen = (key: string) => collapsed.has(`open:${key}`);
  const toggleClosed = (key: string) => toggle(`open:${key}`);

  // ---- Branch names as folders: "feature/login" sits in folder "feature" -----

  type TreeNode<T> = { name: string; key: string; dirs: TreeNode<T>[]; items: { label: string; item: T }[] };

  function tree<T>(prefix: string, entries: { path: string; item: T }[]): TreeNode<T> {
    const root: TreeNode<T> = { name: "", key: prefix, dirs: [], items: [] };
    for (const e of entries) {
      const parts = e.path.split("/");
      let d = root;
      for (const part of parts.slice(0, -1)) {
        let next = d.dirs.find((x) => x.name === part);
        if (!next) {
          next = { name: part, key: `${d.key}/${part}`, dirs: [], items: [] };
          d.dirs.push(next);
        }
        d = next;
      }
      d.items.push({ label: parts[parts.length - 1], item: e.item });
    }
    const sort = (n: TreeNode<T>) => {
      n.dirs.sort((a, b) => byName(a.name, b.name));
      n.items.sort((a, b) => byName(a.label, b.label));
      n.dirs.forEach(sort);
    };
    sort(root);
    return root;
  }

  const byName = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });

  const localTree = $derived(tree("b", local.map((b) => ({ path: b.name, item: b }))));

  /** Remote branches a local branch tracks: already listed under Branches. */
  const tracked = $derived(new Set(local.map((b) => b.upstream).filter((u): u is string => !!u)));

  /** Key of the (initially closed) folder holding a remote's tracked branches. */
  const trackedKey = (remote: string) => `r:${remote}/~local`;

  /**
   * Remote branches grouped by remote; remotes without fetched branches are listed too.
   * Branches that also exist locally go into a separate folder, so they are not listed twice.
   */
  const remoteGroups = $derived.by(() => {
    const names = [...new Set([...remotes.map((r) => r.name), ...info.remotes])].sort(byName);
    return names.map((name) => {
      const entries = remote
        .filter((b) => splitRemote(b.name).remote === name)
        .map((b) => ({ path: splitRemote(b.name).branch, item: b }));
      const host = remoteHosts.find((r) => r.name === name);
      return {
        remote: remotes.find((r) => r.name === name) ?? { name, url: "", pushUrl: null },
        host,
        address: host?.url ? remoteAddress(host) : (remotes.find((r) => r.name === name)?.url ?? ""),
        tree: tree(`r:${name}`, entries.filter((e) => !tracked.has(e.item.name))),
        trackedTree: tree(trackedKey(name), entries.filter((e) => tracked.has(e.item.name))),
      };
    });
  });

  /** Web page of a remote on a known git host (GitHub, GitLab, ...). */
  function webUrl(name: string): string | null {
    const h = remoteHosts.find((r) => r.name === name);
    return h?.host && h.icon !== "git" ? `https://${remoteAddress(h)}` : null;
  }

  /** A click selects the branch; clicking the selected one again clears it. */
  const pick = (b: BranchInfo) => onSelectBranch(selectedBranch === b.name ? null : b.name);

  // A branch selected elsewhere (History labels): open its section and folders, scroll to it.
  let scrollEl = $state<HTMLElement | null>(null);
  $effect(() => {
    const name = selectedBranch;
    if (!name) return;
    untrack(() => {
      const b = branches.find((x) => x.name === name);
      if (!b) return;
      const keys: string[] = [];
      if (b.kind === "local") {
        keys.push("branches");
        const parts = b.name.split("/");
        for (let i = 1; i < parts.length; i++) keys.push(`b/${parts.slice(0, i).join("/")}`);
      } else {
        const { remote: r, branch } = splitRemote(b.name);
        keys.push("remotes", `r:${r}`);
        const base = tracked.has(b.name) ? trackedKey(r) : `r:${r}`;
        const parts = branch.split("/");
        for (let i = 1; i < parts.length; i++) keys.push(`${base}/${parts.slice(0, i).join("/")}`);
      }
      const openTracked = b.kind === "remote" && tracked.has(b.name) ? `open:${trackedKey(splitRemote(b.name).remote)}` : null;
      if (keys.some((k) => collapsed.has(k)) || (openTracked && !collapsed.has(openTracked))) {
        keys.forEach((k) => collapsed.delete(k));
        if (openTracked) collapsed.add(openTracked);
        saveCollapsed();
      }
      requestAnimationFrame(() =>
        scrollEl?.querySelector(`[data-branch="${CSS.escape(name)}"]`)?.scrollIntoView({ block: "nearest" }),
      );
    });
  });

  const count = <T,>(n: TreeNode<T>): number => n.items.length + n.dirs.reduce((s, d) => s + count(d), 0);

  // ---- Context menus ----------------------------------------------------------

  let menu = $state<MenuState>(null);

  function localMenu(e: MouseEvent, b: BranchInfo) {
    const into = current && !b.isHead ? current.name : null;
    menu = menuAt(e, [
      { heading: b.name },
      { label: "Check out", icon: "check", disabled: b.isHead, run: () => run(() => api.checkout(b.name, false)) },
      {
        label: into ? `Merge into "${into}"…` : "Merge into current branch…",
        icon: "merge",
        disabled: !into || !!info.state,
        run: () => (merging = { rev: b.name, into: into!, noFf: false, busy: false }),
      },
      { separator: true },
      { label: "New branch from here…", icon: "branch", run: () => startBranch(b.name) },
      { label: "Push…", icon: "push", disabled: !info.remotes.length, run: () => onPush(b.name) },
      { label: "Show in history", icon: "history", disabled: !b.target, run: () => b.target && onReveal(b.target) },
      { label: "Copy name", icon: "copy", run: () => copy(b.name) },
      { separator: true },
      { label: "Delete…", icon: "trash", danger: true, disabled: b.isHead, run: () => remove(b) },
    ]);
  }

  function remoteBranchMenu(e: MouseEvent, b: BranchInfo) {
    const into = current?.name ?? null;
    menu = menuAt(e, [
      { heading: b.name },
      { label: "Check out", icon: "check", run: () => checkoutRemote(b) },
      {
        label: into ? `Merge into "${into}"…` : "Merge into current branch…",
        icon: "merge",
        disabled: !into || !!info.state,
        run: () => (merging = { rev: b.name, into: into!, noFf: false, busy: false }),
      },
      { separator: true },
      { label: "New branch from here…", icon: "branch", run: () => startBranch(b.name) },
      { label: "Show in history", icon: "history", disabled: !b.target, run: () => b.target && onReveal(b.target) },
      { label: "Copy name", icon: "copy", run: () => copy(b.name) },
      { separator: true },
      { label: "Delete on remote…", icon: "trash", danger: true, run: () => removeOnRemote(b) },
    ]);
  }

  function remoteMenu(e: MouseEvent, r: RemoteInfo) {
    const web = webUrl(r.name);
    menu = menuAt(e, [
      { heading: r.name },
      { label: "Fetch", icon: "fetch", run: () => run(() => api.fetchRemote(r.name)) },
      { label: "Open on the website", icon: "external", disabled: !web, run: () => web && openUrl(web).catch((e) => onError(errorText(e))) },
      { label: "Edit…", icon: "edit", run: () => (editingRemote = { original: r.name, name: r.name, url: r.url, busy: false }) },
      { label: "Copy URL", icon: "copy", disabled: !r.url, run: () => copy(r.url) },
      { separator: true },
      { label: "Remove…", icon: "trash", danger: true, run: () => removeRemote(r.name) },
    ]);
  }

  function tagMenu(e: MouseEvent, t: TagInfo) {
    menu = menuAt(e, [
      { heading: t.name },
      { label: "Show in history", icon: "history", run: () => onReveal(t.target) },
      ...info.remotes.map((r) => ({ label: `Push to ${r}`, icon: "push" as const, run: () => run(() => api.pushTag(r, t.name)) })),
      { label: "Copy name", icon: "copy", run: () => copy(t.name) },
      { separator: true },
      { label: "Delete…", icon: "trash", danger: true, run: () => deleteTag(t) },
    ]);
  }

  function stashMenu(e: MouseEvent, s: StashInfo) {
    menu = menuAt(e, [
      { heading: s.message || `stash@{${s.index}}` },
      { label: "Apply", icon: "download", hint: "keep stash", run: () => applyStash(s, false) },
      { label: "Pop", icon: "download", hint: "apply & delete", run: () => applyStash(s, true) },
      { separator: true },
      { label: "Delete…", icon: "trash", danger: true, run: () => dropStash(s) },
    ]);
  }

  async function deleteTag(t: TagInfo) {
    if (!(await ask(`Delete tag "${t.name}"?`, { title: "Delete tag", kind: "warning" }))) return;
    const remoteToo =
      info.remotes.length > 0 &&
      (await ask(`Also delete "${t.name}" from the remote?`, {
        title: "Delete tag",
        kind: "warning",
        okLabel: "Delete on remote too",
        cancelLabel: "Only here",
      }));
    await run(() => api.deleteTag(t.name, remoteToo));
  }

  async function applyStash(s: StashInfo, drop: boolean) {
    await run(() => api.stashApply(s.index, drop));
  }

  async function dropStash(s: StashInfo) {
    const ok = await ask(`Delete the stash "${s.message || `stash@{${s.index}}`}"? Its changes are lost.`, {
      title: "Delete stash",
      kind: "warning",
      okLabel: "Delete",
    });
    if (ok) await run(() => api.stashDrop(s.index));
  }

  // ---- Merge and remote dialogs ----------------------------------------------

  let merging = $state<{ rev: string; into: string; noFf: boolean; busy: boolean } | null>(null);

  async function doMerge() {
    if (!merging) return;
    const m = merging;
    m.busy = true;
    try {
      await api.merge(m.rev, m.noFf);
      merging = null;
    } catch (e) {
      merging = null;
      // Conflicts open the git error dialog, which leads to Changes.
      onError(errorText(e));
    }
    await onChanged();
  }

  let editingRemote = $state<{ original: string | null; name: string; url: string; busy: boolean } | null>(null);

  async function saveRemote() {
    const r = editingRemote;
    if (!r) return;
    r.busy = true;
    try {
      const name = r.name.trim();
      if (r.original === null) {
        await api.remoteAdd(name, r.url);
      } else {
        const old = remotes.find((x) => x.name === r.original);
        if (old && old.url !== r.url.trim()) await api.remoteSetUrl(r.original, r.url);
        if (name !== r.original) await api.remoteRename(r.original, name);
      }
      editingRemote = null;
    } catch (e) {
      r.busy = false;
      onError(errorText(e));
    }
    await onChanged();
  }

  async function removeRemote(name: string) {
    const ok = await ask(`Remove the remote "${name}"? Its branches disappear from this list; nothing is deleted on the server.`, {
      title: "Remove remote",
      kind: "warning",
      okLabel: "Remove",
    });
    if (ok) await run(() => api.remoteRemove(name));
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

  <div class="scroll" bind:this={scrollEl}>
    {@render section("branches", "Branches", local.length, branchesBody, newBranchButton)}
    {@render section("remotes", "Remotes", remoteGroups.length, remotesBody, addRemoteButton)}
    {@render section("tags", "Tags", tags.length, tagsBody)}
    {@render section("stashes", "Stashes", stashes.length, stashesBody)}

    {#if info.isDetached}
      <div class="warn">HEAD is detached at {info.headCommit?.slice(0, 7)}</div>
    {/if}
    {#if info.state}
      <div class="warn">{info.state} in progress</div>
    {/if}
  </div>

  <EnginePanel path={info.path} {onError} {onManagePrograms} />
</aside>


{#snippet section(key: string, title: string, n: number, body: Snippet, action?: Snippet)}
  {@const open = !collapsed.has(key)}
  <div class="section">
    <div class="pane-title sec-title">
      <button class="sec-toggle" aria-expanded={open} onclick={() => toggle(key)}>
        <span class="chev" class:open><Icon name="chevron" size={11} /></span>
        {title}
        {#if n}<span class="sec-count">{n}</span>{/if}
      </button>
      <span class="spacer"></span>
      {#if action}{@render action()}{/if}
    </div>
    {#if open}{@render body()}{/if}
  </div>
{/snippet}

{#snippet newBranchButton()}
  <button class="ghost tiny" title="New branch" onclick={() => (creating ? (creating = false) : startBranch(null))}>+</button>
{/snippet}

{#snippet addRemoteButton()}
  <button class="ghost tiny" title="Add remote" onclick={() => (editingRemote = { original: null, name: info.remotes.length ? "" : "origin", url: "", busy: false })}>+</button>
{/snippet}

{#snippet folder(key: string, name: string, n: number, depth: number, extra?: Snippet)}
  {@const open = !collapsed.has(key)}
  <li class="folder" style:padding-left="{8 + depth * 12}px" onclick={() => toggle(key)} title={name}>
    <span class="chev" class:open><Icon name="chevron" size={11} /></span>
    <Icon name="folder" size={13} />
    <span class="bname">{name}</span>
    {#if extra}{@render extra()}{:else}<span class="dim small">{n}</span>{/if}
  </li>
{/snippet}

{#snippet localNode(n: TreeNode<BranchInfo>, depth: number)}
  {#each n.dirs as d (d.key)}
    {@render folder(d.key, d.name, count(d), depth)}
    {#if !collapsed.has(d.key)}{@render localNode(d, depth + 1)}{/if}
  {/each}
  {#each n.items as { label, item: b } (b.name)}
    <li
      class:head={b.isHead}
      class:selected={selectedBranch === b.name}
      data-branch={b.name}
      style:padding-left="{8 + depth * 12}px"
      onclick={() => pick(b)}
      ondblclick={() => !b.isHead && run(() => api.checkout(b.name, false))}
      oncontextmenu={(e) => localMenu(e, b)}
      title={`${b.name}${b.upstream ? ` – tracks ${b.upstream}` : b.upstreamGone ? " – its remote branch was deleted" : " – no upstream"}\nDouble-click to check out, right-click for more`}
    >
      <span class="dot">{b.isHead ? "●" : ""}</span>
      <span class="bname">{label}</span>
      {#if b.upstreamGone}<span class="badge gone">gone</span>{/if}
      {#if b.ahead}<span class="badge">↑{b.ahead}</span>{/if}
      {#if b.behind}<span class="badge">↓{b.behind}</span>{/if}
    </li>
  {/each}
{/snippet}

{#snippet remoteNode(n: TreeNode<BranchInfo>, depth: number)}
  {#each n.dirs as d (d.key)}
    {@render folder(d.key, d.name, count(d), depth)}
    {#if !collapsed.has(d.key)}{@render remoteNode(d, depth + 1)}{/if}
  {/each}
  {#each n.items as { label, item: b } (b.name)}
    <li
      class:selected={selectedBranch === b.name}
      data-branch={b.name}
      style:padding-left="{8 + depth * 12}px"
      onclick={() => pick(b)}
      ondblclick={() => checkoutRemote(b)}
      oncontextmenu={(e) => remoteBranchMenu(e, b)}
      title="{b.name}&#10;Double-click to check out, right-click for more"
    >
      <span class="dot"></span><span class="bname dim">{label}</span>
    </li>
  {/each}
{/snippet}

{#snippet branchesBody()}
  {#if creating}
    <form class="new" onsubmit={(e) => { e.preventDefault(); create(); }}>
      <!-- svelte-ignore a11y_autofocus -->
      <input
        placeholder={creatingFrom ? `new branch from ${creatingFrom}` : "new-branch-name"}
        bind:value={newBranch}
        autofocus
        onkeydown={(e) => e.key === "Escape" && (creating = false)}
      />
    </form>
  {/if}
  <ul>
    {#if info.isUnborn && info.headBranch}
      <li class="head"><span class="dot">●</span>{info.headBranch}<span class="dim small">(no commits)</span></li>
    {/if}
    {@render localNode(localTree, 0)}
  </ul>
{/snippet}

{#snippet remoteExtra(r: RemoteInfo, n: number)}
  <span class="dim small" title={r.url}>{n}</span>
{/snippet}

{#snippet remotesBody()}
  <ul>
    {#each remoteGroups as g (g.remote.name)}
      {@const key = `r:${g.remote.name}`}
      <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
      <li class="folder remote-root" onclick={() => toggle(key)} oncontextmenu={(e) => remoteMenu(e, g.remote)}
        title="{g.remote.name}: {g.remote.url || 'no URL'}&#10;Right-click to fetch, open, edit or remove">
        <span class="chev" class:open={!collapsed.has(key)}><Icon name="chevron" size={11} /></span>
        {#if g.host}<ProviderIcon name={g.host.icon} size={13} />{:else}<Icon name="cloud" size={13} />{/if}
        <span class="remote-id">
          <span class="bname">{g.remote.name}</span>
          {#if g.address}<span class="remote-addr">{g.address}</span>{/if}
        </span>
        {@render remoteExtra(g.remote, count(g.tree))}
      </li>
      {#if !collapsed.has(key)}
        {@render remoteNode(g.tree, 1)}
        {#if g.trackedTree.items.length || g.trackedTree.dirs.length}
          {@const tk = trackedKey(g.remote.name)}
          {@const n = count(g.trackedTree)}
          <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
          <li class="folder tracked" style:padding-left="20px" onclick={() => toggleClosed(tk)}
            title="{n} branch{n === 1 ? '' : 'es'} on {g.remote.name} that you also have locally (under Branches)">
            <span class="chev" class:open={isOpen(tk)}><Icon name="chevron" size={11} /></span>
            <span class="bname">Also local</span>
            <span class="dim small">{n}</span>
          </li>
          {#if isOpen(tk)}{@render remoteNode(g.trackedTree, 2)}{/if}
        {/if}
      {/if}
    {:else}
      <li class="dim empty-row">No remote. Add one with +</li>
    {/each}
  </ul>
{/snippet}

{#snippet tagsBody()}
  <ul>
    {#each tags as t (t.name)}
      <li onclick={() => onReveal(t.target)} oncontextmenu={(e) => tagMenu(e, t)}
        title="{t.name}{t.message ? ` – ${t.message}` : ''}&#10;Click to show in history, right-click for more">
        <span class="dot"><Icon name="tag" size={10} /></span>
        <span class="bname">{t.name}</span>
        <span class="dim small">{relativeTime(t.time)}</span>
      </li>
    {:else}
      <li class="dim empty-row">No tags</li>
    {/each}
  </ul>
{/snippet}

{#snippet stashesBody()}
  <ul>
    {#each stashes as st (st.id)}
      <li ondblclick={() => applyStash(st, false)} oncontextmenu={(e) => stashMenu(e, st)}
        title="{st.message}{st.branch ? `&#10;on ${st.branch}` : ''} · {new Date(st.time * 1000).toLocaleString()}&#10;Double-click to apply, right-click for more">
        <span class="dot"><Icon name="archive" size={10} /></span>
        <span class="bname">{st.message || `stash@{${st.index}}`}</span>
        <span class="dim small">{relativeTime(st.time)}</span>
      </li>
    {:else}
      <li class="dim empty-row">No stashes. Right-click changes to stash them.</li>
    {/each}
  </ul>
{/snippet}

{#if menu}
  <ContextMenu {menu} onClose={() => (menu = null)} />
{/if}

{#if merging}
  <Dialog
    title="Merge branch"
    icon="merge"
    submitLabel="Merge"
    busy={merging.busy}
    onSubmit={doMerge}
    onClose={() => (merging = null)}
  >
    <p>Bring the commits of <strong>{merging.rev}</strong> into <strong>{merging.into}</strong>?</p>
    <label class="check">
      <input type="checkbox" bind:checked={merging.noFf} />
      <span>Always create a merge commit<small>Keeps a visible merge in the history even when a fast-forward is possible (--no-ff).</small></span>
    </label>
    <span class="note">If both sides changed the same files, werk. shows the conflicts in Changes.</span>
  </Dialog>
{/if}

{#if editingRemote}
  <Dialog
    title={editingRemote.original === null ? "Add remote" : `Edit remote "${editingRemote.original}"`}
    icon="cloud"
    submitLabel={editingRemote.original === null ? "Add" : "Save"}
    busy={editingRemote.busy}
    canSubmit={!!editingRemote.name.trim() && !!editingRemote.url.trim()}
    onSubmit={saveRemote}
    onClose={() => (editingRemote = null)}
  >
    <label class="field"><span>Name</span><input bind:value={editingRemote.name} placeholder="origin" spellcheck="false" /></label>
    <label class="field"><span>URL</span><input bind:value={editingRemote.url} placeholder="https://github.com/owner/repo.git" spellcheck="false" /></label>
  </Dialog>
{/if}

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
  .section + .section {
    border-top: 1px solid var(--border);
  }
  .sec-title {
    position: sticky;
    top: 0;
    z-index: 2;
    background: var(--bg-2);
    padding-left: 4px;
  }
  .sec-toggle {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0 4px;
    border: none;
    background: transparent;
    color: inherit;
    font: inherit;
    text-transform: inherit;
    letter-spacing: inherit;
  }
  .sec-toggle:hover {
    color: var(--text);
  }
  .sec-count {
    font-size: 10px;
    letter-spacing: 0;
    padding: 0 5px;
    border-radius: 6px;
    background: var(--bg-3);
  }
  .chev {
    display: grid;
    width: 12px;
    flex: none;
    color: var(--text-dim);
    transform: rotate(-90deg);
    transition: transform 0.1s;
  }
  .chev.open {
    transform: none;
  }
  li.folder {
    gap: 5px;
    color: var(--text-dim);
  }
  li.folder:hover {
    color: var(--text);
  }
  li.remote-root {
    color: var(--text);
  }
  .remote-id {
    display: flex;
    flex-direction: column;
    min-width: 0;
    flex: 1;
    line-height: 1.25;
  }
  .remote-addr {
    font-size: 10.5px;
    color: var(--text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  li.tracked .bname {
    font-style: italic;
  }
  .badge.gone {
    color: var(--modified);
  }
  .empty-row {
    padding-left: 22px;
    font-size: 12px;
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
    padding: 3px 10px 3px 8px;
    cursor: default;
    white-space: nowrap;
  }
  li:hover {
    background: var(--bg-3);
  }
  li.head {
    font-weight: 700;
  }
  li.selected,
  li.selected:hover {
    background: var(--selection);
    color: var(--text);
  }
  li.selected .bname {
    color: var(--text);
  }
  .dot {
    width: 12px;
    flex: none;
    display: grid;
    place-items: center;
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
  .warn {
    margin: 8px 10px;
    padding: 6px 8px;
    border-radius: 5px;
    background: rgba(227, 179, 65, 0.15);
    color: var(--modified);
  }
</style>
