<script lang="ts">
  import { api, type FileContent } from "./api";
  import { highlightLines, languageFor } from "./highlight";
  import { hasTextSource, previewKind } from "./preview/kinds";
  import ImagePreview from "./preview/ImagePreview.svelte";
  import ModelPreview from "./preview/ModelPreview.svelte";
  import UnrealAssetView from "./unreal/UnrealAssetView.svelte";
  import UnityScenePreview from "./unity/UnityScenePreview.svelte";
  import ToeView from "./touchdesigner/ToeView.svelte";

  let {
    file,
    commitId = null,
    loading = false,
  }: { file: FileContent | null; commitId?: string | null; loading?: boolean } = $props();

  const lines = $derived(file?.text?.replace(/\r?\n$/, "").split(/\r?\n/) ?? []);
  const highlighted = $derived(file && !file.isLfsPointer ? highlightLines(lines, languageFor(file.path)) : null);

  const kind = $derived(file && commitId ? previewKind(file.path) : null);
  const canShowSource = $derived(!!file && !file.isBinary && (!file.isLfsPointer || !kind) && (!kind || hasTextSource(file.path)));
  let showSource = $state(false);

  // Raw bytes for the preview, loaded per (commit, file).
  let bytes = $state<ArrayBuffer | null>(null);
  let bytesError = $state<string | null>(null);
  let bytesLoading = $state(false);

  $effect(() => {
    const id = commitId;
    const f = file;
    const k = kind;
    bytes = null;
    bytesError = null;
    // Unreal assets and TouchDesigner files are read in the backend, not from raw bytes.
    if (!id || !f || !k || k === "unreal" || k === "unity" || k === "touchdesigner") return;
    let stale = false;
    bytesLoading = true;
    api
      .commitFileBytes(id, f.path)
      .then((b) => {
        if (!stale) bytes = b;
      })
      .catch((e) => {
        if (!stale) bytesError = String(e);
      })
      .finally(() => {
        if (!stale) bytesLoading = false;
      });
    return () => {
      stale = true;
    };
  });

  const readSibling = (path: string) => api.commitFileBytes(commitId!, path);
  const previewing = $derived(!!kind && !showSource);
</script>

<div class="viewer">
  {#if loading}
    <div class="empty dim">Loading…</div>
  {:else if !file}
    <div class="empty dim">Select a file to see its contents</div>
  {:else}
    <div class="header">
      <span>{file.path}</span>
      <span class="dim small">{file.size.toLocaleString()} bytes</span>
      {#if kind && canShowSource}
        <span class="spacer"></span>
        <div class="switch">
          <button class="ghost tiny" class:active={!showSource} onclick={() => (showSource = false)}>Preview</button>
          <button class="ghost tiny" class:active={showSource} onclick={() => (showSource = true)}>Source</button>
        </div>
      {/if}
    </div>
    {#if previewing && kind === "unreal"}
      <div class="unreal">
        <UnrealAssetView path={file.path} before={null} after={{ kind: "commit", id: commitId!, path: file.path }} />
      </div>
    {:else if previewing && kind === "unity"}
      <div class="unreal">
        <UnityScenePreview path={file.path} before={null} after={{ kind: "commit", id: commitId!, path: file.path }} />
      </div>
    {:else if previewing && kind === "touchdesigner"}
      <div class="unreal">
        <ToeView path={file.path} before={null} after={{ kind: "commit", id: commitId!, path: file.path }} />
      </div>
    {:else if previewing}
      {#if bytesError}
        <div class="empty dim">{bytesError}</div>
      {:else if bytesLoading || !bytes}
        <div class="empty dim">Loading preview…</div>
      {:else if kind === "model"}
        <ModelPreview path={file.path} {bytes} read={readSibling} />
      {:else}
        <ImagePreview path={file.path} {bytes} />
      {/if}
    {:else if file.isBinary}
      <div class="empty dim">Binary file — no preview available</div>
    {:else}
      {#if file.isLfsPointer}
        <div class="note">Stored in Git LFS — this is the pointer file, not the real content.</div>
      {/if}
      <div class="body mono">
        {#each lines as line, i}
          <div class="line">
            <span class="no">{i + 1}</span>
            {#if highlighted}
              <span class="content">{@html highlighted[i]}</span>
            {:else}
              <span class="content">{line}</span>
            {/if}
          </div>
        {/each}
        {#if file.truncated}
          <div class="empty dim">File truncated — too large to show completely</div>
        {/if}
      </div>
    {/if}
  {/if}
</div>

<style>
  .viewer {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  .header {
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-2);
    display: flex;
    gap: 10px;
    align-items: baseline;
  }
  .spacer {
    flex: 1;
  }
  .switch {
    display: flex;
    gap: 2px;
    align-self: center;
  }
  .active {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .small {
    font-size: 11px;
  }
  .unreal {
    flex: 1;
    min-height: 0;
  }
  /* The viewer's own header repeats the path shown above. */
  .unreal :global(.asset > .header),
  .unreal :global(.toe > .header) {
    display: none;
  }
  .note {
    padding: 6px 12px;
    font-size: 12px;
    color: var(--modified);
    border-bottom: 1px solid var(--border);
  }
  .empty {
    padding: 24px;
    text-align: center;
  }
  .body {
    flex: 1;
    overflow: auto;
    font-size: 12px;
    line-height: 1.55;
  }
  .line {
    display: flex;
    white-space: pre;
    min-width: max-content;
  }
  .no {
    width: 48px;
    flex: none;
    padding-right: 10px;
    text-align: right;
    color: var(--text-dim);
    user-select: none;
    position: sticky;
    left: 0;
    background: var(--bg);
  }
  .content {
    padding-left: 8px;
  }
</style>
