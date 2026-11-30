<script lang="ts" module>
  /** One side of the comparison: a label and how to load its bytes. */
  export type Side = { label: string; path: string; load: () => Promise<ArrayBuffer> };
</script>

<script lang="ts">
  import type { Snippet } from "svelte";
  import { KIND_LETTER, type ChangeKind } from "../api";
  import ImagePreview from "./ImagePreview.svelte";

  // Shows a changed image before and after the change, side by side. A side is
  // null when the file did not exist there (added or deleted files).
  let {
    path,
    oldPath = null,
    kind,
    before,
    after,
    reloadKey,
    actions,
  }: {
    path: string;
    oldPath?: string | null;
    kind: ChangeKind;
    before: Side | null;
    after: Side | null;
    /** Any value that changes when the files may have changed on disk. */
    reloadKey?: unknown;
    actions?: Snippet;
  } = $props();

  type Loaded = { bytes: ArrayBuffer | null; error: string | null };
  let sides = $state<{ before: Loaded; after: Loaded }>({
    before: { bytes: null, error: null },
    after: { bytes: null, error: null },
  });
  let shownPath: string | null = null;

  function same(a: ArrayBuffer | null, b: ArrayBuffer): boolean {
    if (!a || a.byteLength !== b.byteLength) return false;
    const x = new Uint8Array(a);
    const y = new Uint8Array(b);
    for (let i = 0; i < x.length; i++) if (x[i] !== y[i]) return false;
    return true;
  }

  $effect(() => {
    const p = path;
    const sources = { before, after };
    void reloadKey;
    // A different file starts empty; a refresh of the same file keeps the old
    // image until the new bytes are in, so the view does not flicker.
    if (p !== shownPath) {
      shownPath = p;
      sides = { before: { bytes: null, error: null }, after: { bytes: null, error: null } };
    }
    let stale = false;
    for (const key of ["before", "after"] as const) {
      const side = sources[key];
      if (!side) continue;
      side
        .load()
        .then((b) => {
          if (stale || same(sides[key].bytes, b)) return;
          sides[key] = { bytes: b, error: null };
        })
        .catch((e) => {
          if (!stale) sides[key] = { bytes: null, error: String(e) };
        });
    }
    return () => (stale = true);
  });
</script>

<div class="compare">
  <div class="header">
    <span class="kind kind-{kind}">{KIND_LETTER[kind]}</span>
    {#if oldPath}<span class="dim">{oldPath} →</span>{/if}
    <span class="path">{path}</span>
    <span class="spacer"></span>
    {@render actions?.()}
  </div>
  <div class="panes">
    {#each [["before", before], ["after", after]] as const as [key, side] (key)}
      {#if side}
        {@const s = sides[key]}
        <div class="pane">
          <div class="label {key}">
            <span>{side.label}</span>
            {#if side.path !== path}<span class="dim">{side.path}</span>{/if}
          </div>
          {#if s.error}
            <div class="empty dim">{s.error}</div>
          {:else if s.bytes}
            <ImagePreview path={side.path} bytes={s.bytes} />
          {:else}
            <div class="empty dim">Loading preview…</div>
          {/if}
        </div>
      {/if}
    {/each}
  </div>
</div>

<style>
  .compare {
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
  .panes {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .pane {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .pane + .pane {
    border-left: 1px solid var(--border);
  }
  .label {
    display: flex;
    gap: 8px;
    padding: 4px 12px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    border-bottom: 1px solid var(--border);
  }
  .label.before {
    color: var(--deleted);
  }
  .label.after {
    color: var(--added);
  }
  .label .dim {
    text-transform: none;
    letter-spacing: 0;
  }
  .empty {
    padding: 24px;
    text-align: center;
  }
</style>
