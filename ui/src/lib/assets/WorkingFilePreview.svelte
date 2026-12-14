<script lang="ts">
  import { api, errorText, type AssetSource } from "../api";
  import ImagePreview from "../preview/ImagePreview.svelte";
  import { previewKind } from "../preview/kinds";
  import ModelPreview from "../preview/ModelPreview.svelte";
  import ToeView from "../touchdesigner/ToeView.svelte";
  import UnrealAssetView from "../unreal/UnrealAssetView.svelte";
  import UnityScenePreview from "../unity/UnityScenePreview.svelte";
  import FileThumb from "./FileThumb.svelte";
  import { CATEGORY_LABEL, categoryOf } from "./files";

  // A file of the working copy as it is on disk, with the same viewers as the
  // history: Unreal packages and TouchDesigner files are read in the backend,
  // images and 3D models from their bytes, small text files as text.
  let { path, reloadKey }: { path: string; reloadKey?: unknown } = $props();

  const kind = $derived(previewKind(path));
  const source = $derived<AssetSource>({ kind: "working", path, source: "workdir" });
  const TEXT_LIMIT = 256 * 1024;

  let bytes = $state<ArrayBuffer | null>(null);
  let text = $state<string | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);

  $effect(() => {
    const p = path;
    const k = kind;
    void reloadKey;
    bytes = null;
    text = null;
    error = null;
    if (k === "unreal" || k === "unity" || k === "touchdesigner") return;
    let stale = false;
    loading = true;
    api
      .workingFileBytes(p, "workdir")
      .then((b) => {
        if (stale) return;
        if (k) {
          bytes = b;
        } else if (b.byteLength <= TEXT_LIMIT) {
          const view = new Uint8Array(b);
          // A NUL byte in the first KB: binary, nothing to show as text.
          if (!view.subarray(0, 1024).includes(0)) text = new TextDecoder().decode(view);
        }
      })
      .catch((e) => {
        if (!stale) error = errorText(e);
      })
      .finally(() => {
        if (!stale) loading = false;
      });
    return () => {
      stale = true;
    };
  });

  const read = (p: string) => api.workingFileBytes(p, "workdir");
</script>

<div class="preview">
  {#if kind === "unreal"}
    <UnrealAssetView {path} before={null} after={source} {reloadKey} />
  {:else if kind === "unity"}
    <UnityScenePreview {path} before={null} after={source} {reloadKey} />
  {:else if kind === "touchdesigner"}
    <ToeView {path} before={null} after={source} {reloadKey} />
  {:else if error}
    <div class="empty"><FileThumb {path} size={64} picture={false} /><p>{error}</p></div>
  {:else if loading}
    <div class="empty"><p class="dim">Loading preview…</p></div>
  {:else if bytes && kind === "model"}
    <ModelPreview {path} {bytes} {read} />
  {:else if bytes}
    <ImagePreview {path} {bytes} />
  {:else if text !== null}
    <pre class="text">{text}</pre>
  {:else}
    <div class="empty">
      <FileThumb {path} size={72} picture={false} />
      <p>{CATEGORY_LABEL[categoryOf(path)]}</p>
      <p class="dim">No preview for this kind of file.</p>
    </div>
  {/if}
</div>

<style>
  .preview {
    height: 100%;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  .preview > :global(*) {
    flex: 1;
    min-height: 0;
  }
  /* The surrounding view already names the file. */
  .preview :global(.asset > .header),
  .preview :global(.toe > .header) {
    display: none;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    padding: 24px;
    text-align: center;
  }
  .empty p {
    margin: 0;
  }
  .dim {
    color: var(--text-dim);
  }
  .text {
    margin: 0;
    padding: 10px 12px;
    overflow: auto;
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.5;
    white-space: pre;
  }
</style>
