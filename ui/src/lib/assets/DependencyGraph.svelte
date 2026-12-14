<script lang="ts">
  import { tick } from "svelte";
  import { errorText } from "../api";
  import { assetsApi, kindLabel, type Dependencies, type DepKind, type DepLink, type DepNode } from "../assetsApi";
  import Icon from "../Icon.svelte";
  import FileThumb from "./FileThumb.svelte";
  import { baseName, cachedPicture, dirName } from "./files";

  // The asset in the middle, what it uses on the left (other assets, loose
  // files in no asset, missing files and engine packages), the assets that use
  // it on the right. Lines are drawn between them; selecting a node lists the
  // file-to-file references behind its line.
  let {
    assetId,
    name,
    kind,
    latest,
    thumb,
    fileCount,
    reloadKey,
    onAddFiles,
    onOpenAsset,
  }: {
    assetId: string;
    name: string;
    kind: string;
    latest: string | null;
    thumb: string | null;
    fileCount: number;
    reloadKey?: unknown;
    /** Adds loose files to this asset. */
    onAddFiles: (paths: string[]) => void;
    onOpenAsset: (id: string, name: string) => void;
  } = $props();

  let deps = $state<Dependencies | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(false);
  let selected = $state<string | null>(null);
  let showAll = $state<Record<string, boolean>>({});
  let assetThumbs = $state<Record<string, string | null>>({});

  $effect(() => {
    const id = assetId;
    void reloadKey;
    let stale = false;
    loading = true;
    assetsApi
      .dependencies(id)
      .then((d) => {
        if (stale) return;
        deps = d;
        error = null;
        for (const n of [...d.uses, ...d.usedBy])
          if (n.kind === "asset" && !(n.id in assetThumbs))
            cachedPicture(`asset:${n.id}`, () => assetsApi.thumbnail(n.id)).then((t) => (assetThumbs[n.id] = t));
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

  const FILE_LIMIT = 10;
  const nodeKey = (side: "uses" | "usedBy", n: { kind: DepKind; id: string }) => `${side}:${n.kind}:${n.id}`;

  /** The left column (what this asset uses), grouped; engine packages share one node. */
  const left = $derived.by(() => {
    const uses = deps?.uses ?? [];
    const limited = (title: string, hint: string, nodes: DepNode[]) => ({
      title,
      hint,
      nodes: showAll[title] ? nodes : nodes.slice(0, FILE_LIMIT),
      more: showAll[title] ? 0 : Math.max(0, nodes.length - FILE_LIMIT),
    });
    const external = uses.filter((n) => n.kind === "external");
    const groups: { title: string; hint: string; nodes: DepNode[]; more: number }[] = [
      { title: "Assets", hint: "Other assets this one uses", nodes: uses.filter((n) => n.kind === "asset"), more: 0 },
      limited(
        "Loose files",
        "Used, but part of no asset: restoring a version does not bring them back",
        uses.filter((n) => n.kind === "file"),
      ),
      limited("Missing", "Referenced, but not in the project", uses.filter((n) => n.kind === "missing")),
    ];
    if (external.length)
      groups.push({
        title: "Engine & plugins",
        hint: "Outside the project",
        nodes: [
          {
            kind: "external",
            id: "*",
            name: `${external.length} ${external.length === 1 ? "package" : "packages"}`,
            assetKind: null,
            latest: null,
            included: false,
            links: external.flatMap((n) => n.links),
          },
        ],
        more: 0,
      });
    return groups.filter((g) => g.nodes.length);
  });

  const selectedNode = $derived.by(() => {
    if (!selected || !deps) return null;
    if (selected === "main") return null;
    for (const n of deps.usedBy) if (nodeKey("usedBy", n) === selected) return { side: "usedBy" as const, node: n };
    for (const g of left) for (const n of g.nodes) if (nodeKey("uses", n) === selected) return { side: "uses" as const, node: n };
    return null;
  });

  // ---- lines ----
  let canvas = $state<HTMLElement>();
  let mainEl = $state<HTMLElement>();
  let edges = $state<{ key: string; d: string; kind: DepKind; soft: boolean; width: number; included: boolean }[]>([]);
  let size = $state({ w: 0, h: 0 });

  async function layout() {
    await tick();
    if (!canvas || !mainEl) return;
    const box = canvas.getBoundingClientRect();
    const m = mainEl.getBoundingClientRect();
    size = { w: box.width, h: canvas.scrollHeight };
    const out: typeof edges = [];
    const width = (n: DepNode) => Math.min(5, 1.2 + Math.log2(1 + n.links.length) * 0.8);
    const soft = (n: DepNode) => n.links.length > 0 && n.links.every((l) => l.soft);
    for (const el of canvas.querySelectorAll<HTMLElement>("[data-node]")) {
      const key = el.dataset.node!;
      const r = el.getBoundingClientRect();
      const uses = key.startsWith("uses:");
      const node = uses ? left.flatMap((g) => g.nodes).find((n) => nodeKey("uses", n) === key) : deps?.usedBy.find((n) => nodeKey("usedBy", n) === key);
      if (!node) continue;
      const ny = r.top + r.height / 2 - box.top;
      const my = m.top + m.height / 2 - box.top;
      // Arrows point from the referencing side to the referenced one: from this
      // asset to what it uses (left), from the users (right) to this asset.
      const [x1, y1, x2, y2] = uses
        ? [m.left - box.left, my, r.right - box.left, ny]
        : [r.left - box.left, ny, m.right - box.left, my];
      const dx = Math.max(30, Math.abs(x2 - x1) * 0.5);
      out.push({
        key,
        d: `M${x1},${y1} C${x1 - dx},${y1} ${x2 + dx},${y2} ${x2},${y2}`,
        kind: node.kind,
        soft: soft(node),
        width: width(node),
        included: node.included,
      });
    }
    edges = out;
  }

  $effect(() => {
    void deps;
    void left;
    layout();
  });
  $effect(() => {
    if (!canvas) return;
    const ro = new ResizeObserver(() => layout());
    ro.observe(canvas);
    return () => ro.disconnect();
  });

  const KIND_LABEL: Record<DepKind, string> = { asset: "Asset", file: "Loose file", missing: "Missing", external: "Engine" };

  /** Links of the selected node, grouped by the file of this asset they start or end at. */
  function grouped(side: "uses" | "usedBy", links: DepLink[]): [string, DepLink[]][] {
    const m = new Map<string, DepLink[]>();
    for (const l of links) {
      const k = side === "uses" ? l.from : l.to;
      m.set(k, [...(m.get(k) ?? []), l]);
    }
    return [...m.entries()];
  }
</script>

<div class="deps">
  {#if error}
    <p class="err">{error}</p>
  {:else if !deps}
    <p class="dim loading"><span class="spin"><Icon name="fetch" size={14} /></span> Reading the asset's files…</p>
  {:else}
    <div class="summary">
      <span><strong>{deps.uses.filter((n) => n.kind === "asset").length}</strong> assets used</span>
      <span><strong>{deps.usedBy.length}</strong> assets use this one</span>
      {#if deps.uses.some((n) => n.kind === "file")}
        <span class="warn"><strong>{deps.uses.filter((n) => n.kind === "file").length}</strong> loose files</span>
      {/if}
      {#if deps.uses.some((n) => n.kind === "missing")}
        <span class="bad"><strong>{deps.uses.filter((n) => n.kind === "missing").length}</strong> missing</span>
      {/if}
      <span class="dim">{deps.scanned.toLocaleString()} files read{#if deps.internal.length} · {deps.internal.length} references inside the asset{/if}</span>
      {#if loading}<span class="spin dim"><Icon name="fetch" size={12} /></span>{/if}
      <span class="legend">
        <span><i class="l asset"></i>hard</span>
        <span><i class="l asset soft"></i>soft</span>
        <span><i class="l included"></i>included</span>
      </span>
    </div>

    {#if !deps.unreal && !deps.unity && deps.uses.length === 0 && deps.usedBy.length === 0}
      <p class="dim note">
        No Unreal or Unity project was found, so no references could be read from the files. Assets listed in the
        manifest's <code>includes</code> show up here.
      </p>
    {/if}

    <div class="canvas" bind:this={canvas}>
      <svg class="lines" width={size.w} height={size.h} aria-hidden="true">
        <defs>
          {#each ["asset", "file", "missing", "external", "included"] as k (k)}
            <marker id="arrow-{k}" viewBox="0 0 10 10" refX="9" refY="5" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
              <path d="M0,0 L10,5 L0,10 z" class="m {k}" />
            </marker>
          {/each}
        </defs>
        {#each edges as e (e.key)}
          <path
            d={e.d}
            class="edge {e.included ? 'included' : e.kind}"
            class:soft={e.soft}
            class:hl={selected === e.key}
            class:faded={selected && selected !== "main" && selected !== e.key}
            stroke-width={selected === e.key ? e.width + 1.5 : e.width}
            marker-end="url(#arrow-{e.included ? 'included' : e.kind})"
          />
        {/each}
      </svg>

      <div class="col left">
        <h4>Uses</h4>
        {#each left as g (g.title)}
          <p class="group" title={g.hint}>{g.title}</p>
          {#each g.nodes as n (n.kind + n.id)}
            {@render node("uses", n)}
          {/each}
          {#if g.more}
            <button class="more" onclick={() => (showAll[g.title] = true)}>+ {g.more} more</button>
          {/if}
        {:else}
          <p class="none">Uses nothing outside itself.</p>
        {/each}
      </div>

      <div class="col mid">
        <button class="main" class:sel={selected === "main"} bind:this={mainEl} onclick={() => (selected = selected === "main" ? null : "main")}>
          <span class="mthumb">{#if thumb}<img src={thumb} alt="" />{:else}<Icon name="layers" size={30} />{/if}</span>
          <span class="mname">{name}</span>
          <span class="msub">{kindLabel(kind)} · {latest ?? "no version"} · {fileCount.toLocaleString()} files</span>
        </button>
      </div>

      <div class="col right">
        <h4 title="Assets whose files reference this asset's files">Used by</h4>
        {#each deps.usedBy as n (n.id)}
          {@render node("usedBy", n)}
        {:else}
          <p class="none">No other asset uses it.</p>
        {/each}
      </div>
    </div>

    {#if selectedNode}
      {@const { side, node: n } = selectedNode}
      <div class="detail">
        <div class="dhead">
          <span class="dkind {n.kind}">{KIND_LABEL[n.kind]}</span>
          <strong>{n.kind === "external" ? "Engine & plugin packages" : n.name}</strong>
          {#if n.kind === "file" || n.kind === "missing"}<span class="mono dim">{n.id}</span>{/if}
          <span class="spacer"></span>
          {#if n.kind === "asset"}
            <button onclick={() => onOpenAsset(n.id, n.name)}><Icon name="external" size={12} /> Open asset</button>
          {:else if n.kind === "file" && side === "uses"}
            <button title="Make this file part of {name}" onclick={() => onAddFiles([n.id])}><Icon name="plus" size={12} /> Add to {name}</button>
          {/if}
          <button class="tiny" aria-label="Close" onclick={() => (selected = null)}><Icon name="x" size={12} /></button>
        </div>
        {#if n.included && !n.links.length}
          <p class="dim pad">Listed in the manifest's <code>includes</code>; no file references were found.</p>
        {/if}
        <ul>
          {#each grouped(side, n.links) as [file, links] (file)}
            <li>
              <span class="from"><FileThumb path={file} size={22} /> <span title={file}>{baseName(file)}</span></span>
              <span class="arrow">{side === "uses" ? "uses" : "is used by"}</span>
              <span class="tos">
                {#each links as l (l.from + l.to)}
                  {@const other = side === "uses" ? l.to : l.from}
                  <span class="to" title={other}>
                    {#if n.kind === "external" || n.kind === "missing"}<span class="mono">{other}</span>{:else}<FileThumb path={other} size={18} picture={false} />{baseName(other)}<small>{dirName(other)}</small>{/if}
                    {#if l.soft}<em>soft</em>{/if}
                  </span>
                {/each}
              </span>
            </li>
          {/each}
        </ul>
      </div>
    {/if}

    {#if deps.failed.length || deps.truncated}
      <details class="failed">
        <summary>
          {#if deps.truncated}Only the first {deps.scanned.toLocaleString()} files were read.{/if}
          {#if deps.failed.length}{deps.failed.length} {deps.failed.length === 1 ? "file" : "files"} could not be read.{/if}
        </summary>
        <ul>
          {#each deps.failed as [p, why] (p)}<li><span class="mono">{p}</span> <span class="dim">{why}</span></li>{/each}
        </ul>
      </details>
    {/if}
  {/if}
</div>

{#snippet node(side: "uses" | "usedBy", n: DepNode)}
  {@const key = nodeKey(side, n)}
  <button
    class="node {n.kind}"
    class:sel={selected === key}
    class:included={n.included}
    data-node={key}
    onclick={() => (selected = selected === key ? null : key)}
    ondblclick={() => n.kind === "asset" && onOpenAsset(n.id, n.name)}
    title={n.kind === "file" || n.kind === "missing" ? n.id : n.name}
  >
    {#if n.kind === "asset"}
      <span class="nthumb">{#if assetThumbs[n.id]}<img src={assetThumbs[n.id]} alt="" />{:else}<Icon name="layers" size={14} />{/if}</span>
    {:else if n.kind === "file"}
      <FileThumb path={n.id} size={28} />
    {:else if n.kind === "missing"}
      <span class="nthumb bad"><Icon name="alert" size={14} /></span>
    {:else}
      <span class="nthumb"><Icon name="code" size={14} /></span>
    {/if}
    <span class="ntext">
      <span class="nname">{n.name}</span>
      <span class="nsub">
        {#if n.kind === "asset"}{n.assetKind ? kindLabel(n.assetKind) : ""}{#if n.latest} · {n.latest}{/if}{:else if n.kind === "file" || n.kind === "missing"}{dirName(n.id)}{:else}{deps?.unity && !deps.unreal ? "Built-in, packages" : deps?.unity ? "Engine, packages" : "/Script, /Engine, …"}{/if}
      </span>
    </span>
    {#if n.included}<span class="badge">included</span>{/if}
    {#if n.links.length}<span class="count" title="{n.links.length} references">{n.links.length}</span>{/if}
  </button>
{/snippet}

<style>
  .deps {
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .deps > * {
    flex: none;
  }
  .summary {
    display: flex;
    align-items: center;
    gap: 14px;
    flex-wrap: wrap;
    font-size: 12px;
  }
  .summary .warn {
    color: var(--modified);
  }
  .summary .bad {
    color: #ff8a80;
  }
  .legend {
    margin-left: auto;
    display: flex;
    gap: 12px;
    color: var(--text-dim);
  }
  .legend span {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .l {
    width: 20px;
    height: 0;
    border-top: 2px solid var(--accent);
  }
  .l.soft {
    border-top-style: dashed;
  }
  .l.included {
    border-top-color: #c792ea;
  }
  .note {
    margin: 0;
    font-size: 12px;
  }
  .canvas {
    position: relative;
    display: grid;
    grid-template-columns: minmax(220px, 1.2fr) minmax(170px, 230px) minmax(180px, 1fr);
    column-gap: 72px;
    padding: 8px 4px 16px;
    min-height: 260px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background:
      radial-gradient(circle, color-mix(in srgb, var(--border) 70%, transparent) 1px, transparent 1px) 0 0 / 18px 18px,
      var(--bg);
    padding-inline: 16px;
  }
  .lines {
    position: absolute;
    inset: 0;
    pointer-events: none;
    overflow: visible;
  }
  .edge {
    fill: none;
    stroke: var(--accent);
    opacity: 0.75;
    transition: opacity 0.15s;
  }
  .edge.file {
    stroke: var(--modified);
  }
  .edge.missing {
    stroke: #ff8a80;
  }
  .edge.external {
    stroke: var(--text-dim);
    opacity: 0.45;
  }
  .edge.included {
    stroke: #c792ea;
  }
  .edge.soft {
    stroke-dasharray: 6 5;
  }
  .edge.hl {
    opacity: 1;
  }
  .edge.faded {
    opacity: 0.15;
  }
  .m {
    fill: var(--accent);
  }
  .m.file {
    fill: var(--modified);
  }
  .m.missing {
    fill: #ff8a80;
  }
  .m.external {
    fill: var(--text-dim);
  }
  .m.included {
    fill: #c792ea;
  }
  .col {
    position: relative;
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
  }
  .mid {
    justify-content: center;
  }
  h4 {
    margin: 4px 0 4px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-dim);
  }
  .group {
    margin: 6px 0 0;
    font-size: 11px;
    color: var(--text-dim);
    cursor: help;
  }
  .none {
    margin: 0;
    font-size: 12px;
    color: var(--text-dim);
  }
  .main {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 14px 12px 12px;
    border: 2px solid var(--accent);
    border-radius: 12px;
    background: var(--bg-2);
    box-shadow: 0 0 0 4px var(--accent-soft);
    font-weight: normal;
  }
  .main.sel {
    background: var(--bg-3);
  }
  .mthumb {
    width: 84px;
    height: 84px;
    display: grid;
    place-items: center;
    border-radius: 9px;
    overflow: hidden;
    background: var(--bg-3);
    color: var(--text-dim);
  }
  .mthumb img,
  .nthumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .mname {
    font-weight: 700;
    font-size: 14px;
    text-align: center;
    word-break: break-word;
  }
  .msub {
    font-size: 11px;
    color: var(--text-dim);
    text-align: center;
  }
  .node {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 8px;
    border: 1px solid var(--border);
    border-left: 3px solid var(--accent);
    border-radius: 8px;
    background: var(--bg-2);
    text-align: left;
    font-weight: normal;
    min-width: 0;
  }
  .node:hover {
    background: var(--bg-3);
  }
  .node.sel {
    border-color: var(--accent);
    box-shadow: 0 0 0 2px var(--accent-soft);
  }
  .node.file {
    border-left-color: var(--modified);
  }
  .node.missing {
    border-left-color: #ff8a80;
  }
  .node.external {
    border-left-color: var(--text-dim);
  }
  .node.included {
    border-left-color: #c792ea;
  }
  .nthumb {
    width: 28px;
    height: 28px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 6px;
    overflow: hidden;
    background: var(--bg-3);
    color: var(--text-dim);
  }
  .nthumb.bad {
    color: #ff8a80;
  }
  .ntext {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    line-height: 1.3;
  }
  .nname,
  .nsub {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .nname {
    font-size: 12px;
    font-weight: 600;
  }
  .nsub {
    font-size: 10px;
    color: var(--text-dim);
    font-family: var(--mono);
  }
  .badge {
    font-size: 9px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: #c792ea;
  }
  .count {
    flex: none;
    min-width: 18px;
    padding: 0 5px;
    border-radius: 9px;
    font-size: 10px;
    line-height: 16px;
    text-align: center;
    background: var(--bg-3);
    border: 1px solid var(--border);
    color: var(--text-dim);
  }
  .more {
    font-size: 11px;
    padding: 3px 8px;
    align-self: flex-start;
  }
  .detail {
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-2);
    overflow: hidden;
  }
  .dhead {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--border);
    font-size: 12px;
  }
  .dhead button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    padding: 3px 9px;
  }
  .dkind {
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--accent-soft);
    color: var(--accent);
  }
  .dkind.file {
    color: var(--modified);
    background: rgba(227, 179, 65, 0.12);
  }
  .dkind.missing {
    color: #ff8a80;
    background: rgba(255, 138, 128, 0.12);
  }
  .dkind.external {
    color: var(--text-dim);
    background: var(--bg-3);
  }
  .detail ul {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 260px;
    overflow: auto;
  }
  .detail li {
    display: grid;
    grid-template-columns: minmax(0, 220px) auto 1fr;
    gap: 10px;
    align-items: start;
    padding: 6px 10px;
    font-size: 12px;
  }
  .detail li + li {
    border-top: 1px solid var(--border);
  }
  .from {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .from span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .arrow {
    color: var(--text-dim);
    font-size: 11px;
    padding-top: 3px;
  }
  .tos {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
  }
  .to {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    white-space: nowrap;
  }
  .to small {
    color: var(--text-dim);
    font-family: var(--mono);
    font-size: 10px;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .to em {
    font-style: normal;
    font-size: 10px;
    color: var(--text-dim);
    border: 1px dashed var(--border-hover);
    border-radius: 4px;
    padding: 0 4px;
  }
  .failed {
    font-size: 12px;
    color: var(--text-dim);
  }
  .failed ul {
    margin: 6px 0 0;
    padding-left: 16px;
  }
  .spacer {
    flex: 1;
  }
  .mono {
    font-family: var(--mono);
    font-size: 11px;
  }
  .dim {
    color: var(--text-dim);
  }
  .pad {
    padding: 8px 10px;
    margin: 0;
    font-size: 12px;
  }
  .err {
    color: #ffb4b0;
    white-space: pre-wrap;
  }
  .loading {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  button.tiny {
    padding: 3px 5px;
    border: none;
    background: none;
    color: var(--text-dim);
  }
  code {
    font-family: var(--mono);
    font-size: 11px;
  }
  .spin {
    display: inline-grid;
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
