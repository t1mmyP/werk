<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { untrack } from "svelte";
  import {
    api,
    errorText,
    KIND_LETTER,
    relativeTime,
    WORKTREE_ID,
    type BranchInfo,
    type ChangeKind,
    type CommitDetails,
    type CommitInfo,
    type FileContent,
    type FileDiff,
    type GraphRow,
    type HostIcon,
    type RemoteHost,
    remoteAddress,
    type RepoInfo,
    type ResetMode,
    type StatusEntry,
  } from "./api";
  import ContextMenu, { menuAt, type MenuItem, type MenuState } from "./ContextMenu.svelte";
  import Dialog from "./Dialog.svelte";
  import Avatar from "./Avatar.svelte";
  import DiffView from "./DiffView.svelte";
  import GraphCell from "./GraphCell.svelte";
  import FileContentView from "./FileContentView.svelte";
  import FileTree from "./FileTree.svelte";
  import { previewKind } from "./preview/kinds";
  import UnrealAssetView from "./unreal/UnrealAssetView.svelte";
  import UnityScenePreview from "./unity/UnityScenePreview.svelte";
  import ToeView from "./touchdesigner/ToeView.svelte";
  import Icon from "./Icon.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";

  let {
    rows,
    info,
    status = [],
    branches = [],
    remotes = [],
    canPush = false,
    focus = null,
    selectedBranch = null,
    onSelectBranch,
    onOpenChanges,
    onChanged,
    onError,
  }: {
    rows: GraphRow[];
    info: RepoInfo;
    /** Working-tree status, summarised on the "Uncommitted changes" row. */
    status?: StatusEntry[];
    /** For upstreams and ahead/behind counts on the branch labels. */
    branches?: BranchInfo[];
    remotes?: RemoteHost[];
    /** The repository has a remote, so new tags can be published. */
    canPush?: boolean;
    /** A commit to select and scroll to (sidebar clicks); a new object reveals again. */
    focus?: { id: string } | null;
    /** The highlighted branch (full name): its commits stay in colour, the rest turns grey. */
    selectedBranch?: string | null;
    /** A click on a branch label selects that branch (null: none). */
    onSelectBranch: (name: string | null) => void;
    /** Clicking the "Uncommitted changes" row opens the Changes tab. */
    onOpenChanges: () => void;
    onChanged: () => Promise<void>;
    onError: (msg: string) => void;
  } = $props();

  // ---- local state: HEAD, upstream, uncommitted changes ----

  const current = $derived(branches.find((b) => b.isHead && b.kind === "local") ?? null);
  const headId = $derived(info.headCommit);
  /** Real commits only (no "Uncommitted changes" row), for keyboard navigation. */
  const commitRows = $derived(rows.filter((r) => r.commit.id !== WORKTREE_ID));
  const headIndex = $derived(rows.findIndex((r) => r.commit.id === headId));
  const hasWorktreeRow = $derived(rows[0]?.commit.id === WORKTREE_ID);
  /**
   * Rows listed above HEAD are commits the checkout does not contain yet (the
   * order is topological, so none of them is an ancestor of HEAD): newer work
   * upstream or on other branches. They are drawn lighter so it is obvious
   * that HEAD lags behind.
   */
  const isAhead = (i: number) => headIndex > 0 && i < headIndex && rows[i].commit.id !== WORKTREE_ID;

  /**
   * Rows the dashed "Uncommitted changes" → HEAD link passes through. It runs in
   * lane 0 (the pseudo row comes first) until HEAD, or until another branch
   * joins that lane on its way to HEAD.
   */
  const dashedRows = $derived.by(() => {
    const out = new Set<number>();
    if (!hasWorktreeRow || headIndex < 0) return out;
    for (let i = 1; i <= headIndex; i++) {
      out.add(i);
      if (rows[i].segments.some((s) => s.kind === "out" && s.to === 0 && s.from !== 0)) break;
    }
    return out;
  });

  const changeSummary = $derived.by(() => {
    let staged = 0;
    let modified = 0;
    let added = 0;
    let conflicted = 0;
    for (const e of status) {
      if (e.staged) staged++;
      if (e.unstaged === "untracked") added++;
      else if (e.unstaged === "conflicted") conflicted++;
      else if (e.unstaged) modified++;
    }
    return { staged, modified, added, conflicted };
  });

  const STATE_LABEL: Record<string, string> = {
    merge: "Merge in progress",
    rebase: "Rebase in progress",
    "cherry-pick": "Cherry-pick in progress",
    revert: "Revert in progress",
  };

  // ---- remotes and branch labels ----

  function remoteOf(refName: string): RemoteHost | null {
    // The longest matching name wins (remote names may contain "/").
    let best: RemoteHost | null = null;
    for (const r of remotes) if (refName.startsWith(`${r.name}/`) && r.name.length > (best?.name.length ?? -1)) best = r;
    if (best) return best;
    const name = info.remotes.find((r) => refName.startsWith(`${r}/`));
    return name ? { name, url: "", host: null, icon: "git" } : null;
  }

  const upstreamRemote = $derived(current?.upstream ? remoteOf(current.upstream) : null);
  /** The remote shown in the header: the current branch's, else origin, else the first. */
  const mainRemote = $derived(upstreamRemote ?? remotes.find((r) => r.name === "origin") ?? remotes[0] ?? null);

  type Label =
    | {
        kind: "branch";
        name: string;
        head: boolean;
        /** `ref`: the full remote branch name, e.g. "origin/main". */
        remotes: { name: string; ref: string; icon: HostIcon }[];
        ahead: number;
        behind: number;
      }
    | { kind: "remote"; name: string; remote: string; icon: HostIcon }
    | { kind: "tag"; name: string }
    | { kind: "detached" };

  /**
   * Labels for a commit, Fork-style: a local branch and its upstream on the same
   * commit become one label ("main" + origin icon); HEAD's branch comes first.
   */
  function labelsOf(c: CommitInfo): Label[] {
    const out: Label[] = [];
    const remoteRefs = c.refs.filter((r) => r.kind === "remote");
    const used = new Set<string>();
    if (info.isDetached && c.id === headId) out.push({ kind: "detached" });
    const locals = c.refs.filter((r) => r.kind === "local").sort((a, b) => Number(b.isHead) - Number(a.isHead));
    for (const l of locals) {
      const b = branches.find((b) => b.kind === "local" && b.name === l.name);
      const matches = remoteRefs.filter((r) =>
        b?.upstream ? r.name === b.upstream : r.name === `${remoteOf(r.name)?.name}/${l.name}`,
      );
      for (const m of matches) used.add(m.name);
      out.push({
        kind: "branch",
        name: l.name,
        head: l.isHead,
        remotes: matches.map((m) => {
          const r = remoteOf(m.name);
          return { name: r?.name ?? m.name, ref: m.name, icon: r?.icon ?? "git" };
        }),
        ahead: b?.ahead ?? 0,
        behind: b?.behind ?? 0,
      });
    }
    for (const r of remoteRefs) {
      if (used.has(r.name)) continue;
      const remote = remoteOf(r.name);
      out.push({
        kind: "remote",
        name: remote ? r.name.slice(remote.name.length + 1) : r.name,
        remote: remote?.name ?? "",
        icon: remote?.icon ?? "git",
      });
    }
    for (const t of c.refs) if (t.kind === "tag") out.push({ kind: "tag", name: t.name });
    return out;
  }

  // ---- The selected branch: its commits and graph lines in colour, the rest grey ----

  /** Full branch name a label stands for (null: tags, detached HEAD). */
  function labelRef(l: Label): string | null {
    if (l.kind === "branch") return l.name;
    if (l.kind === "remote") return l.remote ? `${l.remote}/${l.name}` : l.name;
    return null;
  }

  /** The label shows the selected branch (a local label also counts for its remote parts). */
  function labelSelected(l: Label): boolean {
    if (!selectedBranch) return false;
    if (labelRef(l) === selectedBranch) return true;
    return l.kind === "branch" && l.remotes.some((r) => r.ref === selectedBranch);
  }

  function clickLabel(l: Label) {
    const ref = labelRef(l);
    if (!ref) return;
    // The row click that follows selects the commit.
    onSelectBranch(labelSelected(l) ? null : ref);
  }

  /**
   * The selected branch's own commits (first-parent line from its tip, so merged
   * feature branches stay grey), and per row which graph segments belong to it.
   * Lanes are replayed top to bottom: a lane is lit while it carries the edge
   * from a highlighted commit to its first parent.
   */
  const highlight = $derived.by(() => {
    const b = selectedBranch ? branches.find((x) => x.name === selectedBranch) : null;
    if (!b?.target) return null;
    const byId = new Map(rows.map((r) => [r.commit.id, r]));
    const commits = new Set<string>();
    for (let r = byId.get(b.target); r && !commits.has(r.commit.id); r = byId.get(r.commit.parents[0])) {
      commits.add(r.commit.id);
    }
    if (b.kind === "local" && b.isHead && hasWorktreeRow) commits.add(WORKTREE_ID);
    let lit: boolean[] = [];
    const segs = rows.map((r) => {
      const next: boolean[] = [];
      const mine = commits.has(r.commit.id);
      // "out" segments come in parent order: the first one leads to the first parent.
      let firstOut = true;
      const out = r.segments.map((s) => {
        if (s.kind === "out") {
          const on = mine && firstOut;
          firstOut = false;
          next[s.to] ||= on;
          return on;
        }
        const on = !!lit[s.from];
        if (s.kind === "pass") next[s.to] ||= on;
        return on;
      });
      lit = next;
      return out;
    });
    return { commits, segs };
  });

  let selectedId = $state<string | null>(null);
  let details = $state<CommitDetails | null>(null);
  let selectedFile = $state<string | null>(null);
  let diff = $state<FileDiff | null>(null);
  let diffLoading = $state(false);

  // "changes": files touched by the commit + diff. "tree": every file in the
  // commit, browsable as a folder tree, with its contents at that commit.
  let mode = $state<"changes" | "tree">("changes");
  let treeFile = $state<string | null>(null);
  let treeExpanded = $state(new Set<string>());
  let content = $state<FileContent | null>(null);
  let contentLoading = $state(false);

  /** The commit the file tree shows: the selected one, or HEAD while none is. */
  const treeCommit = $derived(details?.commit.id ?? "HEAD");

  const changed = $derived(
    new Map<string, ChangeKind>((details?.files ?? []).map((f) => [f.path, f.kind])),
  );

  /** Tags on the selected commit, from the live rows so they update after a refresh. */
  const selectedTags = $derived(
    (rows.find((r) => r.commit.id === selectedId)?.commit.refs ?? []).filter((r) => r.kind === "tag"),
  );

  // Inline "new tag" form for the selected commit.
  let tagging = $state(false);
  let tagName = $state("");
  let tagMessage = $state("");
  let tagPush = $state(true);
  let tagBusy = $state(false);

  function startTag() {
    tagging = true;
    tagName = "";
    tagMessage = "";
    tagPush = canPush;
  }

  async function createTag() {
    const name = tagName.trim().replace(/^#/, "");
    if (!name || !selectedId || tagBusy) return;
    tagBusy = true;
    try {
      await api.createTag(name, selectedId, tagMessage.trim() || null, canPush && tagPush);
      tagging = false;
    } catch (e) {
      onError(errorText(e));
    } finally {
      tagBusy = false;
    }
    await onChanged();
  }

  async function deleteTag(name: string) {
    if (!(await ask(`Delete tag "#${name}"?`, { title: "Delete tag", kind: "warning" }))) return;
    const remote =
      canPush &&
      (await ask(`Also delete "#${name}" from the remote?`, {
        title: "Delete tag",
        kind: "warning",
        okLabel: "Delete on remote too",
        cancelLabel: "Only here",
      }));
    try {
      await api.deleteTag(name, remote);
    } catch (e) {
      onError(errorText(e));
    }
    await onChanged();
  }

  const lanes = $derived(Math.min(Math.max(1, ...rows.map((r) => r.width)), 12));

  async function selectCommit(id: string) {
    if (id !== selectedId) tagging = false;
    selectedId = id;
    selectedFile = null;
    diff = null;
    try {
      const d = await api.commitDetails(id);
      if (id !== selectedId) return;
      details = d;
      if (d.files.length) selectFile(d.files[0].path);
      if (mode === "tree" && treeFile) openTreeFile(treeFile);
    } catch (e) {
      onError(errorText(e));
    }
  }

  /** The selected changed file, when it is an Unreal asset or TouchDesigner file (shown instead of the diff). */
  const unrealFile = $derived(
    selectedFile && (previewKind(selectedFile) === "unreal" || previewKind(selectedFile) === "touchdesigner")
      ? (details?.files.find((f) => f.path === selectedFile) ?? null)
      : null,
  );

  /** The selected changed file, when it is a Unity scene or prefab (a scene view, or its text diff). */
  const unityFile = $derived(
    selectedFile && previewKind(selectedFile) === "unity"
      ? (details?.files.find((f) => f.path === selectedFile) ?? null)
      : null,
  );
  let showUnityDiff = $state(false);

  async function selectFile(path: string) {
    if (!selectedId) return;
    selectedFile = path;
    diffLoading = true;
    try {
      diff = await api.commitFileDiff(selectedId, path);
    } catch (e) {
      onError(errorText(e));
    } finally {
      diffLoading = false;
    }
  }

  async function openTreeFile(path: string) {
    const id = treeCommit;
    treeFile = path;
    contentLoading = true;
    try {
      const c = await api.commitFileContent(id, path);
      if (id === treeCommit && path === treeFile) content = c;
    } catch {
      // The file does not exist in this commit (e.g. after switching commits).
      if (id === treeCommit && path === treeFile) {
        treeFile = null;
        content = null;
      }
    } finally {
      contentLoading = false;
    }
  }

  function setMode(m: "changes" | "tree") {
    if (mode === m) return;
    mode = m;
    if (m === "tree") {
      // Start the tree on the file whose diff was open, with its folders expanded.
      const start = treeFile ?? selectedFile;
      if (start) {
        const parts = start.split("/");
        const next = new Set(treeExpanded);
        for (let i = 1; i < parts.length; i++) next.add(parts.slice(0, i).join("/"));
        treeExpanded = next;
        if (changed.get(start) !== "deleted") openTreeFile(start);
      }
    }
  }

  // ---- Reveal a commit (from the sidebar) ----
  $effect(() => {
    const f = focus;
    if (!f) return;
    untrack(() => {
      if (!rows.some((r) => r.commit.id === f.id)) return onError("That commit is not in the loaded history.");
      selectCommit(f.id);
      requestAnimationFrame(() => document.getElementById(`c-${f.id}`)?.scrollIntoView({ block: "center" }));
    });
  });

  // ---- Context menus: commits and files ----

  let menu = $state<MenuState>(null);
  const copy = (text: string) => navigator.clipboard.writeText(text).catch((e) => onError(errorText(e)));

  async function act(op: () => Promise<unknown>) {
    try {
      await op();
    } catch (e) {
      onError(errorText(e));
    }
    await onChanged();
  }

  function commitMenu(e: MouseEvent, c: CommitInfo) {
    selectCommit(c.id);
    const isHead = c.id === headId;
    const branch = info.headBranch;
    const parent = c.parents[0];
    const items: MenuItem[] = [
      { heading: `${c.shortId} ${c.summary}` },
      { label: "New branch here…", icon: "branch", run: () => (branching = { from: c.id, short: c.shortId, name: "", busy: false }) },
      { label: "Tag…", icon: "tag", run: startTag },
      { separator: true },
      {
        label: "Revert commit…",
        icon: "undo",
        title: "Add a new commit that undoes this one; the history stays as it is",
        disabled: !!info.state || info.isUnborn,
        run: () => revertCommit(c),
      },
    ];
    if (isHead && parent && !info.isDetached) {
      items.push({
        label: "Undo commit (keep changes)",
        icon: "rewind",
        hint: c.pushed ? "pushed" : undefined,
        title: "Remove this commit from the branch; its changes go back to Staged",
        disabled: !!info.state,
        run: () => undoHead(c),
      });
    }
    items.push({
      label: branch ? `Reset "${branch}" to here…` : "Reset to here…",
      icon: "rewind",
      title: "Move the current branch to this commit",
      disabled: isHead || !!info.state || info.isDetached,
      run: () => (resetting = { id: c.id, short: c.shortId, summary: c.summary, mode: "mixed", busy: false }),
    });
    items.push(
      { separator: true },
      { label: "Copy commit id", icon: "copy", run: () => copy(c.id) },
      { label: "Copy message", icon: "copy", run: () => copy(c.message.trim()) },
    );
    menu = menuAt(e, items);
  }

  function fileMenu(e: MouseEvent, path: string, kind: ChangeKind | null) {
    const id = mode === "tree" ? treeCommit : selectedId;
    if (!id) return;
    const short = id === "HEAD" ? "HEAD" : id.slice(0, 7);
    menu = menuAt(e, [
      { heading: path },
      {
        label: `Restore as of ${short}`,
        icon: "restore",
        title: "Put the file back the way it was in this commit (shows up in Changes)",
        disabled: kind === "deleted",
        run: () => restore(id, path, false),
      },
      ...(mode === "changes" && kind
        ? [
            {
              label: kind === "added" ? "Undo this change (delete the file)" : "Restore as before this commit",
              icon: "undo" as const,
              title: "Undo what this commit did to the file (shows up in Changes)",
              run: () => restore(id, path, true),
            },
          ]
        : []),
      { separator: true },
      { label: "File history", icon: "history", run: () => api.openFileHistory(path).catch((err) => onError(errorText(err))) },
      { label: "Copy path", icon: "copy", run: () => copy(path) },
    ]);
  }

  async function restore(id: string, path: string, before: boolean) {
    const changed = status.some((s) => s.path === path);
    if (changed) {
      const ok = await ask(`"${path}" has uncommitted changes. Replace them with the restored version?`, {
        title: "Restore file",
        kind: "warning",
        okLabel: "Replace",
      });
      if (!ok) return;
    }
    await act(() => api.restoreFiles(id, [path], before));
  }

  async function revertCommit(c: CommitInfo) {
    const ok = await ask(
      `Add a new commit that undoes "${c.summary}"?${status.length ? "\n\nYour uncommitted changes stay as they are; files the revert touches must not be changed." : ""}`,
      { title: "Revert commit", okLabel: "Revert" },
    );
    if (ok) await act(() => api.revert(c.id));
  }

  async function undoHead(c: CommitInfo) {
    if (c.pushed) {
      const ok = await ask(
        `"${c.summary}" is already on the remote. After undoing it you will need to force push, and others who pulled it keep it. Undo anyway?`,
        { title: "Undo commit", kind: "warning", okLabel: "Undo commit" },
      );
      if (!ok) return;
    }
    await act(() => api.reset(c.parents[0], "soft"));
  }

  // ---- New branch and reset dialogs ----

  let branching = $state<{ from: string; short: string; name: string; busy: boolean } | null>(null);

  async function createBranch() {
    const b = branching;
    if (!b) return;
    b.busy = true;
    try {
      await api.createBranch(b.name.trim(), b.from, true);
      branching = null;
    } catch (e) {
      b.busy = false;
      onError(errorText(e));
    }
    await onChanged();
  }

  let resetting = $state<{ id: string; short: string; summary: string; mode: ResetMode; busy: boolean } | null>(null);
  const RESET_MODES: { mode: ResetMode; label: string; desc: string }[] = [
    { mode: "soft", label: "Keep changes staged", desc: "The changes of the removed commits wait in Staged, ready to commit again." },
    { mode: "mixed", label: "Keep changes unstaged", desc: "The changes of the removed commits stay in your files, not staged." },
    { mode: "hard", label: "Discard everything", desc: "Files are set to this commit. Uncommitted changes are lost too." },
  ];
  /** Resetting moves away from pushed commits: the branch would need a force push. */
  const resetLosesPushed = $derived(!!resetting && !!current?.upstream && rows.find((r) => r.commit.id === headId)?.commit.pushed === true);

  async function doReset() {
    const r = resetting;
    if (!r) return;
    r.busy = true;
    try {
      await api.reset(r.id, r.mode);
      resetting = null;
    } catch (e) {
      r.busy = false;
      onError(errorText(e));
    }
    await onChanged();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && selectedBranch) return onSelectBranch(null);
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const i = commitRows.findIndex((r) => r.commit.id === selectedId);
    const next = commitRows[Math.min(commitRows.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))];
    if (next) {
      selectCommit(next.commit.id);
      document.getElementById(`c-${next.commit.id}`)?.scrollIntoView({ block: "nearest" });
    }
  }
</script>

{#snippet unitySwitch()}
  <div class="switch">
    <button class="ghost tiny" class:active={!showUnityDiff} onclick={() => (showUnityDiff = false)}>Preview</button>
    <button class="ghost tiny" class:active={showUnityDiff} onclick={() => (showUnityDiff = true)}>Diff</button>
  </div>
{/snippet}

{#snippet label(l: Label, onBranch: boolean)}
  {#if l.kind === "branch"}
    <span
      class="ref ref-local branch-ref"
      class:head={l.head}
      class:picked={labelSelected(l)}
      class:faded={highlight && !labelSelected(l)}
      role="button"
      tabindex="-1"
      onclick={() => clickLabel(l)}
      onkeydown={() => {}}
      title={l.head
        ? `${l.name} – your current branch${l.remotes.length ? `, same as ${l.remotes.map((r) => `${r.name}/${l.name}`).join(", ")}` : ""}`
        : l.remotes.length
          ? `${l.name}, same as ${l.remotes.map((r) => `${r.name}/${l.name}`).join(", ")}`
          : `${l.name} – local branch, not on the remote at this commit`}
    >
      <span class="ref-main">
        {#if l.head}<Icon name="check" size={11} />{:else}<Icon name="branch" size={11} />{/if}
        {l.name}
        {#if l.ahead}<span class="ab" title="{l.ahead} commit(s) to push">↑{l.ahead}</span>{/if}
        {#if l.behind}<span class="ab" title="{l.behind} commit(s) to pull">↓{l.behind}</span>{/if}
      </span>
      {#each l.remotes as r (r.name)}
        <span class="ref-remote-part"><ProviderIcon name={r.icon} size={10} />{r.name}</span>
      {/each}
    </span>
  {:else if l.kind === "remote"}
    <span
      class="ref ref-remote branch-ref"
      class:picked={labelSelected(l)}
      class:faded={highlight && !labelSelected(l)}
      role="button"
      tabindex="-1"
      onclick={() => clickLabel(l)}
      onkeydown={() => {}}
      title="{l.remote ? `${l.remote}/` : ''}{l.name} – branch on the remote, no local branch here">
      <span class="ref-main">
        <ProviderIcon name={l.icon} size={10} />
        {#if l.remote}<span class="ref-prefix">{l.remote}/</span>{/if}{l.name}
      </span>
    </span>
  {:else if l.kind === "tag"}
    <span class="ref ref-tag" class:faded={highlight && !onBranch} title="Tag {l.name}"><span class="ref-main"><Icon name="tag" size={11} />{l.name}</span></span>
  {:else}
    <span class="ref ref-detached" class:faded={highlight && !onBranch} title="HEAD is detached: you are on this commit, not on a branch">
      <span class="ref-main">HEAD</span>
    </span>
  {/if}
{/snippet}

{#if menu}
  <ContextMenu {menu} onClose={() => (menu = null)} />
{/if}

{#if branching}
  <Dialog
    title="New branch"
    icon="branch"
    submitLabel="Create & check out"
    busy={branching.busy}
    canSubmit={!!branching.name.trim()}
    onSubmit={createBranch}
    onClose={() => (branching = null)}
  >
    <p>Starts at commit <span class="mono">{branching.short}</span>.</p>
    <label class="field"><span>Name</span><input bind:value={branching.name} placeholder="feature/new-level" spellcheck="false" /></label>
  </Dialog>
{/if}

{#if resetting}
  <Dialog
    title={info.headBranch ? `Reset "${info.headBranch}"` : "Reset"}
    icon="rewind"
    tone={resetting.mode === "hard" || resetLosesPushed ? "danger" : "warn"}
    submitLabel="Reset"
    submitDanger={resetting.mode === "hard"}
    busy={resetting.busy}
    width={520}
    onSubmit={doReset}
    onClose={() => (resetting = null)}
  >
    <p>
      Move <strong>{info.headBranch}</strong> back to <span class="mono">{resetting.short}</span> “{resetting.summary}”.
      Commits after it are no longer on the branch.
    </p>
    {#each RESET_MODES as m (m.mode)}
      <label class="check">
        <input type="radio" name="reset-mode" value={m.mode} bind:group={resetting.mode} />
        <span>{m.label}<small>{m.desc}</small></span>
      </label>
    {/each}
    {#if resetLosesPushed}
      <span class="note warn-note">Some of these commits are already pushed. To change the remote too you would need to force push, and people who pulled them keep them.</span>
    {/if}
  </Dialog>
{/if}

<div class="history">
  <div class="local-bar">
    <span class="where" class:detached={info.isDetached}>
      {#if info.isDetached}
        <Icon name="alert" size={13} />
        Detached HEAD{#if headId}&nbsp;at <span class="mono">{headId.slice(0, 7)}</span>{/if}
      {:else}
        <Icon name="branch" size={13} />
        <strong>{info.headBranch ?? "—"}</strong>
      {/if}
    </span>
    {#if current?.upstream}
      <span class="dim track" title="Tracks {current.upstream}">
        →
        {#if upstreamRemote}<ProviderIcon name={upstreamRemote.icon} size={12} />{/if}
        {current.upstream}
      </span>
      {#if current.ahead || current.behind}
        {#if current.ahead}<span class="chip push" title="Commits only on this computer">↑ {current.ahead} to push</span>{/if}
        {#if current.behind}<span class="chip pull" title="Commits on the remote you do not have yet">↓ {current.behind} to pull</span>{/if}
      {:else}
        <span class="chip ok" title="Your branch and {current.upstream} point at the same commit"><Icon name="check" size={11} />Up to date</span>
      {/if}
    {:else if !info.isDetached && remotes.length}
      <span class="chip dim" title="This branch has not been pushed yet">Not on the remote</span>
    {/if}
    {#if status.length}
      <button class="chip changes" title="Open the Changes tab" onclick={onOpenChanges}>
        {status.length} uncommitted {status.length === 1 ? "change" : "changes"}
      </button>
    {/if}
    {#if info.state}
      <span class="chip warn">{STATE_LABEL[info.state] ?? `${info.state} in progress`}</span>
    {/if}
    <span class="spacer"></span>
    {#if mainRemote}
      <span class="remote dim" title="{mainRemote.name}: {mainRemote.url}">
        <ProviderIcon name={mainRemote.icon} size={14} />
        <span class="remote-addr">{remoteAddress(mainRemote)}</span>
      </span>
    {:else}
      <span class="remote dim" title="No remote configured"><ProviderIcon name="git" size={14} />Local only</span>
    {/if}
  </div>
  <div class="list" tabindex="0" role="listbox" onkeydown={onKey}>
    {#each rows as row, i (row.commit.id)}
      {#if row.commit.id === WORKTREE_ID}
        <div
          class="row worktree"
          class:dimmed={highlight && !highlight.commits.has(WORKTREE_ID)}
          role="option"
          aria-selected="false"
          tabindex="-1"
          title="Open the Changes tab to review and commit"
          onclick={onOpenChanges}
          onkeydown={() => {}}
        >
          <span class="push-dot"></span>
          <GraphCell {row} {lanes} worktree lit={highlight?.segs[i]} />
          <div class="summary">
            <span class="text">Uncommitted changes</span>
            {#if changeSummary.conflicted}<span class="count-chip conflicted">{changeSummary.conflicted} conflicted</span>{/if}
            {#if changeSummary.staged}<span class="count-chip staged">{changeSummary.staged} staged</span>{/if}
            {#if changeSummary.modified}<span class="count-chip modified">{changeSummary.modified} changed</span>{/if}
            {#if changeSummary.added}<span class="count-chip added">{changeSummary.added} new</span>{/if}
          </div>
          <span class="author dim"></span>
          <span class="date dim">now</span>
          <span class="sha dim mono"></span>
        </div>
      {:else}
        <div
          id="c-{row.commit.id}"
          class="row"
          class:selected={row.commit.id === selectedId}
          class:unpushed={!row.commit.pushed}
          class:is-head={row.commit.id === headId}
          class:dimmed={highlight && !highlight.commits.has(row.commit.id)}
          class:ahead={!highlight && isAhead(i)}
          role="option"
          aria-selected={row.commit.id === selectedId}
          tabindex="-1"
          onclick={() => selectCommit(row.commit.id)}
          oncontextmenu={(e) => commitMenu(e, row.commit)}
          onkeydown={() => {}}
        >
          <span class="push-dot" title={row.commit.pushed ? undefined : "Not pushed yet"}></span>
          <GraphCell
            {row}
            {lanes}
            head={row.commit.id === headId}
            dashed={dashedRows.has(i)}
            lit={highlight?.segs[i]}
            dim={!!highlight && !highlight.commits.has(row.commit.id)}
          />
          <div class="summary">
            {#each labelsOf(row.commit) as l}
              {@render label(l, !!highlight?.commits.has(row.commit.id))}
            {/each}
            <span class="text">{row.commit.summary}</span>
          </div>
          <span class="author dim" title="{row.commit.author.name} <{row.commit.author.email}>">
            <Avatar name={row.commit.author.name} email={row.commit.author.email} size={18} />
            <span class="author-name">{row.commit.author.name}</span>
          </span>
          <span class="date dim" title={new Date(row.commit.author.time * 1000).toLocaleString()}>
            {relativeTime(row.commit.author.time)}
          </span>
          <span class="sha dim mono">{row.commit.shortId}</span>
        </div>
      {/if}
    {:else}
      <div class="dim empty">No commits yet</div>
    {/each}
  </div>

  <div class="details">
    {#if details}
      <div class="meta">
        {#if !details.commit.pushed}
          <div class="unpushed-note"><span class="push-dot"></span>Not pushed yet – only on this computer</div>
        {/if}
        <div class="tags">
          {#each selectedTags as t (t.name)}
            <span class="ref ref-tag">
              #{t.name}
              <button class="tag-x" title="Delete tag" aria-label="Delete tag {t.name}" onclick={() => deleteTag(t.name)}>×</button>
            </span>
          {/each}
          {#if !tagging}
            <button class="add-tag" title="Tag this commit (or right-click it in the list)" onclick={startTag}>+ Tag</button>
          {/if}
        </div>
        {#if tagging}
          <form
            class="tag-form"
            onsubmit={(e) => {
              e.preventDefault();
              createTag();
            }}
            onkeydown={(e) => e.key === "Escape" && (tagging = false)}
          >
            <span class="hash">#</span>
            <!-- svelte-ignore a11y_autofocus -->
            <input class="tag-name" placeholder="v1.0.0" bind:value={tagName} autofocus disabled={tagBusy} />
            <input class="tag-msg" placeholder="Message (optional)" bind:value={tagMessage} disabled={tagBusy} />
            {#if canPush}
              <label class="dim"><input type="checkbox" bind:checked={tagPush} disabled={tagBusy} /> Push</label>
            {/if}
            <button type="submit" disabled={!tagName.trim() || tagBusy}>{tagBusy ? "Tagging…" : "Create"}</button>
            <button type="button" class="ghost" onclick={() => (tagging = false)} disabled={tagBusy}>Cancel</button>
          </form>
        {/if}
        <div class="message">{details.commit.message.trim()}</div>
        <div class="dim who">
          <Avatar name={details.commit.author.name} email={details.commit.author.email} size={22} />
          <span>
            {details.commit.author.name} &lt;{details.commit.author.email}&gt; ·
            {new Date(details.commit.author.time * 1000).toLocaleString()}
          </span>
        </div>
        <div class="dim mono small">
          {details.commit.id}
          {#if details.commit.parents.length}
            · parents {details.commit.parents.map((p) => p.slice(0, 7)).join(", ")}
          {/if}
        </div>
      </div>
    {:else if rows.length}
      <div class="meta head-note dim">
        {mode === "tree"
          ? "Showing the files at HEAD – select a commit to see the project at that point"
          : "Select a commit to see its changes"}
      </div>
    {/if}
    {#if rows.length}
      <div class="split">
        <div class="side">
          <div class="mode" role="tablist">
            <button
              role="tab"
              class:active={mode === "changes"}
              aria-selected={mode === "changes"}
              onclick={() => setMode("changes")}
            >
              <Icon name="changes" size={13} />Changes
              {#if details}<span class="count">{details.files.length}</span>{/if}
            </button>
            <button
              role="tab"
              class:active={mode === "tree"}
              aria-selected={mode === "tree"}
              onclick={() => setMode("tree")}
            >
              <Icon name="tree" size={13} />All files
            </button>
          </div>
          <div class="side-body">
            {#if mode === "changes"}
              <ul class="files">
                {#each details?.files ?? [] as f (f.path)}
                  <li
                    class:selected={f.path === selectedFile}
                    onclick={() => selectFile(f.path)}
                    oncontextmenu={(e) => {
                      selectFile(f.path);
                      fileMenu(e, f.path, f.kind);
                    }}
                  >
                    <span class="kind kind-{f.kind}">{KIND_LETTER[f.kind]}</span>
                    <span class="path" title={f.path}>{f.path}</span>
                  </li>
                {:else}
                  <li class="dim">{details ? "No file changes" : "No commit selected"}</li>
                {/each}
              </ul>
            {:else}
              <FileTree
                commitId={treeCommit}
                {changed}
                selected={treeFile}
                bind:expanded={treeExpanded}
                onSelect={openTreeFile}
                onContextMenu={(e, path) => {
                  openTreeFile(path);
                  fileMenu(e, path, null);
                }}
                {onError}
              />
            {/if}
          </div>
        </div>
        <div class="diff-pane">
          {#if mode === "changes"}
            {#if details && unrealFile && selectedId && previewKind(unrealFile.path) === "touchdesigner"}
              <ToeView
                path={unrealFile.path}
                oldPath={unrealFile.oldPath}
                kind={unrealFile.kind}
                before={unrealFile.kind === "added" ? null : { kind: "commit", id: `${selectedId}^`, path: unrealFile.oldPath ?? unrealFile.path }}
                after={unrealFile.kind === "deleted" ? null : { kind: "commit", id: selectedId, path: unrealFile.path }}
              />
            {:else if details && unrealFile && selectedId}
              <UnrealAssetView
                path={unrealFile.path}
                oldPath={unrealFile.oldPath}
                kind={unrealFile.kind}
                before={unrealFile.kind === "added" ? null : { kind: "commit", id: `${selectedId}^`, path: unrealFile.oldPath ?? unrealFile.path }}
                after={unrealFile.kind === "deleted" ? null : { kind: "commit", id: selectedId, path: unrealFile.path }}
              />
            {:else if details && unityFile && selectedId && !showUnityDiff}
              <UnityScenePreview
                path={unityFile.path}
                oldPath={unityFile.oldPath}
                kind={unityFile.kind}
                before={unityFile.kind === "added" ? null : { kind: "commit", id: `${selectedId}^`, path: unityFile.oldPath ?? unityFile.path }}
                after={unityFile.kind === "deleted" ? null : { kind: "commit", id: selectedId, path: unityFile.path }}
                actions={unitySwitch}
              />
            {:else if details}
              <DiffView {diff} loading={diffLoading} actions={unityFile ? unitySwitch : undefined} />
            {:else}
              <div class="dim empty">
                Select a commit, or browse the project in <button class="link" onclick={() => setMode("tree")}>All files</button>
              </div>
            {/if}
          {:else}
            <FileContentView file={content} commitId={treeCommit} loading={contentLoading} />
          {/if}
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .switch {
    display: flex;
    gap: 2px;
  }
  .switch .active {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .warn-note {
    color: var(--modified) !important;
  }
  .history {
    display: flex;
    flex-direction: column;
    height: 100%;
  }
  .list {
    flex: 0 0 45%;
    overflow: auto;
    border-bottom: 1px solid var(--border);
    outline: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 10px;
    height: 26px;
    padding: 0 10px 0 6px;
    cursor: default;
    white-space: nowrap;
  }
  .push-dot {
    width: 8px;
    height: 8px;
    flex: none;
    margin-right: -4px;
    border-radius: 50%;
  }
  .unpushed .push-dot {
    background: var(--unpushed);
    box-shadow: 0 0 0 3px rgba(77, 148, 255, 0.18);
  }
  .unpushed .text {
    color: #fff;
    font-weight: 500;
  }
  .row:hover {
    background: var(--bg-2);
  }
  .row.selected {
    background: var(--selection);
  }
  .summary {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 5px;
    overflow: hidden;
    /* Room for the .picked ring (2px box-shadow), which overflow would otherwise clip:
       full row height above and below, 2px on the left. */
    align-self: stretch;
    padding-left: 2px;
    margin-left: -2px;
  }
  .text {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ref {
    font-size: 11px;
    line-height: 16px;
    padding: 0 6px;
    border-radius: 4px;
    border: 1px solid var(--border);
    flex: none;
  }
  /* Row labels: a main part plus optional attached remote parts, one outline. */
  .summary .ref {
    display: inline-flex;
    align-items: stretch;
    padding: 0;
    overflow: hidden;
  }
  .ref-main,
  .ref-remote-part {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0 6px;
  }
  .ref-remote-part {
    border-left: 1px solid rgba(179, 134, 240, 0.45);
    background: rgba(179, 134, 240, 0.15);
    color: var(--text-dim);
    gap: 3px;
    padding: 0 5px;
  }
  .ref-prefix {
    color: var(--text-dim);
    margin-right: -4px;
  }
  .ab {
    font-size: 10px;
    font-weight: 700;
    color: var(--unpushed);
  }
  .ref-local {
    background: var(--accent-soft);
    border-color: rgba(255, 255, 255, 0.3);
  }
  /* The checked-out branch: solid, like the current item in a list. */
  .ref-local.head {
    font-weight: 700;
    border-color: var(--accent);
  }
  .ref-local.head .ref-main {
    background: var(--accent);
    color: var(--accent-fg);
  }
  .ref-local.head .ab {
    color: #1f5fc4;
  }
  .ref-remote {
    background: rgba(179, 134, 240, 0.15);
    border-color: rgba(179, 134, 240, 0.45);
  }
  .ref-tag {
    background: #f0a531;
    border-color: #f0a531;
    color: #2a1a00;
    font-weight: 600;
  }
  .ref-detached {
    background: rgba(229, 96, 90, 0.18);
    border-color: var(--deleted);
    color: var(--deleted);
    font-weight: 700;
  }
  .row.is-head .text {
    font-weight: 600;
    color: #fff;
  }
  .row.worktree {
    cursor: pointer;
  }
  /* A branch is selected: labels can be clicked; other branches and commits go grey. */
  .branch-ref {
    cursor: pointer;
  }
  .ref.picked {
    box-shadow: 0 0 0 2px var(--accent);
  }
  .ref.faded {
    filter: grayscale(1);
    opacity: 0.45;
  }
  .ref.faded:hover {
    opacity: 0.8;
  }
  .row.dimmed .text,
  .row.dimmed .author,
  .row.dimmed .date,
  .row.dimmed .sha,
  .row.dimmed .push-dot,
  .row.dimmed .count-chip {
    opacity: 0.35;
  }
  .row.dimmed .text {
    color: var(--text-dim);
    font-weight: 400;
  }
  /* Commits newer than HEAD that the checkout does not have yet: lighter grey. */
  .row.ahead .text {
    color: var(--text-dim);
    font-weight: 400;
  }
  .row.ahead .text,
  .row.ahead .author,
  .row.ahead .date,
  .row.ahead .sha,
  .row.ahead .push-dot,
  .row.ahead :global(.graph) {
    opacity: 0.5;
  }
  .row.ahead .summary :global(.ref) {
    opacity: 0.7;
  }
  .row.ahead:hover .text,
  .row.ahead.selected .text {
    opacity: 0.8;
  }
  .row.worktree .text {
    font-style: italic;
    font-weight: 600;
    color: var(--text);
  }
  .count-chip {
    flex: none;
    font-size: 11px;
    padding: 0 6px;
    border-radius: 8px;
    background: var(--bg-3);
  }
  .count-chip.staged {
    color: var(--added);
  }
  .count-chip.modified {
    color: var(--modified);
  }
  .count-chip.added {
    color: var(--text-dim);
  }
  .count-chip.conflicted {
    color: var(--deleted);
    font-weight: 600;
  }
  .local-bar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: 32px;
    padding: 0 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-2);
    font-size: 12px;
    white-space: nowrap;
  }
  .where,
  .track,
  .remote {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .where.detached {
    color: var(--deleted);
    font-weight: 600;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 11px;
    padding: 1px 7px;
    border-radius: 9px;
    border: 1px solid var(--border);
    background: var(--bg);
  }
  .chip.push {
    color: var(--unpushed);
    border-color: rgba(77, 148, 255, 0.45);
  }
  .chip.pull {
    color: var(--modified);
    border-color: rgba(227, 179, 65, 0.45);
  }
  .chip.ok {
    color: var(--added);
  }
  .chip.changes {
    color: var(--modified);
    cursor: pointer;
  }
  .chip.changes:hover {
    border-color: var(--border-hover);
  }
  .chip.warn {
    color: var(--deleted);
    border-color: rgba(229, 96, 90, 0.45);
  }
  .spacer {
    flex: 1;
  }
  .remote {
    min-width: 0;
  }
  .remote-addr {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .who {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .tags {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .tags .ref {
    display: inline-flex;
    align-items: center;
    gap: 4px;
  }
  .tag-x {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    opacity: 0.55;
    font-size: 12px;
    line-height: 1;
  }
  .tag-x:hover {
    opacity: 1;
  }
  .add-tag {
    font-size: 11px;
    padding: 0 6px;
    border-radius: 4px;
    border: 1px dashed rgba(240, 165, 49, 0.6);
    background: none;
    color: #f0a531;
  }
  .add-tag:hover {
    background: rgba(240, 165, 49, 0.12);
  }
  .tag-form {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .hash {
    color: #f0a531;
    font-weight: 700;
  }
  .tag-name {
    width: 140px;
  }
  .tag-msg {
    flex: 1;
    min-width: 0;
  }
  .tag-form label {
    display: flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    white-space: nowrap;
  }
  .author {
    width: 160px;
    flex: none;
    display: flex;
    align-items: center;
    gap: 6px;
    overflow: hidden;
  }
  .author-name {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .date {
    width: 100px;
  }
  .sha {
    width: 60px;
    font-size: 12px;
  }
  .details {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .meta {
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 160px;
    overflow: auto;
  }
  .unpushed-note {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: 12px;
    color: var(--unpushed);
  }
  .unpushed-note .push-dot {
    margin: 0;
    background: var(--unpushed);
  }
  .message {
    white-space: pre-wrap;
    font-weight: 500;
  }
  .small {
    font-size: 11px;
  }
  .split {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .side {
    width: 300px;
    flex: none;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    background: var(--bg-2);
  }
  .mode {
    display: flex;
    gap: 2px;
    margin: 6px 8px;
    padding: 2px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
  }
  .mode button {
    flex: 1;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 3px 8px;
    border: none;
    border-radius: 4px;
    background: none;
    color: var(--text-dim);
    font-size: 12px;
    font-weight: 600;
  }
  .mode button:hover {
    color: var(--text);
  }
  .mode button.active {
    background: var(--bg-3);
    color: var(--text);
  }
  .count {
    font-size: 11px;
    font-weight: 500;
    color: var(--text-dim);
  }
  .side-body {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 4px 0;
  }
  .files li {
    display: flex;
    gap: 6px;
    padding: 3px 10px;
    cursor: default;
  }
  .files li:hover {
    background: var(--bg-3);
  }
  .files li.selected {
    background: var(--selection);
  }
  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .diff-pane {
    flex: 1;
    min-width: 0;
  }
  .head-note {
    font-size: 12px;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--text);
    text-decoration: underline;
    font: inherit;
  }
  .empty {
    padding: 24px;
    text-align: center;
  }
</style>
