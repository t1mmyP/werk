<script lang="ts">
  import type { Snippet } from "svelte";
  import {
    api,
    KIND_LETTER,
    type AssetChange,
    type AssetCompare,
    type AssetSide,
    type AssetSource,
    type ChangeKind,
    type GraphDiff,
    type ObjectPropertyChanges,
  } from "../api";
  import NodeGraph from "./NodeGraph.svelte";
  import ParamTable from "./ParamTable.svelte";
  import SceneView from "./SceneView.svelte";
  import { swatch } from "./values";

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
  /** Chosen tab; null picks the scene of a level, the graph when it has changes, else the details. */
  let tab = $state<"details" | "graph" | "scene" | null>(null);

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
      tab = null;
      graphName = null;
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
  const propertyChanges = $derived(data?.diff?.properties ?? []);
  const parameterRows = $derived(data?.diff?.parameters ?? []);
  const graphs = $derived((data?.diff?.graphs ?? []).filter((g) => g.nodes.length));
  const changesIn = (g: GraphDiff) =>
    g.nodes.filter((n) => n.status || n.moved).length + g.links.filter((l) => l.status).length;
  const graphChanges = $derived(graphs.reduce((n, g) => n + changesIn(g), 0));
  /** Chosen graph by name; null picks the first one with changes. */
  let graphName = $state<string | null>(null);
  const graphData = $derived(
    graphs.find((g) => g.name === graphName) ?? graphs.find((g) => changesIn(g) && !single) ?? graphs[0] ?? null,
  );
  /** Levels get a scene tab: the version shown is the newer one. */
  const sceneSource = $derived(current?.assetClass === "World" ? (after ?? before) : null);
  const shownTab = $derived.by(() => {
    if (tab === "scene" && sceneSource) return "scene";
    if (tab === "graph" && graphData) return "graph";
    if (tab === "details") return "details";
    if (sceneSource && single) return "scene";
    return graphData && graphChanges && !single ? "graph" : "details";
  });
  const parameterChanged = $derived(parameterRows.some((p) => p.status));
  /** Objects that exist in both versions and whose values changed. */
  const modifiedObjects = $derived(propertyChanges.filter((o) => !o.status));
  /** Settings of objects that were added or removed. */
  const addedRemovedObjects = $derived(propertyChanges.filter((o) => o.status));
  /** The whole asset is new: every object is "added", so the list is just its content. */
  const isNewAsset = $derived(!!data && !data.before && !!data.after);
  const warnings = $derived([
    ...new Set([...(data?.before?.info?.warnings ?? []), ...(data?.after?.info?.warnings ?? [])]),
  ]);

  /** Every object, sorted, for the single view and "show all". */
  const allObjects = $derived(
    [...(current?.objects ?? [])].sort((a, b) => a.path.localeCompare(b.path)),
  );

  const SIGN: Record<AssetChange["status"], string> = { added: "+", removed: "−", changed: "~" };

  /** Object path without the asset name in front: `EventGraph.K2Node_Event_0`. */
  function shortPath(p: string): string {
    const name = current?.assetName;
    if (name && p.startsWith(name + ":")) return p.slice(name.length + 1);
    return p;
  }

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
    {#if graphData || sceneSource}
      <div class="tabs">
        {#if sceneSource}
          <button class="ghost tiny" class:active={shownTab === "scene"} onclick={() => (tab = "scene")}>
            Scene{#if !single}<span class="dim"> · {after ? "after" : "before"}</span>{/if}
          </button>
        {/if}
        <button class="ghost tiny" class:active={shownTab === "details"} onclick={() => (tab = "details")}>Details</button>
        {#if graphData}
          <button class="ghost tiny" class:active={shownTab === "graph"} onclick={() => (tab = "graph")}>
            Graph{#if graphChanges && !single}<span class="badge">{graphChanges}</span>{/if}
          </button>
        {/if}
      </div>
    {/if}
    {#if shownTab === "scene" && sceneSource}
      <div class="graph-wrap scene-wrap">
        <SceneView source={sceneSource} {reloadKey} />
      </div>
    {:else if shownTab === "graph" && graphData}
      {#if graphs.length > 1}
        <div class="graph-tabs">
          {#each graphs as g (g.name)}
            {@const n = changesIn(g)}
            <button
              class="ghost tiny {g.status ?? ''}"
              class:active={g === graphData}
              title={g.name}
              onclick={() => (graphName = g.name)}
            >
              {g.name.split(".").pop()}{#if n && !single}<span class="badge">{n}</span>{/if}
            </button>
          {/each}
        </div>
      {/if}
      <div class="graph-wrap">
        {#key graphData.name}
          <NodeGraph graph={graphData} single={single || !data.before || !data.after} />
        {/key}
      </div>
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
        {#if current?.materialParameters}
          <ParamTable
            single
            rows={current.materialParameters.map((p) => ({ ...p, before: null, after: p.value, status: null }))}
          />
        {/if}
        {#if current}
          {@render objectList(`Objects`, allObjects.map((o) => ({ path: o.path, class: o.class, status: null })))}
          {@render referenceList(`References`, current.references.map((r) => ({ path: r, status: null })))}
        {/if}
      {:else if data.diff}
        {#if parameterRows.length}
          <ParamTable rows={parameterRows} />
        {/if}
        {#if !objectChanges.length && !referenceChanges.length && !propertyChanges.length && !parameterChanged}
          <p class="hint dim">
            No differences in objects or settings. The change is in data werk. cannot
            read yet, such as Blueprint pins or mesh and texture data.
          </p>
        {/if}
        {#if modifiedObjects.length}
          <section>
            <h4>Changed settings <span class="count">{modifiedObjects.length.toLocaleString()}</span></h4>
            {#each modifiedObjects as o (o.path)}
              {@render propertyTable(o)}
            {/each}
          </section>
        {/if}
        {#if objectChanges.length}
          {@render objectList(isNewAsset ? "Objects" : "Changed objects", objectChanges)}
        {/if}
        {#if addedRemovedObjects.length}
          <details class="more">
            <summary>Settings of added and removed objects <span class="count">{addedRemovedObjects.length.toLocaleString()}</span></summary>
            {#each addedRemovedObjects as o (o.path)}
              {@render propertyTable(o)}
            {/each}
          </details>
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

{#snippet propertyTable(o: ObjectPropertyChanges)}
  <div class="props">
    <div class="props-head {o.status ?? ''}">
      {#if o.status}<span class="sign">{SIGN[o.status]}</span>{/if}
      <span class="obj mono" title={o.path}>{shortPath(o.path)}</span>
      <span class="cls dim mono">{o.class}</span>
    </div>
    <table class="mono">
      <tbody>
        {#each o.changes as c (c.name)}
          <tr>
            <td class="pname" title={c.name}>{c.name}</td>
            <td class="before">{@render propValue(c.before)}</td>
            <td class="after">{@render propValue(c.after)}</td>
          </tr>
        {/each}
      </tbody>
    </table>
  </div>
{/snippet}

{#snippet propValue(v: string | null)}
  {#if v === null}
    <span class="dim">—</span>
  {:else}
    {@const color = swatch(v)}
    {#if color}<span class="swatch" style="background: {color}"></span>{/if}<span class="pval">{v}</span>
  {/if}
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
  .tabs {
    display: flex;
    gap: 2px;
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
  }
  .tabs .active {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .badge {
    margin-left: 6px;
    padding: 0 5px;
    border-radius: 8px;
    font-size: 10px;
    background: var(--modified);
    color: var(--bg);
  }
  .graph-tabs {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
  }
  .graph-tabs .active {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .graph-tabs .added {
    color: var(--added);
  }
  .graph-tabs .removed {
    color: var(--deleted);
    text-decoration: line-through;
  }
  .graph-wrap {
    flex: 1;
    min-height: 0;
  }
  .scene-wrap {
    display: flex;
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
  .props {
    margin: 4px 12px 10px;
    border: 1px solid var(--border);
    border-radius: 4px;
    overflow: hidden;
  }
  .props-head {
    display: flex;
    gap: 8px;
    align-items: baseline;
    padding: 4px 8px;
    background: var(--bg-2);
    border-bottom: 1px solid var(--border);
    font-size: 12px;
  }
  .props-head.added .sign {
    color: var(--added);
  }
  .props-head.removed .sign {
    color: var(--deleted);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
    table-layout: fixed;
  }
  td {
    padding: 2px 8px;
    vertical-align: top;
    overflow-wrap: anywhere;
    white-space: pre-wrap;
  }
  tr + tr td {
    border-top: 1px solid var(--border);
  }
  .pname {
    width: 34%;
    color: var(--text-dim);
  }
  td.before {
    background: var(--deleted-bg);
  }
  td.after {
    background: var(--added-bg);
  }
  .swatch {
    display: inline-block;
    width: 10px;
    height: 10px;
    margin-right: 6px;
    border: 1px solid var(--border);
    border-radius: 2px;
    vertical-align: -1px;
  }
  .more {
    padding: 4px 0 8px;
  }
  .more summary {
    cursor: pointer;
    padding: 4px 12px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-dim);
  }
  .toggle {
    margin: 4px 12px 12px;
  }
  .empty {
    padding: 24px;
    text-align: center;
  }
</style>
