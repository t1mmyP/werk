<script lang="ts">
  import type { Snippet } from "svelte";
  import { KIND_LETTER, type AssetSource, type ChangeKind } from "../api";
  import SceneView from "../unreal/SceneView.svelte";

  // A Unity scene or prefab as a scene view. With two versions (a change), one
  // of them is shown at a time; the newer one first.
  let {
    path,
    oldPath = null,
    kind = null,
    before,
    after,
    reloadKey,
    actions,
  }: {
    path: string;
    oldPath?: string | null;
    /** Change kind; null shows a single version. */
    kind?: ChangeKind | null;
    before: AssetSource | null;
    after: AssetSource | null;
    reloadKey?: unknown;
    actions?: Snippet;
  } = $props();

  let side = $state<"before" | "after">("after");
  const source = $derived(side === "before" ? (before ?? after) : (after ?? before));
</script>

<div class="asset">
  <div class="header">
    {#if kind}<span class="kind kind-{kind}">{KIND_LETTER[kind]}</span>{/if}
    {#if oldPath}<span class="dim">{oldPath} →</span>{/if}
    <span class="path">{path}</span>
    <span class="spacer"></span>
    {#if before && after}
      <div class="switch">
        <button class="ghost tiny" class:active={side === "before"} onclick={() => (side = "before")}>Before</button>
        <button class="ghost tiny" class:active={side === "after"} onclick={() => (side = "after")}>After</button>
      </div>
    {/if}
    {@render actions?.()}
  </div>
  {#if source}
    <div class="scene">
      {#key source}
        <SceneView {source} {reloadKey} engine="unity" />
      {/key}
    </div>
  {/if}
</div>

<style>
  .asset {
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
    gap: 8px;
    align-items: center;
  }
  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
  .switch {
    display: flex;
    gap: 2px;
  }
  .switch .active {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .scene {
    flex: 1;
    min-height: 0;
    display: flex;
  }
</style>
