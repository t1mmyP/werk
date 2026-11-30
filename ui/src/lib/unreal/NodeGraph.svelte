<script lang="ts">
  import type { GraphDiff, GraphLink, GraphNode } from "../api";
  import { swatch } from "./values";

  // Read-only node graph (materials now, Blueprints later). Nodes sit at their
  // saved editor positions; changes are colored: added green, removed red
  // (shown faded), changed yellow. Drag to pan, wheel to zoom.
  let { graph, single = false }: { graph: GraphDiff; single?: boolean } = $props();

  type Mode = "overlay" | "before" | "after";
  let mode = $state<Mode>("overlay");

  const HEADER = 24;
  const SUB = 16;
  const ROW = 18;
  const PAD = 6;
  const CHAR = 6.6;

  type Box = { node: GraphNode; w: number; h: number; top: number; compact: boolean };

  function measure(n: GraphNode): Box {
    if (n.kind === "comment") return { node: n, w: n.width ?? 200, h: n.height ?? 100, top: 0, compact: false };
    const compact = n.title === "Reroute";
    if (compact) return { node: n, w: 28, h: 20, top: 0, compact };
    const top = HEADER + (n.subtitle ? SUB : 0) + PAD;
    const rows = Math.max(n.inputs.length, n.outputs.length, 1);
    const inW = Math.max(0, ...n.inputs.map((p) => (p.name.length + (p.value ? Math.min(24, p.value.length) + 2 : 0)) * CHAR));
    const outW = Math.max(0, ...n.outputs.map((o) => o.length * CHAR));
    const w = Math.min(
      360,
      Math.max(110, n.title.length * 7.4 + 24, (n.subtitle?.length ?? 0) * CHAR + 36, inW + outW + 44),
    );
    return { node: n, w, h: top + rows * ROW + PAD, top, compact };
  }

  const visible = (status: GraphNode["status"]) =>
    mode === "overlay" || (mode === "before" ? status !== "added" : status !== "removed");

  const boxes = $derived(graph.nodes.filter((n) => visible(n.status)).map(measure));
  const byId = $derived(new Map(boxes.map((b) => [b.node.id, b])));
  const comments = $derived(boxes.filter((b) => b.node.kind === "comment"));
  const nodes = $derived(boxes.filter((b) => b.node.kind !== "comment"));

  function inPin(b: Box, name: string): [number, number] | null {
    if (b.compact) return [b.node.x, b.node.y + b.h / 2];
    const i = b.node.inputs.findIndex((p) => p.name === name);
    if (i < 0) return null;
    return [b.node.x, b.node.y + b.top + i * ROW + ROW / 2];
  }
  function outPin(b: Box, i: number): [number, number] {
    if (b.compact) return [b.node.x + b.w, b.node.y + b.h / 2];
    return [b.node.x + b.w, b.node.y + b.top + Math.min(i, Math.max(0, b.node.outputs.length - 1)) * ROW + ROW / 2];
  }

  type Wire = { link: GraphLink; d: string };
  const wires = $derived.by(() => {
    const out: Wire[] = [];
    for (const l of graph.links) {
      if (!visible(l.status)) continue;
      const a = byId.get(l.from);
      const b = byId.get(l.to);
      if (!a || !b) continue;
      const [x1, y1] = outPin(a, l.fromOutput);
      const p2 = inPin(b, l.toInput);
      if (!p2) continue;
      const [x2, y2] = p2;
      const dx = Math.max(40, Math.abs(x2 - x1) / 2);
      out.push({ link: l, d: `M${x1},${y1} C${x1 + dx},${y1} ${x2 - dx},${y2} ${x2},${y2}` });
    }
    // Changed wires on top.
    return out.sort((a, b) => Number(!!a.link.status) - Number(!!b.link.status));
  });

  // ---- Changes list
  const changedNodes = $derived(graph.nodes.filter((n) => n.status || n.moved).filter((n) => n.kind !== "comment" || n.status));
  const linkChanges = $derived(graph.links.filter((l) => l.status));
  const titleOf = (id: string) => graph.nodes.find((n) => n.id === id)?.title ?? id;
  let selected = $state<string | null>(null);
  const selectedNode = $derived(graph.nodes.find((n) => n.id === selected) ?? null);

  // ---- Pan & zoom
  let svg = $state<SVGSVGElement | null>(null);
  let view = $state({ x: 0, y: 0, k: 1 });
  let size = $state({ w: 800, h: 500 });

  function fit() {
    const bs = boxes;
    if (!bs.length) return;
    const minX = Math.min(...bs.map((b) => b.node.x));
    const minY = Math.min(...bs.map((b) => b.node.y));
    const maxX = Math.max(...bs.map((b) => b.node.x + b.w));
    const maxY = Math.max(...bs.map((b) => b.node.y + b.h));
    const k = Math.min(1.25, (size.w - 40) / Math.max(1, maxX - minX), (size.h - 40) / Math.max(1, maxY - minY));
    view = { k, x: (size.w - (maxX - minX) * k) / 2 - minX * k, y: (size.h - (maxY - minY) * k) / 2 - minY * k };
  }

  function focus(id: string) {
    selected = id;
    const b = byId.get(id);
    if (!b) return;
    const k = Math.max(view.k, 1);
    view = { k, x: size.w / 2 - (b.node.x + b.w / 2) * k, y: size.h / 2 - (b.node.y + b.h / 2) * k };
  }

  // Fit when a different graph comes in or the container gets its size.
  let fittedFor: GraphDiff | null = null;
  $effect(() => {
    void size.w;
    void size.h;
    if (graph !== fittedFor && size.w > 0) {
      fittedFor = graph;
      fit();
    }
  });

  $effect(() => {
    if (!svg) return;
    const el = svg;
    const ro = new ResizeObserver(() => (size = { w: el.clientWidth, h: el.clientHeight }));
    ro.observe(el);
    return () => ro.disconnect();
  });

  function onWheel(e: WheelEvent) {
    e.preventDefault();
    const rect = svg!.getBoundingClientRect();
    const mx = e.clientX - rect.left;
    const my = e.clientY - rect.top;
    const k = Math.min(3, Math.max(0.05, view.k * Math.exp(-e.deltaY * 0.0015)));
    view = { k, x: mx - ((mx - view.x) * k) / view.k, y: my - ((my - view.y) * k) / view.k };
  }

  let drag = $state<{ x: number; y: number; vx: number; vy: number } | null>(null);
  function onDown(e: PointerEvent) {
    if (e.button !== 0 && e.button !== 1) return;
    drag = { x: e.clientX, y: e.clientY, vx: view.x, vy: view.y };
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  }
  function onMove(e: PointerEvent) {
    if (!drag) return;
    view = { ...view, x: drag.vx + e.clientX - drag.x, y: drag.vy + e.clientY - drag.y };
  }
  function onUp() {
    drag = null;
  }

  const clip = (s: string, w: number) => {
    const max = Math.floor(w / CHAR);
    return s.length > max ? s.slice(0, Math.max(1, max - 1)) + "…" : s;
  };
  const SIGN = { added: "+", removed: "−", changed: "~" } as const;
</script>

<div class="graph">
  <div class="canvas">
    <div class="toolbar">
      {#if !single}
        <div class="switch">
          {#each [["before", "Before"], ["overlay", "Overlay"], ["after", "After"]] as const as [m, label] (m)}
            <button class="ghost tiny" class:active={mode === m} onclick={() => (mode = m)}>{label}</button>
          {/each}
        </div>
      {/if}
      <span class="spacer"></span>
      <button class="ghost tiny" onclick={fit}>Fit</button>
    </div>
    <svg
      bind:this={svg}
      class:dragging={!!drag}
      role="img"
      aria-label="Node graph"
      onwheel={onWheel}
      onpointerdown={onDown}
      onpointermove={onMove}
      onpointerup={onUp}
      onpointercancel={onUp}
    >
      <defs>
        <pattern id="grid" width="16" height="16" patternUnits="userSpaceOnUse">
          <path d="M16 0H0V16" fill="none" class="grid-line" />
        </pattern>
      </defs>
      <rect width="100%" height="100%" fill="url(#grid)" />
      <g transform="translate({view.x},{view.y}) scale({view.k})">
        {#each comments as b (b.node.id)}
          {@const n = b.node}
          <g class="comment {n.status ?? ''}">
            <rect x={n.x} y={n.y} width={b.w} height={b.h} rx="4" style="--c: {n.color ?? 'rgb(255,255,255)'}" />
            <text x={n.x + 8} y={n.y + 18} class="comment-title">{clip(n.title, b.w - 16)}</text>
          </g>
        {/each}

        {#each wires as w (w.link.from + w.link.fromOutput + w.link.to + w.link.toInput + w.link.status)}
          <path d={w.d} class="wire {w.link.status ?? ''}" />
        {/each}

        {#each nodes as b (b.node.id)}
          {@const n = b.node}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <g
            class="node {n.kind} {single ? '' : (n.status ?? '')}"
            class:selected={selected === n.id}
            onclick={() => (selected = n.id)}
            onpointerdown={(e) => e.stopPropagation()}
          >
            {#if b.compact}
              <rect x={n.x} y={n.y} width={b.w} height={b.h} rx="10" class="body" />
            {:else}
              <rect x={n.x} y={n.y} width={b.w} height={b.h} rx="5" class="body" />
              <rect x={n.x} y={n.y} width={b.w} height={HEADER} rx="5" class="head" />
              <rect x={n.x} y={n.y + HEADER - 5} width={b.w} height="5" class="head" />
              <text x={n.x + 8} y={n.y + 16} class="title">{clip(n.title, b.w - 16)}</text>
              {#if n.subtitle}
                {@const color = swatch(n.subtitle)}
                {#if color}<rect x={n.x + 8} y={n.y + HEADER + 3} width="10" height="10" rx="2" fill={color} class="sw" />{/if}
                <text x={n.x + (color ? 22 : 8)} y={n.y + HEADER + 12} class="sub">{clip(n.subtitle, b.w - (color ? 30 : 16))}</text>
              {/if}
              {#each n.inputs as p, i (p.name)}
                {@const y = n.y + b.top + i * ROW + ROW / 2}
                <circle cx={n.x} cy={y} r="3.5" class="pin" />
                <text x={n.x + 9} y={y + 4} class="pin-label">
                  {p.name}{#if p.value}<tspan class="pin-value" dx="5">{clip(p.value, 24)}</tspan>{/if}
                </text>
              {/each}
              {#each n.outputs as o, i (i)}
                {@const y = n.y + b.top + i * ROW + ROW / 2}
                <circle cx={n.x + b.w} cy={y} r="3.5" class="pin" />
                {#if o}<text x={n.x + b.w - 9} y={y + 4} class="pin-label" text-anchor="end">{o}</text>{/if}
              {/each}
            {/if}
            {#if n.moved && !single}
              <text x={n.x + b.w - 6} y={n.y - 4} class="moved" text-anchor="end">moved</text>
            {/if}
          </g>
        {/each}
      </g>
    </svg>
    {#if !nodes.length}<div class="empty dim">No nodes in this version.</div>{/if}
  </div>

  {#if !single}
    <aside>
      <h4>Changes <span class="count">{changedNodes.length + linkChanges.length}</span></h4>
      <ul>
        {#each changedNodes as n (n.id)}
          <li>
            <button class="item {n.status ?? 'moved'}" class:selected={selected === n.id} onclick={() => focus(n.id)}>
              <span class="sign">{n.status ? SIGN[n.status] : "↔"}</span>
              <span class="label">{n.title}</span>
              <span class="what dim">{n.status ?? "moved"}</span>
            </button>
          </li>
        {/each}
        {#each linkChanges as l (l.from + l.fromOutput + l.to + l.toInput)}
          <li>
            <button class="item {l.status}" onclick={() => focus(l.to)}>
              <span class="sign">{SIGN[l.status!]}</span>
              <span class="label">{titleOf(l.from)} → {titleOf(l.to)}.{l.toInput}</span>
              <span class="what dim">link</span>
            </button>
          </li>
        {/each}
        {#if !changedNodes.length && !linkChanges.length}
          <li class="dim none">No changes in the graph.</li>
        {/if}
      </ul>
      {#if selectedNode?.changes.length}
        <h4>{selectedNode.title}</h4>
        <table class="mono">
          <tbody>
            {#each selectedNode.changes as c (c.name)}
              <tr>
                <td class="pname" colspan="2">{c.name}</td>
              </tr>
              <tr>
                <td class="before">{c.before ?? "—"}</td>
                <td class="after">{c.after ?? "—"}</td>
              </tr>
            {/each}
          </tbody>
        </table>
      {/if}
    </aside>
  {/if}
</div>

<style>
  .graph {
    display: flex;
    height: 100%;
    min-height: 0;
  }
  .canvas {
    flex: 1;
    min-width: 0;
    position: relative;
    display: flex;
    flex-direction: column;
  }
  .toolbar {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
  }
  .spacer {
    flex: 1;
  }
  .switch {
    display: flex;
    gap: 2px;
  }
  .active {
    color: var(--accent);
    background: var(--accent-soft);
  }
  svg {
    flex: 1;
    width: 100%;
    min-height: 0;
    cursor: grab;
    background: var(--bg);
    user-select: none;
    touch-action: none;
  }
  svg.dragging {
    cursor: grabbing;
  }
  .grid-line {
    stroke: var(--border);
    stroke-width: 0.5;
  }
  .empty {
    position: absolute;
    inset: 40px 0 auto;
    text-align: center;
  }

  .comment rect {
    fill: color-mix(in srgb, var(--c) 10%, transparent);
    stroke: color-mix(in srgb, var(--c) 45%, transparent);
  }
  .comment-title {
    fill: var(--text);
    font-size: 14px;
    font-weight: 600;
  }

  .wire {
    fill: none;
    stroke: var(--text-dim);
    stroke-width: 1.6;
    opacity: 0.8;
  }
  .wire.added {
    stroke: var(--added);
    stroke-width: 2.4;
    opacity: 1;
  }
  .wire.removed {
    stroke: var(--deleted);
    stroke-width: 2.4;
    stroke-dasharray: 6 4;
    opacity: 0.9;
  }

  .node {
    cursor: pointer;
  }
  .node .body {
    fill: var(--bg-2);
    stroke: var(--border);
    stroke-width: 1;
  }
  .node .head {
    fill: color-mix(in srgb, var(--text-dim) 22%, var(--bg-2));
  }
  .node.result .head {
    fill: color-mix(in srgb, var(--accent) 30%, var(--bg-2));
  }
  .node.added .body {
    stroke: var(--added);
    stroke-width: 2.5;
  }
  .node.added .head {
    fill: color-mix(in srgb, var(--added) 35%, var(--bg-2));
  }
  .node.removed {
    opacity: 0.55;
  }
  .node.removed .body {
    stroke: var(--deleted);
    stroke-width: 2.5;
    stroke-dasharray: 6 4;
  }
  .node.removed .head {
    fill: color-mix(in srgb, var(--deleted) 30%, var(--bg-2));
  }
  .node.changed .body {
    stroke: var(--modified);
    stroke-width: 2.5;
  }
  .node.changed .head {
    fill: color-mix(in srgb, var(--modified) 30%, var(--bg-2));
  }
  .node.selected .body {
    stroke-width: 3.5;
  }
  .title {
    fill: var(--text);
    font-size: 12px;
    font-weight: 600;
  }
  .sub {
    fill: var(--text-dim);
    font-size: 11px;
  }
  .sw {
    stroke: var(--border);
  }
  .pin {
    fill: var(--bg);
    stroke: var(--text-dim);
    stroke-width: 1.4;
  }
  .pin-label {
    fill: var(--text);
    font-size: 11px;
  }
  .pin-value {
    fill: var(--text-dim);
  }
  .moved {
    fill: var(--text-dim);
    font-size: 10px;
    font-style: italic;
  }

  aside {
    width: 250px;
    flex: none;
    border-left: 1px solid var(--border);
    overflow: auto;
    background: var(--bg-2);
  }
  h4 {
    margin: 0;
    padding: 8px 12px 4px;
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
    padding: 0 0 8px;
  }
  .none {
    padding: 4px 12px;
    font-size: 12px;
  }
  .item {
    display: flex;
    gap: 6px;
    width: 100%;
    padding: 3px 12px;
    border: none;
    background: none;
    color: var(--text);
    text-align: left;
    font-size: 12px;
    align-items: baseline;
    cursor: pointer;
  }
  .item:hover,
  .item.selected {
    background: var(--accent-soft);
  }
  .item .sign {
    width: 10px;
    flex: none;
  }
  .item.added .sign {
    color: var(--added);
  }
  .item.removed .sign {
    color: var(--deleted);
  }
  .item.changed .sign {
    color: var(--modified);
  }
  .item .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .item .what {
    font-size: 11px;
  }
  table {
    width: calc(100% - 24px);
    margin: 0 12px 12px;
    border-collapse: collapse;
    font-size: 11px;
    table-layout: fixed;
  }
  td {
    padding: 2px 4px;
    overflow-wrap: anywhere;
    vertical-align: top;
  }
  .pname {
    color: var(--text-dim);
    padding-top: 6px;
  }
  td.before {
    background: var(--deleted-bg);
  }
  td.after {
    background: var(--added-bg);
  }
</style>
