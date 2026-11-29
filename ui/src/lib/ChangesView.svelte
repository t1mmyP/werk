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

  let selected = $state<{ path: string; staged: boolean } | null>(null);
  let diff = $state<FileDiff | null>(null);
  let diffLoading = $state(false);
  let message = $state("");
  let amend = $state(false);
  let busy = $state(false);

  const unstaged = $derived(status.filter((e) => e.unstaged));
  const staged = $derived(status.filter((e) => e.staged));

  // Reload the diff whenever the selection or the status (file contents) changes.
  $effect(() => {
    const sel = selected;
    const list = sel?.staged ? staged : unstaged;
    if (!sel || !list.some((e) => e.path === sel.path)) {
      diff = null;
      return;
    }
    let cancelled = false;
    diffLoading = diff === null;
    api
      .workingFileDiff(sel.path, sel.staged)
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

<div class="changes">
  <div class="files">
    <section>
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
            class:selected={selected?.path === e.path && !selected.staged}
            onclick={() => (selected = { path: e.path, staged: false })}
            ondblclick={() => run(() => api.stage([e.path]))}
          >
            <span class="kind kind-{e.unstaged}">{KIND_LETTER[e.unstaged!]}</span>
            <span class="path" title={e.path}>{e.path}</span>
            <button class="ghost small row-btn" title="Discard"
              onclick={(ev) => { ev.stopPropagation(); discard([e.path]); }}>↺</button>
            <button class="ghost small row-btn" title="Stage"
              onclick={(ev) => { ev.stopPropagation(); run(() => api.stage([e.path])); }}>+</button>
          </li>
        {:else}
          <li class="dim empty">Working tree clean</li>
        {/each}
      </ul>
    </section>

    <section>
      <div class="pane-title">
        Staged <span class="count">{staged.length}</span>
        <span class="spacer"></span>
        <button class="small" disabled={busy || !staged.length}
          onclick={() => run(() => api.unstage(staged.map((e) => e.path)))}>Unstage all</button>
      </div>
      <ul>
        {#each staged as e (e.path)}
          <li
            class:selected={selected?.path === e.path && selected.staged}
            onclick={() => (selected = { path: e.path, staged: true })}
            ondblclick={() => run(() => api.unstage([e.path]))}
          >
            <span class="kind kind-{e.staged}">{KIND_LETTER[e.staged!]}</span>
            <span class="path" title={e.path}>{e.oldPath ? `${e.oldPath} → ` : ""}{e.path}</span>
            <button class="ghost small row-btn" title="Unstage"
              onclick={(ev) => { ev.stopPropagation(); run(() => api.unstage([e.path])); }}>−</button>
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
