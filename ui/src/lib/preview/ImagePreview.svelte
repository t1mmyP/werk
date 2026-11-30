<script lang="ts">
  import { TGALoader } from "three/examples/jsm/loaders/TGALoader.js";
  import { extOf, MIME } from "./kinds";

  let { path, bytes }: { path: string; bytes: ArrayBuffer } = $props();

  let url = $state<string | null>(null);
  let error = $state<string | null>(null);
  let natural = $state<{ w: number; h: number } | null>(null);
  let actualSize = $state(false);

  $effect(() => {
    const ext = extOf(path);
    let made: string | null = null;
    error = null;
    natural = null;
    try {
      if (ext === "tga") {
        const tex = new TGALoader().parse(bytes) as { data: Uint8Array; width: number; height: number };
        const canvas = document.createElement("canvas");
        canvas.width = tex.width;
        canvas.height = tex.height;
        const ctx = canvas.getContext("2d")!;
        ctx.putImageData(new ImageData(new Uint8ClampedArray(tex.data), tex.width, tex.height), 0, 0);
        made = canvas.toDataURL("image/png");
      } else {
        made = URL.createObjectURL(new Blob([bytes], { type: MIME[ext] ?? "application/octet-stream" }));
      }
      url = made;
    } catch (e) {
      url = null;
      error = `Could not decode this image (${e instanceof Error ? e.message : e}).`;
    }
    return () => {
      if (made?.startsWith("blob:")) URL.revokeObjectURL(made);
    };
  });

  function onLoad(e: Event) {
    const img = e.currentTarget as HTMLImageElement;
    natural = { w: img.naturalWidth, h: img.naturalHeight };
  }
</script>

<div class="image-preview">
  <div class="bar dim small">
    {#if natural}<span>{natural.w} × {natural.h} px</span>{/if}
    <span class="spacer"></span>
    <button class="ghost tiny" class:active={!actualSize} onclick={() => (actualSize = false)}>Fit</button>
    <button class="ghost tiny" class:active={actualSize} onclick={() => (actualSize = true)}>100%</button>
  </div>
  <div class="stage" class:actual={actualSize}>
    {#if error}
      <p class="dim">{error}</p>
    {:else if url}
      <img src={url} alt={path} onload={onLoad} onerror={() => (error = "This image format cannot be displayed.")} />
    {/if}
  </div>
</div>

<style>
  .image-preview {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 12px;
    border-bottom: 1px solid var(--border);
  }
  .small {
    font-size: 11px;
  }
  .spacer {
    flex: 1;
  }
  .active {
    color: var(--accent);
  }
  .stage {
    flex: 1;
    min-height: 0;
    overflow: auto;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 16px;
    /* Checkerboard so transparency is visible. */
    background-color: var(--bg);
    background-image:
      linear-gradient(45deg, color-mix(in srgb, var(--border) 60%, transparent) 25%, transparent 25%),
      linear-gradient(-45deg, color-mix(in srgb, var(--border) 60%, transparent) 25%, transparent 25%),
      linear-gradient(45deg, transparent 75%, color-mix(in srgb, var(--border) 60%, transparent) 75%),
      linear-gradient(-45deg, transparent 75%, color-mix(in srgb, var(--border) 60%, transparent) 75%);
    background-size: 16px 16px;
    background-position: 0 0, 0 8px, 8px -8px, -8px 0;
  }
  .stage img {
    max-width: 100%;
    max-height: 100%;
    object-fit: contain;
    image-rendering: auto;
  }
  .stage.actual {
    align-items: flex-start;
    justify-content: flex-start;
  }
  .stage.actual img {
    max-width: none;
    max-height: none;
    image-rendering: pixelated;
  }
</style>
