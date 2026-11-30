<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { api, errorText, KIND_LETTER, type FileDiff, type RepoInfo, type StatusEntry } from "./api";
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
  let busy = $state(false);

  const unstaged = $derived(status.filter((e) => e.unstaged));
  const staged = $derived(status.filter((e) => e.staged));
  const listOf = (k: ListKey) => (k === "staged" ? staged : unstaged);

  // The selected paths that still exist in their list, in list order.
  const selection = $derived.by(() => {
    const set = new Set(selPaths);
    return listOf(selList).filter((e) => set.has(e.path)).map((e) => e.path);
  });
  const selSet = $derived(new Set(selection));
  const shownPath = $derived(
    focusPath && selSet.has(focusPath) ? focusPath : (selection[selection.length - 1] ?? null),
  );

  function isSelected(k: ListKey, path: string) {
    return selList === k && selSet.has(path);
  }

  function select(ev: MouseEvent, k: ListKey, path: string) {
    const additive = ev.ctrlKey || ev.metaKey;
    if (k !== selList) {
      selList = k;
      selPaths = [path];
      anchor = focusPath = path;
      return;
    }
    if (ev.shiftKey) {
      const paths = listOf(k).map((e) => e.path);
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
      selPaths = [path];
      anchor = focusPath = path;
    }
  }

  // A row button acts on the whole selection when its row is part of it.
  function targets(k: ListKey, path: string) {
    return isSelected(k, path) ? selection : [path];
  }

  function selectAll(k: ListKey) {
    const paths = listOf(k).map((e) => e.path);
    if (k !== selList || !focusPath || !paths.includes(focusPath)) focusPath = paths[0] ?? null;
    selList = k;
    selPaths = paths;
    anchor = paths[0] ?? null;
  }

  function onWindowKey(e: KeyboardEvent) {
    const t = e.target as HTMLElement | null;
    if (t && (t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT", "BUTTON"].includes(t.tagName))) return;
    if (e.key.toLowerCase() === "a" && (e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      selectAll(hoverList ?? "unstaged");
    } else if (e.key === "Enter" && !e.ctrlKey && !e.metaKey && !e.altKey && selection.length && !busy) {
      e.preventDefault();
      const paths = selection;
      run(() => (selList === "unstaged" ? api.stage(paths) : api.unstage(paths)));
    }
  }

  // Reload the diff whenever the shown file or the status (file contents) changes.
  $effect(() => {
    const path = shownPath;
    const isStaged = selList === "staged";
    void listOf(selList); // re-run on every status refresh, not only when the path changes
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

  async function run(op: () => Promise<unknown>) {
    busy = true;
    try {
      await op();
    } catch (e) {
      onError(errorText(e));
    } finally {
      busy = false;
      await onChanged();
    }
  }

  async function discard(paths: string[]) {
    const ok = await ask(
      `Discard changes in ${paths.length === 1 ? paths[0] : `${paths.length} files`}?\nThis cannot be undone.`,
      { title: "Discard changes", kind: "warning" },
    );
    if (ok) await run(() => api.discard(paths));
  }

  async function commit() {
    await run(async () => {
      await api.commit(message, amend);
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
</script>

<svelte:window onkeydown={onWindowKey} />

<div class="changes">
  <div class="files">
    <section role="group" onmouseenter={() => (hoverList = "unstaged")} onmouseleave={() => (hoverList = null)}>
      <div class="pane-title">
        Unstaged <span class="count">{unstaged.length}</span>
        <span class="spacer"></span>
        <button class="ghost small" disabled={busy || !unstaged.length}
          onclick={() => discard(unstaged.map((e) => e.path))}>Discard all</button>
        <button class="small" disabled={busy || !unstaged.length}
          onclick={() => run(() => api.stage(unstaged.map((e) => e.path)))}>Stage all</button>
      </div>
      <ul>
        {#each unstaged as e (e.path)}
          <li
            class:selected={isSelected("unstaged", e.path)}
            onclick={(ev) => select(ev, "unstaged", e.path)}
            ondblclick={() => run(() => api.stage([e.path]))}
          >
            <span class="kind kind-{e.unstaged}">{KIND_LETTER[e.unstaged!]}</span>
            <span class="path" title={e.path}>{e.path}</span>
            <button class="ghost small row-btn" title="Discard"
              onclick={(ev) => { ev.stopPropagation(); discard(targets("unstaged", e.path)); }}>↺</button>
            <button class="ghost small row-btn" title="Stage"
              onclick={(ev) => { ev.stopPropagation(); const p = targets("unstaged", e.path); run(() => api.stage(p)); }}>+</button>
          </li>
        {:else}
          <li class="dim empty">Working tree clean</li>
        {/each}
      </ul>
    </section>

    <section role="group" onmouseenter={() => (hoverList = "staged")} onmouseleave={() => (hoverList = null)}>
      <div class="pane-title">
        Staged <span class="count">{staged.length}</span>
        <span class="spacer"></span>
        <button class="small" disabled={busy || !staged.length}
          onclick={() => run(() => api.unstage(staged.map((e) => e.path)))}>Unstage all</button>
      </div>
      <ul>
        {#each staged as e (e.path)}
          <li
            class:selected={isSelected("staged", e.path)}
            onclick={(ev) => select(ev, "staged", e.path)}
            ondblclick={() => run(() => api.unstage([e.path]))}
          >
            <span class="kind kind-{e.staged}">{KIND_LETTER[e.staged!]}</span>
            <span class="path" title={e.path}>{e.oldPath ? `${e.oldPath} → ` : ""}{e.path}</span>
            <button class="ghost small row-btn" title="Unstage"
              onclick={(ev) => { ev.stopPropagation(); const p = targets("staged", e.path); run(() => api.unstage(p)); }}>−</button>
          </li>
        {:else}
          <li class="dim empty">Nothing staged</li>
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
          {amend ? "Amend" : `Commit${staged.length ? ` ${staged.length} file${staged.length > 1 ? "s" : ""}` : ""}`}
        </button>
      </div>
    </div>
  </div>

  <div class="diff-pane">
    <DiffView {diff} loading={diffLoading} />
  </div>
</div>

<style>
  .changes {
    display: flex;
    height: 100%;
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
