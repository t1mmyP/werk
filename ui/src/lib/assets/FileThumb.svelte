<script lang="ts">
  import { assetsApi } from "../assetsApi";
  import { extOf } from "../preview/kinds";
  import { CATEGORY_COLOR, cachedPicture, categoryOf, hasPicture } from "./files";

  // A file's picture (image or Unreal thumbnail), loaded once it scrolls into
  // view; else a badge with its extension in the colour of its category.
  let { path, size = 40, picture = true }: { path: string; size?: number; picture?: boolean } = $props();

  let el = $state<HTMLElement>();
  let url = $state<string | null>(null);
  const color = $derived(CATEGORY_COLOR[categoryOf(path)]);
  const ext = $derived(extOf(path).slice(0, size < 32 ? 3 : 5) || "file");

  $effect(() => {
    const p = path;
    url = null;
    if (!picture || !hasPicture(p) || !el) return;
    let stale = false;
    const io = new IntersectionObserver((entries) => {
      if (!entries.some((e) => e.isIntersecting)) return;
      io.disconnect();
      cachedPicture(p, assetsApi.filePicture).then((u) => {
        if (!stale) url = u;
      });
    });
    io.observe(el);
    return () => {
      stale = true;
      io.disconnect();
    };
  });
</script>

<span
  bind:this={el}
  class="thumb"
  style:width="{size}px"
  style:height="{size}px"
  style:--c={color}
  style:font-size="{Math.max(8, Math.round(size * 0.22))}px"
>
  {#if url}
    <img src={url} alt="" />
  {:else}
    <span class="ext">{ext}</span>
  {/if}
</span>

<style>
  .thumb {
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 6px;
    overflow: hidden;
    background: color-mix(in srgb, var(--c) 14%, var(--bg-3));
    border: 1px solid color-mix(in srgb, var(--c) 35%, var(--border));
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .ext {
    color: var(--c);
    font-family: var(--mono);
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.02em;
  }
</style>
