<script lang="ts">
  import type { Snippet } from "svelte";
  import { api, KIND_LETTER, type AssetChange, type AssetCompare, type AssetSide, type AssetSource, type ChangeKind } from "../api";

  // Shows an Unreal asset (.uasset/.umap): editor thumbnail, asset class and
  // the objects it contains. With two versions, what was added or removed.
  // A side is null when the file did not exist there (added or deleted files).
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
    /** Change kind; null shows a single version without comparing. */
    kind?: ChangeKind | null;
    before: AssetSource | null;
    after: AssetSource | null;
    /** Any value that changes when the files may have changed on disk. */
    reloadKey?: unknown;
    actions?: Snippet;
  } = $props();

  let data = $state<AssetCompare | null>(null);
  let error = $state<string | null>(null);
  let shownPath: string | null = null;
  let showAll = $state(false);

  $effect(() => {
    const p = path;
    const sources = { before, after };
    void reloadKey;
    // A different file starts empty; a refresh of the same file keeps the old
    // view until the new data is in, so it does not flicker.
    if (p !== shownPath) {
      shownPath = p;
      data = null;
      showAll = false;
    }
    error = null;
    let stale = false;
    api
      .unrealAsset(sources.before, sources.after)
      .then((d) => !stale && (data = d))
      .catch((e) => !stale && (error = String(e)));
    return () => (stale = true);
  });

  const single = $derived(kind === null);
  type ShownSide = { key: "before" | "after"; label: string; side: AssetSide };
  const sides = $derived.by(() => {
    const out: ShownSide[] = [];
    if (data?.before) out.push({ key: "before", label: "Before", side: data.before });
    if (data?.after) out.push({ key: "after", label: single ? "Asset" : "After", side: data.after });
    return out;
  });
  const current = $derived(data?.after?.info ?? data?.before?.info ?? null);
  const objectChanges = $derived(data?.diff?.objects ?? []);
  const referenceChanges = $derived(data?.diff?.references ?? []);
  const warnings = $derived([
    ...new Set([...(data?.before?.info?.warnings ?? []), ...(data?.after?.info?.warnings ?? [])]),
  ]);

  /** Every object, sorted, for the single view and "show all". */
  const allObjects = $derived(
    [...(current?.objects ?? [])].sort((a, b) => a.path.localeCompare(b.path)),
  );

  const SIGN: Record<AssetChange["status"], string> = { added: "+", removed: "−", changed: "~" };

  function version(side: AssetSide): string {
    const i = side.info!;
    const file = i.fileVersionUe5 ? `UE5 ${i.fileVersionUe5}` : `UE4 ${i.fileVersionUe4}`;
    return i.savedBy ? `${i.savedBy} · ${file}` : file;
  }
</script>

<div class="asset">
  <div class="header">
    {#if kind}<span class="kind kind-{kind}">{KIND_LETTER[kind]}</span>{/if}
    {#if oldPath}<span class="dim">{oldPath} →</span>{/if}
    <span class="path">{path}</span>
    <span class="spacer"></span>
    {@render actions?.()}
  </div>

  {#if error}
    <div class="empty dim">{error}</div>
  {:else if !data}
    <div class="empty dim">Reading asset…</div>
  {:else}
    <div class="body">
      <div class="sides">
        {#each sides as { key, label, side } (key)}
          <div class="side">
            {#if !single}<div class="label {key}">{label}</div>{/if}
            {#if side.error}
              <div class="side-error dim">{side.error}</div>
            {:else if side.info}
              <div class="card">
                <div class="thumb">
                  {#if side.thumbnail}
                    <img src={side.thumbnail} alt="Thumbnail of {side.info.assetName ?? path}" />
                  {:else}
                    <span class="dim small">No thumbnail</span>
                  {/if}
                </div>
                <dl>
                  <dt>Type</dt>
                  <dd>{side.info.assetClass ?? "Unknown"}</dd>
                  {#if side.info.assetName}<dt>Name</dt><dd>{side.info.assetName}</dd>{/if}
                  <dt>Objects</dt>
                  <dd>{side.info.objects.length.toLocaleString()}</dd>
                  <dt>Saved with</dt>
                  <dd class="small">{version(side)}</dd>
                </dl>
              </div>
            {/if}
          </div>
        {/each}
      </div>

      {#if warnings.length}
        <div class="note">Parts of this asset could not be read: {warnings.join("; ")}</div>
      {/if}

      {#if single}
        {#if current}
          {@render objectList(`Objects`, allObjects.map((o) => ({ path: o.path, class: o.class, status: null })))}
          {@render referenceList(`References`, current.references.map((r) => ({ path: r, status: null })))}
        {/if}
      {:else if data.diff}
        {#if !objectChanges.length && !referenceChanges.length}
          <p class="hint dim">
            No objects were added or removed — the changes are inside existing objects
            (properties, node settings). A detailed view for those is planned.
          </p>
        {/if}
        {#if objectChanges.length}
          {@render objectList("Changed objects", objectChanges)}
        {/if}
        {#if referenceChanges.length}
          {@render referenceList("Changed references", referenceChanges)}
        {/if}
        {#if current && objectChanges.length < current.objects.length}
          <button class="ghost small toggle" onclick={() => (showAll = !showAll)}>
            {showAll ? "Hide" : "Show"} all {current.objects.length.toLocaleString()} objects
          </button>
          {#if showAll}
            {@render objectList("All objects", allObjects.map((o) => ({ path: o.path, class: o.class, status: null })))}
          {/if}
        {/if}
      {/if}
    </div>
  {/if}
</div>

{#snippet objectList(title: string, rows: { path: string; class: string | null; status: AssetChange["status"] | null; oldClass?: string | null }[])}
  <section>
    <h4>{title} <span class="count">{rows.length.toLocaleString()}</span></h4>
    <ul class="mono">
      {#each rows as r (r.path)}
        <li class={r.status ?? ""}>
          {#if r.status}<span class="sign">{SIGN[r.status]}</span>{/if}
          <span class="obj" title={r.path}>{r.path}</span>
          <span class="cls dim">
            {#if r.oldClass}{r.oldClass} → {/if}{r.class}
          </span>
        </li>
      {/each}
    </ul>
  </section>
{/snippet}

{#snippet referenceList(title: string, rows: { path: string; status: AssetChange["status"] | null }[])}
  {#if rows.length}
    <section>
      <h4>{title} <span class="count">{rows.length.toLocaleString()}</span></h4>
      <ul class="mono">
        {#each rows as r (r.path)}
          <li class={r.status ?? ""}>
            {#if r.status}<span class="sign">{SIGN[r.status]}</span>{/if}
            <span class="obj">{r.path}</span>
          </li>
        {/each}
      </ul>
    </section>
  {/if}
{/snippet}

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
  .body {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .sides {
    display: flex;
    border-bottom: 1px solid var(--border);
  }
  .side {
    flex: 1;
    min-width: 0;
  }
  .side + .side {
    border-left: 1px solid var(--border);
  }
  .label {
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
  .card {
    display: flex;
    gap: 16px;
    padding: 12px;
    align-items: flex-start;
    flex-wrap: wrap;
  }
  .thumb {
    width: 128px;
    height: 128px;
    flex: none;
    display: grid;
    place-items: center;
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: 4px;
    overflow: hidden;
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  dl {
    margin: 0;
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 12px;
    min-width: 0;
    font-size: 12px;
  }
  dt {
    color: var(--text-dim);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .small {
    font-size: 11px;
  }
  .side-error {
    padding: 24px 12px;
    text-align: center;
  }
  .note {
    padding: 6px 12px;
    font-size: 12px;
    color: var(--modified);
    border-bottom: 1px solid var(--border);
  }
  .hint {
    padding: 12px;
    margin: 0;
    font-size: 12px;
  }
  section {
    padding: 8px 0;
  }
  h4 {
    margin: 0;
    padding: 4px 12px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-dim);
  }
  .count {
    font-weight: normal;
    margin-left: 4px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0;
    font-size: 12px;
  }
  li {
    display: flex;
    gap: 8px;
    padding: 2px 12px;
    align-items: baseline;
  }
  li.added {
    background: var(--added-bg);
  }
  li.removed {
    background: var(--deleted-bg);
  }
  li.changed {
    background: var(--accent-soft);
  }
  .sign {
    width: 10px;
    flex: none;
  }
  li.added .sign {
    color: var(--added);
  }
  li.removed .sign {
    color: var(--deleted);
  }
  li.changed .sign {
    color: var(--modified);
  }
  .obj {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .cls {
    margin-left: auto;
    flex: none;
    padding-left: 12px;
  }
  .toggle {
    margin: 4px 12px 12px;
  }
  .empty {
    padding: 24px;
    text-align: center;
  }
</style>
