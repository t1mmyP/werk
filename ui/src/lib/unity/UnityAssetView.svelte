<script lang="ts">
  import type { Snippet } from "svelte";
  import {
    api,
    KIND_LETTER,
    type AssetSource,
    type ChangeKind,
    type UnityCompare,
    type UnityObjectDiff,
    type UnityPropertyChange,
  } from "../api";
  import { assetPath, prettyProperty, unityColor } from "./values";

  // Shows a Unity YAML file (scene, prefab, material, .meta, …): what kind of
  // asset it is and which values changed, object by object. References are
  // shown as asset paths. A side is null when the file did not exist there.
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

  /** Objects shown before "Show all". */
  const PAGE = 100;

  let data = $state<UnityCompare | null>(null);
  let error = $state<string | null>(null);
  let shownPath: string | null = null;
  let showNoise = $state(false);
  let limit = $state(PAGE);

  $effect(() => {
    const p = path;
    const sources = { before, after };
    void reloadKey;
    // A different file starts empty; a refresh of the same file keeps the old
    // view until the new data is in, so it does not flicker.
    if (p !== shownPath) {
      shownPath = p;
      data = null;
      showNoise = false;
      limit = PAGE;
    }
    error = null;
    let stale = false;
    api
      .unityAsset(sources.before, sources.after)
      .then((d) => !stale && (data = d))
      .catch((e) => !stale && (error = String(e)));
    return () => (stale = true);
  });

  /** One column of values: a single version, or a file that was added or deleted. */
  const oneSided = $derived(kind === null || !data?.before || !data?.after);
  const current = $derived(data?.after?.info ?? data?.before?.info ?? null);
  const sideErrors = $derived(
    [
      data?.before?.error && { label: "Before", text: data.before.error },
      data?.after?.error && { label: kind === null ? "" : "After", text: data.after.error },
    ].filter((e): e is { label: string; text: string } => !!e),
  );
  const isMeta = $derived(path.toLowerCase().endsWith(".meta"));

  const visible = (o: UnityObjectDiff) => (showNoise ? o.changes : o.changes.filter((c) => !c.noise));
  const objects = $derived(
    (data?.diff?.objects ?? []).filter((o) => o.status || visible(o).length),
  );
  const noiseCount = $derived(
    (data?.diff?.objects ?? []).reduce((n, o) => n + o.changes.filter((c) => c.noise).length, 0),
  );
  const changeCount = $derived(
    (data?.diff?.objects ?? []).reduce((n, o) => n + o.changes.filter((c) => !c.noise).length, 0),
  );
  const warnings = $derived([
    ...new Set([...(data?.before?.info?.warnings ?? []), ...(data?.after?.info?.warnings ?? [])]),
  ]);

  const SIGN = { added: "+", removed: "−", changed: "~" } as const;

  function title(o: UnityObjectDiff): string {
    if (isMeta) return "Import settings";
    return o.name ?? o.class;
  }

  /** "Material · M_Test", "Scene", "TextureImporter". */
  function describe(): string {
    if (!current) return "";
    const parts = [current.mainClass, current.mainName].filter(Boolean);
    return parts.join(" · ");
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
    <div class="empty dim">Reading file…</div>
  {:else}
    <div class="body">
      <div class="summary">
        {#if current}
          <span class="what">{describe() || "Unity file"}</span>
          {#if !isMeta}
            <span class="dim">{current.objects.length.toLocaleString()} {current.objects.length === 1 ? "object" : "objects"}</span>
          {/if}
          {#if current.guid}<span class="dim mono small" title="GUID">{current.guid}</span>{/if}
        {/if}
        {#if !oneSided && data.diff}
          <span class="spacer"></span>
          <span class="dim">{changeCount.toLocaleString()} {changeCount === 1 ? "change" : "changes"}</span>
        {/if}
      </div>

      {#each sideErrors as e (e.label)}
        <div class="side-error">
          {#if e.label}<strong>{e.label}:</strong>{/if}
          {e.text}
        </div>
      {/each}

      {#if data.diff?.guidChanged}
        <div class="alert">
          <strong>The GUID changed</strong> ({data.before?.info?.guid} → {data.after?.info?.guid}). Scenes,
          prefabs and materials that use this asset lose their reference. This usually happens when a
          <code>.meta</code> file was deleted and Unity created a new one.
        </div>
      {/if}

      {#if warnings.length}
        <div class="note">Parts of this file could not be read: {warnings.join("; ")}</div>
      {/if}

      {#if data.diff}
        {#if !oneSided && !objects.length}
          <p class="hint dim">
            {#if noiseCount}
              Only automatic changes: Unity rewrote {noiseCount.toLocaleString()}
              {noiseCount === 1 ? "value" : "values"} while saving (rounding, bookkeeping) without anyone changing them.
            {:else}
              No differences in the file's values.
            {/if}
          </p>
        {/if}
        {#if noiseCount && !oneSided}
          <button class="ghost small toggle" onclick={() => (showNoise = !showNoise)}>
            {showNoise ? "Hide" : "Show"} {noiseCount.toLocaleString()} automatic {noiseCount === 1 ? "change" : "changes"}
          </button>
        {/if}

        {#each objects.slice(0, limit) as o (o.id)}
          {@render objectCard(o)}
        {/each}
        {#if objects.length > limit}
          <button class="ghost small toggle" onclick={() => (limit = objects.length)}>
            Show all {objects.length.toLocaleString()} objects
          </button>
        {/if}
      {:else if sideErrors.length}
        <p class="hint dim">Switch to YAML to see the text of the file.</p>
      {/if}
    </div>
  {/if}
</div>

{#snippet objectCard(o: UnityObjectDiff)}
  {@const rows = visible(o)}
  {@const status = oneSided ? null : o.status}
  <div class="props">
    <div class="props-head {status ?? ''}">
      {#if status}<span class="sign">{SIGN[status]}</span>{/if}
      <span class="obj">{title(o)}</span>
      {#if o.stripped}<span class="tag" title="Placeholder for an object that lives in a prefab">prefab</span>{/if}
      <span class="cls dim mono">
        {#if o.name || isMeta}{o.class}{/if}
        {#if !isMeta}<span class="id">#{o.id}</span>{/if}
      </span>
    </div>
    {#if rows.length}
      <table class="mono">
        <tbody>
          {#each rows as c (c.name)}
            {@render row(c)}
          {/each}
        </tbody>
      </table>
    {/if}
  </div>
{/snippet}

{#snippet row(c: UnityPropertyChange)}
  <tr class:noise={c.noise}>
    <td class="pname" title={c.name}>
      {prettyProperty(c.name)}
      {#if c.noise}<span class="tag" title="Rewritten by Unity while saving">auto</span>{/if}
    </td>
    {#if oneSided}
      <td class="value">{@render value(c.after ?? c.before)}</td>
    {:else}
      <td class="before">{@render value(c.before)}</td>
      <td class="after">{@render value(c.after)}</td>
    {/if}
  </tr>
{/snippet}

{#snippet value(v: string | null)}
  {#if v === null}
    <span class="dim">—</span>
  {:else if v === ""}
    <span class="dim">(empty)</span>
  {:else}
    {@const color = unityColor(v)}
    {@const asset = assetPath(v)}
    {#if color}<span class="swatch" style="background: {color}"></span>{/if}
    {#if asset}
      <span class="pval" title={v}><span class="file">{asset.name}</span>{#if asset.sub}<span class="dim"> › {asset.sub}</span>{/if} <span class="dim folder">{asset.folder}</span></span>
    {:else}
      <span class="pval">{v}</span>
    {/if}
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
    padding-bottom: 12px;
  }
  .summary {
    display: flex;
    gap: 12px;
    align-items: baseline;
    padding: 8px 12px;
    font-size: 12px;
    border-bottom: 1px solid var(--border);
  }
  .what {
    font-weight: 600;
  }
  .small {
    font-size: 11px;
  }
  .side-error,
  .note,
  .alert {
    padding: 6px 12px;
    font-size: 12px;
    border-bottom: 1px solid var(--border);
  }
  .side-error {
    color: var(--text-dim);
  }
  .note {
    color: var(--modified);
  }
  .alert {
    color: var(--deleted);
    background: var(--deleted-bg);
  }
  .hint {
    padding: 12px;
    margin: 0;
    font-size: 12px;
  }
  .toggle {
    margin: 8px 12px 0;
  }
  .props {
    margin: 10px 12px 0;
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
    font-size: 12px;
  }
  .props-head.added {
    background: var(--added-bg);
  }
  .props-head.removed {
    background: var(--deleted-bg);
  }
  .props-head.added .sign {
    color: var(--added);
  }
  .props-head.removed .sign {
    color: var(--deleted);
  }
  .props-head.changed .sign {
    color: var(--modified);
  }
  .sign {
    width: 10px;
    flex: none;
  }
  .obj {
    font-weight: 600;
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
  .id {
    margin-left: 6px;
    opacity: 0.7;
  }
  .tag {
    font-size: 10px;
    padding: 0 4px;
    border-radius: 3px;
    border: 1px solid var(--border);
    color: var(--text-dim);
    font-family: inherit;
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 12px;
    table-layout: fixed;
    border-top: 1px solid var(--border);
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
  tr.noise td {
    opacity: 0.6;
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
  .folder {
    font-size: 11px;
  }
  .empty {
    padding: 24px;
    text-align: center;
  }
</style>
