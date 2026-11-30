<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import {
    api,
    errorText,
    KIND_LETTER,
    relativeTime,
    type ChangeKind,
    type CommitDetails,
    type FileContent,
    type FileDiff,
    type GraphRow,
  } from "./api";
  import DiffView from "./DiffView.svelte";
  import GraphCell from "./GraphCell.svelte";
  import FileContentView from "./FileContentView.svelte";
  import FileTree from "./FileTree.svelte";
  import { previewKind } from "./preview/kinds";
  import UnrealAssetView from "./unreal/UnrealAssetView.svelte";
  import Icon from "./Icon.svelte";

  let {
    rows,
    canPush = false,
    onChanged,
    onError,
  }: {
    rows: GraphRow[];
    /** The repository has a remote, so new tags can be published. */
    canPush?: boolean;
    onChanged: () => Promise<void>;
    onError: (msg: string) => void;
  } = $props();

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

  /** The selected changed file, when it is an Unreal asset (shown instead of the diff). */
  const unrealFile = $derived(
    selectedFile && previewKind(selectedFile) === "unreal"
      ? (details?.files.find((f) => f.path === selectedFile) ?? null)
      : null,
  );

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
        oncontextmenu={(e) => {
          e.preventDefault();
          selectCommit(row.commit.id);
          startTag();
        }}
        onkeydown={() => {}}
      >
        <span class="push-dot" title={row.commit.pushed ? undefined : "Not pushed yet"}></span>
        <GraphCell {row} {lanes} />
        <div class="summary">
          {#each row.commit.refs as r}
            <span class="ref ref-{r.kind}" class:head={r.isHead}>{r.kind === "tag" ? `#${r.name}` : r.name}</span>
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
                  <li class:selected={f.path === selectedFile} onclick={() => selectFile(f.path)}>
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
                {onError}
              />
            {/if}
          </div>
        </div>
        <div class="diff-pane">
          {#if mode === "changes"}
            {#if details && unrealFile && selectedId}
              <UnrealAssetView
                path={unrealFile.path}
                oldPath={unrealFile.oldPath}
                kind={unrealFile.kind}
                before={unrealFile.kind === "added" ? null : { kind: "commit", id: `${selectedId}^`, path: unrealFile.oldPath ?? unrealFile.path }}
                after={unrealFile.kind === "deleted" ? null : { kind: "commit", id: selectedId, path: unrealFile.path }}
              />
            {:else if details}
              <DiffView {diff} loading={diffLoading} />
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
    background: #f0a531;
    border-color: #f0a531;
    color: #2a1a00;
    font-weight: 600;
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
