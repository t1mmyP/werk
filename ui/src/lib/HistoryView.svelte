<script lang="ts">
  import {
    api,
    errorText,
    KIND_LETTER,
    relativeTime,
    type CommitDetails,
    type FileDiff,
    type GraphRow,
  } from "./api";
  import DiffView from "./DiffView.svelte";
  import GraphCell from "./GraphCell.svelte";

  let { rows, onError }: { rows: GraphRow[]; onError: (msg: string) => void } = $props();

  let selectedId = $state<string | null>(null);
  let details = $state<CommitDetails | null>(null);
  let selectedFile = $state<string | null>(null);
  let diff = $state<FileDiff | null>(null);
  let diffLoading = $state(false);

  const lanes = $derived(Math.min(Math.max(1, ...rows.map((r) => r.width)), 12));

  async function selectCommit(id: string) {
    selectedId = id;
    selectedFile = null;
    diff = null;
    try {
      details = await api.commitDetails(id);
      if (details.files.length) selectFile(details.files[0].path);
    } catch (e) {
      onError(errorText(e));
    }
  }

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

  function onKey(e: KeyboardEvent) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const i = rows.findIndex((r) => r.commit.id === selectedId);
    const next = rows[Math.min(rows.length - 1, Math.max(0, i + (e.key === "ArrowDown" ? 1 : -1)))];
    if (next) {
      selectCommit(next.commit.id);
      document.getElementById(`c-${next.commit.id}`)?.scrollIntoView({ block: "nearest" });
    }
  }
</script>

<div class="history">
  <div class="list" tabindex="0" role="listbox" onkeydown={onKey}>
    {#each rows as row (row.commit.id)}
      <div
        id="c-{row.commit.id}"
        class="row"
        class:selected={row.commit.id === selectedId}
        class:unpushed={!row.commit.pushed}
        role="option"
        aria-selected={row.commit.id === selectedId}
        tabindex="-1"
        onclick={() => selectCommit(row.commit.id)}
        onkeydown={() => {}}
      >
        <span class="push-dot" title={row.commit.pushed ? undefined : "Not pushed yet"}></span>
        <GraphCell {row} {lanes} />
        <div class="summary">
          {#each row.commit.refs as r}
            <span class="ref ref-{r.kind}" class:head={r.isHead}>{r.name}</span>
          {/each}
          <span class="text">{row.commit.summary}</span>
        </div>
        <span class="author dim">{row.commit.author.name}</span>
        <span class="date dim">{relativeTime(row.commit.author.time)}</span>
        <span class="sha dim mono">{row.commit.shortId}</span>
      </div>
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
        <div class="message">{details.commit.message.trim()}</div>
        <div class="dim">
          {details.commit.author.name} &lt;{details.commit.author.email}&gt; ·
          {new Date(details.commit.author.time * 1000).toLocaleString()}
        </div>
        <div class="dim mono small">
          {details.commit.id}
          {#if details.commit.parents.length}
            · parents {details.commit.parents.map((p) => p.slice(0, 7)).join(", ")}
          {/if}
        </div>
      </div>
      <div class="split">
        <ul class="files">
          {#each details.files as f (f.path)}
            <li class:selected={f.path === selectedFile} onclick={() => selectFile(f.path)}>
              <span class="kind kind-{f.kind}">{KIND_LETTER[f.kind]}</span>
              <span class="path" title={f.path}>{f.path}</span>
            </li>
          {:else}
            <li class="dim">No file changes</li>
          {/each}
        </ul>
        <div class="diff-pane"><DiffView {diff} loading={diffLoading} /></div>
      </div>
    {:else}
      <div class="dim empty">Select a commit</div>
    {/if}
  </div>
</div>

<style>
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
  }
  .text {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ref {
    font-size: 11px;
    padding: 0 6px;
    border-radius: 4px;
    border: 1px solid var(--border);
    flex: none;
  }
  .ref-local {
    background: var(--accent-soft);
    border-color: rgba(255, 255, 255, 0.3);
  }
  .ref-local.head {
    font-weight: 700;
    background: rgba(255, 255, 255, 0.2);
  }
  .ref-remote {
    background: rgba(179, 134, 240, 0.15);
    border-color: rgba(179, 134, 240, 0.45);
  }
  .ref-tag {
    background: rgba(227, 179, 65, 0.15);
    border-color: rgba(227, 179, 65, 0.45);
  }
  .author {
    width: 140px;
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
  .files {
    width: 300px;
    flex: none;
    list-style: none;
    margin: 0;
    padding: 4px 0;
    overflow: auto;
    border-right: 1px solid var(--border);
    background: var(--bg-2);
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
  .empty {
    padding: 24px;
    text-align: center;
  }
</style>
