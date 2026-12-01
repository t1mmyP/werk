<script lang="ts">
  import type { Snippet } from "svelte";
  import { api, KIND_LETTER, type AssetSource, type ChangeKind, type ToeCompare, type ToeNetwork } from "../api";
  import NetworkEditor from "./NetworkEditor.svelte";
  import ParamPanel from "./ParamPanel.svelte";
  import { familyColor, opPath, startNetwork } from "./td";

  // Shows a TouchDesigner project (.toe) or component (.tox) as its networks.
  // With two versions: what was added, removed, changed or rewired, listed on
  // the left and outlined in the network editor; the selected operator's
  // parameters on the right. A side is null when the file did not exist there.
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

  let data = $state<ToeCompare | null>(null);
  let error = $state<string | null>(null);
  let shownPath: string | null = null;

  /** Network being looked at, and the selected operator in it ("@settings" for project settings). */
  let netPath = $state<string | null>(null);
  let selected = $state<string | null>(null);
  let focusTick = $state(0);
  let showChanges = $state(true);

  $effect(() => {
    const p = path;
    const sources = { before, after };
    void reloadKey;
    // A different file starts empty; a refresh of the same file keeps the
    // view (and the network the user is in) until the new data is in.
    if (p !== shownPath) {
      shownPath = p;
      data = null;
      netPath = null;
      backStack = [];
      forwardStack = [];
      selected = null;
    }
    error = null;
    let stale = false;
    api
      .touchdesignerFile(sources.before, sources.after)
      .then((d) => !stale && (data = d))
      .catch((e) => !stale && (error = String(e)));
    return () => (stale = true);
  });

  const single = $derived(kind === null || !data?.before || !data?.after);
  const networks = $derived(data?.diff?.networks ?? []);
  const byPath = $derived(new Map(networks.map((n) => [n.path, n])));
  const network = $derived<ToeNetwork | null>(
    (netPath !== null ? byPath.get(netPath) : null) ?? byPath.get(startNetwork(networks, single)) ?? null,
  );
  const settingsChanged = $derived((data?.diff?.settings ?? []).filter((s) => s.status));
  const selectedNode = $derived(network?.nodes.find((n) => n.name === selected) ?? null);

  const changedNetworks = $derived(networks.filter((n) => n.changes > 0));
  const totals = $derived.by(() => {
    const t = { added: 0, removed: 0, changed: 0, moved: 0, wires: 0 };
    for (const n of networks) {
      for (const o of n.nodes) {
        if (o.status) t[o.status]++;
        else if (o.moved) t.moved++;
      }
      t.wires += n.links.filter((l) => l.status).length;
    }
    return t;
  });
  const sideError = $derived(data?.before?.error ?? data?.after?.error ?? null);

  // Visited networks, like a browser history: Esc / mouse back steps back,
  // mouse forward steps forward again.
  type Place = { path: string; selected: string | null };
  let backStack = $state<Place[]>([]);
  let forwardStack = $state<Place[]>([]);

  function go(place: Place, push: "back" | "forward" | null) {
    if (network) {
      const here = { path: network.path, selected };
      if (push === "back") backStack = [...backStack.slice(-99), here];
      else if (push === "forward") forwardStack = [...forwardStack, here];
    }
    netPath = place.path;
    selected = place.selected;
    if (place.selected) focusTick++;
  }

  function navigate(p: string, select: string | null = null) {
    if (network && p === network.path) return;
    forwardStack = [];
    go({ path: p, selected: select }, "back");
  }

  function reveal(net: string, name: string | null) {
    if (network && net === network.path) {
      selected = name;
      focusTick++;
      return;
    }
    forwardStack = [];
    go({ path: net, selected: name }, "back");
  }

  /** Back to the last network visited; with no history, up to the parent. */
  function back() {
    const prev = backStack.at(-1);
    if (prev) {
      backStack = backStack.slice(0, -1);
      go(prev, "forward");
    } else if (network?.path) {
      const i = network.path.lastIndexOf("/");
      go({ path: i < 0 ? "" : network.path.slice(0, i), selected: network.path.split("/").pop()! }, "forward");
    }
  }

  function forward() {
    const next = forwardStack.at(-1);
    if (!next) return;
    forwardStack = forwardStack.slice(0, -1);
    go(next, "back");
  }

  /** Mouse back / forward buttons (3 and 4). Handled on release, and the
   *  default is stopped so the webview doesn't navigate the page. */
  function onMouseUp(e: MouseEvent) {
    if (e.button === 3) back();
    else if (e.button === 4) forward();
    else return;
    e.preventDefault();
  }
  const stopNav = (e: MouseEvent) => {
    if (e.button === 3 || e.button === 4) e.preventDefault();
  };

  const SIGN = { added: "+", removed: "−", changed: "~" } as const;
  const name = (p: string) => (p ? p.split("/").pop()! : "/");
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="toe" onmouseup={onMouseUp} onmousedown={stopNav} onauxclick={stopNav}>
  <div class="header">
    {#if kind}<span class="kind kind-{kind}">{KIND_LETTER[kind]}</span>{/if}
    {#if oldPath}<span class="dim">{oldPath} →</span>{/if}
    <span class="path">{path}</span>
    {#if data}
      {@const b = data.before?.build}
      {@const a = data.after?.build}
      {#if b || a}
        <span class="build dim small" title="TouchDesigner build that saved this version">
          {#if b && a && b !== a && !single}TouchDesigner {b} → {a}{:else}TouchDesigner {a ?? b}{/if}
        </span>
      {/if}
    {/if}
    <span class="spacer"></span>
    {@render actions?.()}
  </div>

  {#if error}
    <div class="empty dim">{error}</div>
  {:else if !data}
    <div class="empty dim">Unpacking with toeexpand…</div>
  {:else if sideError || !data.diff}
    <div class="empty">
      <p>{sideError ?? "This file could not be read."}</p>
      {#if data.before && data.after}
        <p class="dim small">
          Before: {data.before.error ?? `${data.before.operators} operators`} · After: {data.after.error ?? `${data.after.operators} operators`}
        </p>
      {/if}
    </div>
  {:else if network}
    <div class="body">
      {#if !single && showChanges}
        <aside class="changes">
          <div class="summary">
            {#if totals.added}<span class="added">+{totals.added}</span>{/if}
            {#if totals.removed}<span class="removed">−{totals.removed}</span>{/if}
            {#if totals.changed}<span class="changed">~{totals.changed}</span>{/if}
            {#if totals.moved}<span class="dim">{totals.moved} moved</span>{/if}
            {#if totals.wires}<span class="dim">{totals.wires} wires</span>{/if}
            <span class="spacer"></span>
            <button class="ghost tiny" title="Hide the list" onclick={() => (showChanges = false)}>‹</button>
          </div>
          <div class="list">
            {#if settingsChanged.length}
              <button class="item changed" class:sel={selected === "@settings"} onclick={() => (selected = "@settings")}>
                <span class="sign">~</span><span class="label">Project settings</span>
              </button>
            {/if}
            {#each changedNetworks as n (n.path)}
              <button class="net" class:here={n === network} onclick={() => reveal(n.path, null)} title={opPath(n.path)}>
                <span class="mono">{opPath(n.path)}</span>
                {#if n.status}<span class="dim">{n.status}</span>{/if}
              </button>
              {#each n.nodes.filter((o) => o.status || o.moved) as o (o.name)}
                <button
                  class="item {o.status ?? 'moved'}"
                  class:sel={n === network && selected === o.name}
                  onclick={() => reveal(n.path, o.name)}
                >
                  <span class="sign">{o.status ? SIGN[o.status] : "↔"}</span>
                  <span class="dot" style="background: {familyColor(o.family)}"></span>
                  <span class="label">{o.name}</span>
                  <span class="what dim">{o.opType}</span>
                </button>
              {/each}
              {#each n.links.filter((l) => l.status) as l (l.to + l.index + l.comp + l.from + l.status)}
                <button class="item {l.status}" onclick={() => reveal(n.path, l.to)}>
                  <span class="sign">{SIGN[l.status!]}</span>
                  <span class="label wire">{l.from} → {l.to}</span>
                  <span class="what dim">wire</span>
                </button>
              {/each}
            {/each}
            {#if !changedNetworks.length && !settingsChanged.length}
              <p class="dim small none">
                No operators, parameters or wires changed. TouchDesigner may have saved only viewer or panel state.
              </p>
            {/if}
          </div>
        </aside>
      {:else if !single}
        <button class="ghost tiny reopen" title="Show the list of changes" onclick={() => (showChanges = true)}>›</button>
      {/if}

      <div class="canvas">
        <NetworkEditor
          {network}
          networks={byPath}
          {single}
          bind:selected
          {focusTick}
          onNavigate={navigate}
          onBack={back}
          canBack={backStack.length > 0}
        />
      </div>

      <div class="params">
        <ParamPanel
          node={selectedNode}
          links={network.links}
          {single}
          settings={selected === "@settings" ? (data.diff.settings ?? []) : null}
        />
      </div>
    </div>
  {:else}
    <div class="empty dim">No operators in this file.</div>
  {/if}
</div>

<style>
  .toe {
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
  .build {
    white-space: nowrap;
  }
  .spacer {
    flex: 1;
  }
  .small {
    font-size: 11px;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: flex;
    position: relative;
  }
  .canvas {
    flex: 1;
    min-width: 0;
  }
  .params {
    width: 300px;
    flex: none;
    border-left: 1px solid #111;
  }
  .changes {
    width: 230px;
    flex: none;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    min-height: 0;
  }
  .summary {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 5px 8px;
    font-size: 12px;
    border-bottom: 1px solid var(--border);
  }
  .summary .added {
    color: var(--added);
  }
  .summary .removed {
    color: var(--deleted);
  }
  .summary .changed {
    color: var(--modified);
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 4px 0 12px;
  }
  .net {
    display: flex;
    gap: 6px;
    width: 100%;
    padding: 8px 10px 3px;
    background: none;
    border: none;
    color: var(--text-dim);
    font-size: 11px;
    text-align: left;
    cursor: pointer;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .net:hover,
  .net.here {
    color: var(--text);
  }
  .item {
    display: flex;
    align-items: baseline;
    gap: 6px;
    width: 100%;
    padding: 2px 10px 2px 14px;
    background: none;
    border: none;
    color: var(--text);
    font-size: 12px;
    text-align: left;
    cursor: pointer;
    min-width: 0;
  }
  .item:hover {
    background: var(--accent-soft);
  }
  .item.sel {
    background: var(--selection);
  }
  .sign {
    width: 10px;
    flex: none;
  }
  .item.added .sign {
    color: var(--added);
  }
  .item.removed .sign {
    color: var(--deleted);
  }
  .item.changed .sign,
  .item.moved .sign {
    color: var(--modified);
  }
  .item.removed .label {
    text-decoration: line-through;
    color: var(--text-dim);
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 1px;
    flex: none;
    align-self: center;
  }
  .label {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .wire {
    font-family: var(--mono);
    font-size: 11px;
  }
  .what {
    margin-left: auto;
    flex: none;
    font-size: 11px;
  }
  .none {
    padding: 8px 12px;
    margin: 0;
  }
  .reopen {
    position: absolute;
    left: 4px;
    bottom: 8px;
    z-index: 1;
  }
  .empty {
    padding: 24px;
    text-align: center;
  }
</style>
