<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import {
    api,
    errorText,
    KIND_LETTER,
    type ChangeKind,
    type FileDiff,
    type RepoInfo,
    type StatusEntry,
  } from "./api";
  import DiffView from "./DiffView.svelte";

  let {
    info,
    status,
    onChanged,
    onError,
  }: {
    info: RepoInfo;
    status: StatusEntry[];
    onChanged: () => Promise<void>;
    onError: (msg: string) => void;
  } = $props();

  type ListKey = "unstaged" | "staged";
  type Move = "stage" | "unstage";
  /** One queued stage/unstage call; shared by every path it moves. */
  type MoveOp = { move: Move; done: boolean };
  type Row = { path: string; oldPath: string | null; kind: ChangeKind; moving: boolean };

  // Selection lives in one list at a time. `anchor` is where Shift+click ranges
  // start; `focusPath` is the last clicked file, whose diff is shown.
  let selList = $state<ListKey>("unstaged");
  let selPaths = $state<string[]>([]);
  let anchor = $state<string | null>(null);
  let focusPath = $state<string | null>(null);
  let hoverList = $state<ListKey | null>(null);
  let diff = $state<FileDiff | null>(null);
  let diffLoading = $state(false);
  let message = $state("");
  let amend = $state(false);
  let busyCount = $state(0);
  const busy = $derived(busyCount > 0);

  // Files being staged/unstaged. They are shown in their target list right away
  // (animated) and stay there until the status refresh after the queue drains.
  let pending = $state(new Map<string, MoveOp>());

  // Every git operation runs through one serial queue, so a long stage never
  // blocks the UI and two operations never fight over the index lock.
  let queue: Promise<void> = Promise.resolve();
  let outstanding = 0;

  function enqueue(op: () => Promise<void>) {
    outstanding++;
    queue = queue.then(op).then(async () => {
      if (--outstanding === 0) await settle();
    });
  }

  /** Re-reads the status, then drops the overlay for operations that finished. */
  async function settle() {
    const finished = new Set([...pending.values()].filter((o) => o.done));
    await onChanged().catch(() => {});
    if (finished.size) pending = new Map([...pending].filter(([, o]) => !finished.has(o)));
  }

  function move(kind: Move, paths: string[]) {
    paths = paths.filter((p) => !pending.has(p));
    if (!paths.length) return;
    const op: MoveOp = { move: kind, done: false };
    const next = new Map(pending);
    for (const p of paths) next.set(p, op);
    pending = next;
    enqueue(async () => {
      try {
        await (kind === "stage" ? api.stage(paths) : api.unstage(paths));
        op.done = true;
      } catch (e) {
        onError(errorText(e));
        pending = new Map([...pending].filter(([, o]) => o !== op));
      }
    });
  }

  /** Commit, discard: queued like the rest, and they lock the buttons while running. */
  function run(op: () => Promise<unknown>) {
    busyCount++;
    enqueue(async () => {
      try {
        await op();
      } catch (e) {
        onError(errorText(e));
      } finally {
        busyCount--;
      }
    });
  }

  const asStaged = (k: ChangeKind): ChangeKind => (k === "untracked" ? "added" : k);
  const asUnstaged = (k: ChangeKind): ChangeKind => (k === "added" ? "untracked" : k);

  const unstaged = $derived.by(() => {
    const rows: Row[] = [];
    for (const e of status) {
      const op = pending.get(e.path);
      if (op?.move === "stage") continue;
      if (e.unstaged) rows.push({ path: e.path, oldPath: null, kind: e.unstaged, moving: !!op });
      else if (op && e.staged) rows.push({ path: e.path, oldPath: null, kind: asUnstaged(e.staged), moving: true });
    }
    return rows;
  });
  const staged = $derived.by(() => {
    const rows: Row[] = [];
    for (const e of status) {
      const op = pending.get(e.path);
      if (op?.move === "unstage") continue;
      if (e.staged) rows.push({ path: e.path, oldPath: e.oldPath, kind: e.staged, moving: !!op });
      else if (op && e.unstaged) rows.push({ path: e.path, oldPath: null, kind: asStaged(e.unstaged), moving: true });
    }
    return rows;
  });
  const listOf = (k: ListKey) => (k === "staged" ? staged : unstaged);
  const movingInto = (k: ListKey) => listOf(k).filter((r) => r.moving).length;
  const stagingCount = $derived(movingInto("staged"));
  const unstagingCount = $derived(movingInto("unstaged"));
  const idle = (rows: Row[]) => rows.filter((r) => !r.moving).map((r) => r.path);

  // The selected paths that still exist in their list, in list order.
  const selection = $derived.by(() => {
    const set = new Set(selPaths);
    return listOf(selList).filter((r) => set.has(r.path)).map((r) => r.path);
  });
  const selSet = $derived(new Set(selection));
  const shownPath = $derived(
    focusPath && selSet.has(focusPath) ? focusPath : (selection[selection.length - 1] ?? null),
  );

  function isSelected(k: ListKey, path: string) {
    return selList === k && selSet.has(path);
  }

  function selectOnly(k: ListKey, path: string) {
    selList = k;
    selPaths = [path];
    anchor = focusPath = path;
  }

  function select(ev: MouseEvent, k: ListKey, path: string) {
    if (suppressClick) return;
    const additive = ev.ctrlKey || ev.metaKey;
    if (k !== selList) return selectOnly(k, path);
    if (ev.shiftKey) {
      const paths = listOf(k).map((r) => r.path);
      const from = anchor ? paths.indexOf(anchor) : -1;
      const to = paths.indexOf(path);
      const range = from < 0 ? [path] : paths.slice(Math.min(from, to), Math.max(from, to) + 1);
      selPaths = additive ? [...new Set([...selection, ...range])] : range;
      if (from < 0) anchor = path;
      focusPath = path;
    } else if (additive) {
      selPaths = selSet.has(path) ? selection.filter((p) => p !== path) : [...selection, path];
      anchor = focusPath = path;
    } else {
      selectOnly(k, path);
    }
  }

  // A row button acts on the whole selection when its row is part of it.
  function targets(k: ListKey, path: string) {
    return isSelected(k, path) ? selection : [path];
  }

  function clearSelection() {
    selPaths = [];
    anchor = focusPath = null;
  }

  /** A click on the list background (not on a file row) deselects. */
  function onListClick(ev: MouseEvent) {
    if (suppressClick || ev.ctrlKey || ev.metaKey || ev.shiftKey) return;
    const row = (ev.target as HTMLElement).closest("li");
    if (!row || row.classList.contains("empty")) clearSelection();
  }

  function selectAll(k: ListKey) {
    const paths = listOf(k).map((r) => r.path);
    if (k !== selList || !focusPath || !paths.includes(focusPath)) focusPath = paths[0] ?? null;
    selList = k;
    selPaths = paths;
    anchor = paths[0] ?? null;
  }

  // ---- Drag and drop (pointer based; the WebView's native DnD is reserved for OS file drops).
  let drag = $state<{ from: ListKey; paths: string[]; x: number; y: number } | null>(null);
  let dropTarget = $state<ListKey | null>(null);
  let suppressClick = false;
  let endDrag: (() => void) | null = null;

  function listAt(x: number, y: number): ListKey | null {
    const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-list]");
    return (el?.dataset.list as ListKey | undefined) ?? null;
  }

  function onRowDown(ev: PointerEvent, k: ListKey, row: Row) {
    if (ev.button !== 0 || ev.shiftKey || ev.ctrlKey || ev.metaKey || row.moving) return;
    if ((ev.target as HTMLElement).closest("button")) return;
    const sx = ev.clientX;
    const sy = ev.clientY;

    const onMove = (e: PointerEvent) => {
      if (!drag) {
        if (Math.hypot(e.clientX - sx, e.clientY - sy) < 5) return;
        if (!isSelected(k, row.path)) selectOnly(k, row.path);
        const moving = new Set(listOf(k).filter((r) => r.moving).map((r) => r.path));
        drag = { from: k, paths: selection.filter((p) => !moving.has(p)), x: e.clientX, y: e.clientY };
      }
      drag.x = e.clientX;
      drag.y = e.clientY;
      const over = listAt(e.clientX, e.clientY);
      dropTarget = over && over !== drag.from ? over : null;
    };
    const finish = (drop: boolean) => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      endDrag = null;
      if (drag) {
        if (drop && dropTarget) move(dropTarget === "staged" ? "stage" : "unstage", drag.paths);
        // Swallow the click that follows the pointerup of a drag.
        suppressClick = true;
        setTimeout(() => (suppressClick = false));
      }
      drag = null;
      dropTarget = null;
    };
    const onUp = () => finish(true);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    endDrag = () => finish(false);
  }

  function onWindowKey(e: KeyboardEvent) {
    if (e.key === "Escape" && endDrag) {
      e.preventDefault();
      endDrag();
      return;
    }
    const t = e.target as HTMLElement | null;
    if (t && (t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT", "BUTTON"].includes(t.tagName))) return;
    if (e.key === "Escape" && selPaths.length) {
      e.preventDefault();
      clearSelection();
    } else if (e.key.toLowerCase() === "a" && (e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      selectAll(hoverList ?? "unstaged");
    } else if (e.key === "Enter" && !e.ctrlKey && !e.metaKey && !e.altKey && selection.length) {
      e.preventDefault();
      move(selList === "unstaged" ? "stage" : "unstage", selection);
    }
  }

  // Reload the diff whenever the shown file or the status (file contents) changes.
  $effect(() => {
    const path = shownPath;
    const isStaged = selList === "staged";
    void status; // re-run on every status refresh, not only when the path changes
    if (!path) {
      diff = null;
      return;
    }
    let cancelled = false;
    diffLoading = diff === null;
    api
      .workingFileDiff(path, isStaged)
      .then((d) => !cancelled && (diff = d))
      .catch((e) => !cancelled && onError(errorText(e)))
      .finally(() => !cancelled && (diffLoading = false));
    return () => (cancelled = true);
  });

  async function discard(paths: string[]) {
    paths = paths.filter((p) => !pending.has(p));
    if (!paths.length) return;
    const ok = await ask(
      `Discard changes in ${paths.length === 1 ? paths[0] : `${paths.length} files`}?\nThis cannot be undone.`,
      { title: "Discard changes", kind: "warning" },
    );
    if (ok) run(() => api.discard(paths));
  }

  function commit() {
    const msg = message;
    const isAmend = amend;
    run(async () => {
      await api.commit(msg, isAmend);
      message = "";
      amend = false;
    });
  }

  async function toggleAmend() {
    // Pre-fill the last commit message when starting an amend.
    if (amend && !message.trim() && info.headCommit) {
      const d = await api.commitDetails(info.headCommit);
      message = d.commit.message.trim();
    }
  }

  function onCommitKey(e: KeyboardEvent) {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && canCommit) commit();
  }

  const canCommit = $derived(!busy && message.trim().length > 0 && (staged.length > 0 || amend));
  const plural = (n: number) => `${n.toLocaleString()} file${n === 1 ? "" : "s"}`;
</script>

<svelte:window onkeydown={onWindowKey} />

{#snippet progress(text: string)}
  <div class="progress" role="status">
    <span class="spin"></span>
    <span>{text}</span>
    <span class="bar"></span>
  </div>
{/snippet}

<div class="changes" class:dragging={!!drag}>
  <div class="files">
    <section
      role="group"
      data-list="unstaged"
      class:drop-target={dropTarget === "unstaged"}
      onmouseenter={() => (hoverList = "unstaged")}
      onmouseleave={() => (hoverList = null)}
    >
      <div class="pane-title">
        Unstaged <span class="count">{unstaged.length}</span>
        <span class="spacer"></span>
        <button class="ghost small" disabled={busy || !idle(unstaged).length}
          onclick={() => discard(idle(unstaged))}>Discard all</button>
        <button class="small" disabled={!idle(unstaged).length}
          onclick={() => move("stage", idle(unstaged))}>Stage all</button>
      </div>
      {#if unstagingCount}{@render progress(`Unstaging ${plural(unstagingCount)}…`)}{/if}
      <ul onclick={onListClick}>
        {#each unstaged as r (r.path)}
          <li
            class:selected={isSelected("unstaged", r.path)}
            class:moving={r.moving}
            class:from-below={r.moving}
            onpointerdown={(ev) => onRowDown(ev, "unstaged", r)}
            onclick={(ev) => select(ev, "unstaged", r.path)}
            ondblclick={() => !r.moving && move("stage", [r.path])}
          >
            <span class="kind kind-{r.kind}">{KIND_LETTER[r.kind]}</span>
            <span class="path" title={r.path}>{r.path}</span>
            {#if r.moving}
              <span class="spin" title="Unstaging…"></span>
            {:else}
              <button class="ghost small row-btn" title="Discard"
                onclick={(ev) => { ev.stopPropagation(); discard(targets("unstaged", r.path)); }}>↺</button>
              <button class="ghost small row-btn" title="Stage"
                onclick={(ev) => { ev.stopPropagation(); move("stage", targets("unstaged", r.path)); }}>+</button>
            {/if}
          </li>
        {:else}
          <li class="dim empty">{dropTarget === "unstaged" ? "Drop to unstage" : "Working tree clean"}</li>
        {/each}
      </ul>
    </section>

    <section
      role="group"
      data-list="staged"
      class:drop-target={dropTarget === "staged"}
      onmouseenter={() => (hoverList = "staged")}
      onmouseleave={() => (hoverList = null)}
    >
      <div class="pane-title">
        Staged <span class="count">{staged.length}</span>
        <span class="spacer"></span>
        <button class="small" disabled={!idle(staged).length}
          onclick={() => move("unstage", idle(staged))}>Unstage all</button>
      </div>
      {#if stagingCount}{@render progress(`Staging ${plural(stagingCount)}…`)}{/if}
      <ul onclick={onListClick}>
        {#each staged as r (r.path)}
          <li
            class:selected={isSelected("staged", r.path)}
            class:moving={r.moving}
            class:from-above={r.moving}
            onpointerdown={(ev) => onRowDown(ev, "staged", r)}
            onclick={(ev) => select(ev, "staged", r.path)}
            ondblclick={() => !r.moving && move("unstage", [r.path])}
          >
            <span class="kind kind-{r.kind}">{KIND_LETTER[r.kind]}</span>
            <span class="path" title={r.path}>{r.oldPath ? `${r.oldPath} → ` : ""}{r.path}</span>
            {#if r.moving}
              <span class="spin" title="Staging…"></span>
            {:else}
              <button class="ghost small row-btn" title="Unstage"
                onclick={(ev) => { ev.stopPropagation(); move("unstage", targets("staged", r.path)); }}>−</button>
            {/if}
          </li>
        {:else}
          <li class="dim empty">{dropTarget === "staged" ? "Drop to stage" : "Nothing staged"}</li>
        {/each}
      </ul>
    </section>

    <div class="commit-box">
      <textarea
        rows="4"
        placeholder="Commit message (Ctrl+Enter to commit)"
        bind:value={message}
        onkeydown={onCommitKey}
      ></textarea>
      <div class="commit-actions">
        <label class="dim">
          <input type="checkbox" bind:checked={amend} onchange={toggleAmend} disabled={info.isUnborn} />
          Amend last commit
        </label>
        <button class="primary" disabled={!canCommit} onclick={commit}>
          {amend ? "Amend" : `Commit${staged.length ? ` ${plural(staged.length)}` : ""}`}
        </button>
      </div>
    </div>
  </div>

  <div class="diff-pane">
    <DiffView {diff} loading={diffLoading} />
  </div>
</div>

{#if drag && drag.paths.length}
  <div class="drag-ghost" class:can-drop={!!dropTarget} style="left: {drag.x + 14}px; top: {drag.y + 10}px">
    <span class="drag-count">{drag.paths.length.toLocaleString()}</span>
    {drag.paths.length === 1 ? drag.paths[0].split("/").pop() : "files"}
    {#if dropTarget}<span class="dim">→ {dropTarget === "staged" ? "stage" : "unstage"}</span>{/if}
  </div>
{/if}

<style>
  .changes {
    display: flex;
    height: 100%;
  }
  .changes.dragging,
  .changes.dragging * {
    cursor: grabbing !important;
  }
  .files {
    width: 360px;
    flex: none;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    background: var(--bg-2);
  }
  section {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-bottom: 1px solid var(--border);
    position: relative;
    transition: background 0.12s;
  }
  section.drop-target {
    background: var(--accent-soft);
  }
  section.drop-target::after {
    content: "";
    position: absolute;
    inset: 3px;
    border: 1px dashed var(--border-hover);
    border-radius: 6px;
    pointer-events: none;
  }
  .count {
    background: var(--bg-3);
    border-radius: 8px;
    padding: 0 6px;
  }
  .spacer {
    flex: 1;
  }
  button.small {
    padding: 1px 8px;
    font-size: 11px;
    text-transform: none;
    letter-spacing: 0;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 0 6px;
    overflow: auto;
    flex: 1;
  }
  li {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px 10px;
    cursor: default;
    user-select: none;
  }
  li:hover {
    background: var(--bg-3);
  }
  li.selected {
    background: var(--selection);
  }
  li.empty {
    justify-content: center;
    padding: 16px;
  }
  .path {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .row-btn {
    visibility: hidden;
    padding: 0 6px;
  }
  li:hover .row-btn {
    visibility: visible;
  }

  /* Files on their way into this list: slide in, then shimmer until git is done. */
  li.moving {
    position: relative;
    overflow: hidden;
    color: var(--text-dim);
  }
  li.moving::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, transparent, rgba(255, 255, 255, 0.07), transparent);
    transform: translateX(-100%);
    animation: sweep 1.4s ease-in-out infinite;
    pointer-events: none;
  }
  li.from-above {
    animation: arrive-down 0.25s ease-out;
  }
  li.from-below {
    animation: arrive-up 0.25s ease-out;
  }
  @keyframes sweep {
    to {
      transform: translateX(100%);
    }
  }
  @keyframes arrive-down {
    from {
      opacity: 0;
      transform: translateY(-8px);
    }
  }
  @keyframes arrive-up {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }

  .spin {
    flex: none;
    width: 10px;
    height: 10px;
    margin: 0 4px;
    border: 1.5px solid var(--border-hover);
    border-top-color: var(--text);
    border-radius: 50%;
    animation: spin 0.7s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .progress {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px 6px;
    font-size: 11px;
    color: var(--text-dim);
  }
  .progress .spin {
    margin: 0;
  }
  .progress .bar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 2px;
    overflow: hidden;
    background: var(--bg-3);
  }
  .progress .bar::before {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    width: 30%;
    background: var(--text);
    opacity: 0.6;
    animation: indeterminate 1.1s ease-in-out infinite;
  }
  @keyframes indeterminate {
    from {
      left: -30%;
    }
    to {
      left: 100%;
    }
  }

  .drag-ghost {
    position: fixed;
    z-index: 1000;
    pointer-events: none;
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 280px;
    padding: 4px 10px 4px 4px;
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    background: var(--bg-3);
    border: 1px solid var(--border-hover);
    border-radius: 6px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.5);
    opacity: 0.85;
    transition: opacity 0.1s;
  }
  .drag-ghost.can-drop {
    opacity: 1;
  }
  .drag-count {
    min-width: 18px;
    padding: 0 5px;
    text-align: center;
    border-radius: 4px;
    background: var(--accent);
    color: var(--accent-fg);
    font-weight: 600;
  }

  .commit-box {
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  textarea {
    resize: vertical;
    min-height: 70px;
  }
  .commit-actions {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  label {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .diff-pane {
    flex: 1;
    min-width: 0;
  }
</style>
