<script lang="ts">
  import type { GraphDiff, GraphLink, GraphNode, GraphPin } from "../api";
  import { swatch, assetName } from "./values";

  // Read-only node graph (materials and Blueprints), drawn after the Unreal
  // editor: nodes sit at their saved editor positions, sized in the editor's
  // units so they land where they were laid out; overlaps left over from
  // our text metrics are pushed apart. Changes are outlined: added green,
  // removed red (faded), changed yellow. Drag to pan, wheel to zoom.
  let { graph, single = false }: { graph: GraphDiff; single?: boolean } = $props();

  type Mode = "overlay" | "before" | "after";
  let mode = $state<Mode>("overlay");

  // Editor metrics (graph units at 1:1 zoom).
  const HEADER = 30;
  const HEADER_SUB = 44;
  const ROW = 24;
  const PAD = 6;
  const PIN = 13; // pin center, inset from the node edge
  const GAP = 10; // minimum space between nodes after untangling

  const FONT = 'Inter, "Segoe UI", system-ui, -apple-system, sans-serif';
  const F_TITLE = `600 13px ${FONT}`;
  const F_SUB = `11px ${FONT}`;
  const F_LABEL = `12px ${FONT}`;
  const F_VALUE = `500 11.5px ${FONT}`;
  const F_SYMBOL = `700 22px ${FONT}`;

  const ctx = typeof document !== "undefined" ? document.createElement("canvas").getContext("2d") : null;
  const widths = new Map<string, number>();
  function tw(text: string, font: string): number {
    const key = font + "|" + text;
    let w = widths.get(key);
    if (w === undefined) {
      if (ctx) {
        ctx.font = font;
        w = ctx.measureText(text).width;
      } else w = text.length * 7;
      widths.set(key, w);
    }
    return w;
  }
  function fitText(text: string, font: string, max: number): string {
    if (tw(text, font) <= max) return text;
    let lo = 0;
    let hi = text.length;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (tw(text.slice(0, mid) + "…", font) <= max) lo = mid;
      else hi = mid - 1;
    }
    return text.slice(0, Math.max(1, lo)) + "…";
  }

  // ---- Default values, drawn like the editor's inline widgets
  type Field = { label: string; text: string; w: number };
  type Widget =
    | { t: "bool"; on: boolean; w: number }
    | { t: "color"; color: string; w: number }
    | { t: "fields"; fields: Field[]; w: number; color?: string }
    | { t: "text"; text: string; drop: boolean; w: number };

  /** `1.500000` → `1.5`, `2.000000` → `2.0`; other text unchanged. */
  function num(v: string): string {
    if (!/^-?\d+\.\d+(e[-+]?\d+)?$/i.test(v.trim())) return v.trim();
    const n = Number(v);
    return Number.isInteger(n) ? n.toFixed(1) : String(Math.round(n * 1e4) / 1e4);
  }

  function field(label: string, text: string): Field {
    return { label, text, w: (label ? tw(label, F_LABEL) + 4 : 0) + Math.max(26, tw(text, F_VALUE) + 10) };
  }

  function widget(p: GraphPin): Widget | null {
    const v = p.value;
    if (v == null || v === "") return null;
    const [cat, sub] = (p.kind ?? "").split(":");
    // Material pins have no kind; their static bools come as `true` / `false`.
    if (cat === "bool" || (p.kind == null && /^(true|false)$/i.test(v)))
      return { t: "bool", on: v.toLowerCase() === "true", w: 16 };
    const color = swatch(v);
    // Vectors and rotators: `1,2,3` or `(X=1,Y=2,Z=3)`.
    const keyed = [...v.matchAll(/([A-Za-z]+)=(-?[\d.e+-]+)/g)];
    // Material constants (no pin kind) show their numbers next to the color.
    if (color && p.kind == null && keyed.length === v.split(",").length) {
      const fields = keyed.map(([, k, n]) => field(k, num(n)));
      return { t: "fields", fields, color, w: 20 + fields.reduce((s, f) => s + f.w, 0) + (fields.length - 1) * 4 };
    }
    if (color) return { t: "color", color, w: 34 };
    const plain = v.split(",").map((s) => s.trim());
    let fields: Field[] | null = null;
    if (keyed.length >= 2 && keyed.length <= 4 && keyed.length === v.split(",").length) {
      fields = keyed.map(([, k, n]) => field(k, num(n)));
    } else if (cat === "struct" && plain.length >= 2 && plain.length <= 4 && plain.every((s) => /^-?[\d.e+-]+$/.test(s))) {
      const labels = sub === "Rotator" ? ["Y", "Z", "X"] : ["X", "Y", "Z", "W"];
      fields = plain.map((n, i) => field(labels[i], num(n)));
      if (sub === "Rotator") fields = [fields[2], fields[0], fields[1]].filter(Boolean);
    }
    if (fields) return { t: "fields", fields, w: fields.reduce((s, f) => s + f.w, 0) + (fields.length - 1) * 4 };
    let text = num(assetName(v));
    if (text.length > 28) text = text.slice(0, 27) + "…";
    const drop = cat === "byte" || cat === "enum" || cat === "object" || cat === "class" || cat.startsWith("soft");
    return { t: "text", text, drop, w: Math.max(30, tw(text, F_VALUE) + 12 + (drop ? 12 : 0)) };
  }

  // ---- Measuring
  type Style = "node" | "pill" | "compact" | "knot" | "comment";
  type Row = { pin: GraphPin; label: string; v: Widget | null };
  type Box = {
    node: GraphNode;
    style: Style;
    x: number;
    y: number;
    w: number;
    h: number;
    /** Offset of the first pin row. */
    top: number;
    ins: Row[];
    outs: Row[];
    head: string;
    /** Subtitle in the header (Blueprints) rather than the body (materials). */
    subInHead: boolean;
    /** Compact nodes: center of the symbol, from the node's left edge. */
    sym: number;
  };

  const isK2 = (n: GraphNode) => n.class.startsWith("K2Node") || n.class.startsWith("AnimGraphNode");

  function styleOf(n: GraphNode): Style {
    if (n.kind === "comment") return "comment";
    if (n.title === "Reroute" || n.class === "K2Node_Knot" || n.class === "MaterialExpressionReroute") return "knot";
    if (n.compact != null) return "compact";
    if ((n.class === "K2Node_VariableGet" || n.class === "K2Node_Self") && n.inputs.length === 0 && n.outputs.length <= 1)
      return "pill";
    return "node";
  }

  function rowWidth(r: Row): number {
    const lw = r.label ? tw(r.label, F_LABEL) : 0;
    return lw + (r.label && r.v ? 6 : 0) + (r.v?.w ?? 0);
  }

  function measure(n: GraphNode): Box {
    const style = styleOf(n);
    const base = { node: n, style, x: n.x, y: n.y, ins: [] as Row[], outs: [] as Row[], head: headerKind(n), subInHead: false, sym: 0 };
    if (style === "comment") return { ...base, w: n.width ?? 400, h: n.height ?? 100, top: 0 };
    if (style === "knot") return { ...base, w: 26, h: 18, top: 0 };
    const rows = (ps: GraphPin[], input: boolean) =>
      ps.map((pin) => ({ pin, label: style === "node" ? pin.name : "", v: widget(pin) }));
    const ins = rows(n.inputs, true);
    const outs = rows(n.outputs, false);
    const inW = Math.max(0, ...ins.map(rowWidth));
    const outW = Math.max(0, ...outs.map(rowWidth));
    const nRows = Math.max(ins.length, outs.length, 1);
    if (style === "pill") {
      return { ...base, w: Math.max(60, tw(n.title, F_LABEL) + 42), h: 28, top: 2 };
    }
    if (style === "compact") {
      const sym = n.compact ? tw(n.compact, F_SYMBOL) + 16 : 6;
      const left = 2 * PIN + 2 + (inW ? inW + 4 : 0);
      const w = Math.max(n.compact ? 72 : 44, left + sym + 2 * PIN + (outW ? outW + 4 : 0));
      const mid = Math.max(left + sym / 2, w / 2);
      return { ...base, ins, outs, w, h: nRows * ROW + 2 * PAD, top: PAD, sym: inW ? left + sym / 2 : mid };
    }
    const subInHead = isK2(n) && !!n.subtitle;
    const top = (subInHead ? HEADER_SUB : HEADER) + (n.subtitle && !subInHead ? 18 : 0) + PAD;
    const icon = headIcon(base.head) ? 20 : 0;
    const w = Math.max(
      110,
      tw(n.title, F_TITLE) + icon + 28,
      n.subtitle ? tw(n.subtitle, F_SUB) + icon + 28 + (subInHead ? 0 : 14) : 0,
      (inW ? 2 * PIN + 6 + inW : 0) + (outW ? 2 * PIN + 6 + outW : 0) + 20,
    );
    return { ...base, ins, outs, subInHead, w: Math.ceil(w), h: top + nRows * ROW + PAD + 2, top };
  }

  const visible = (status: GraphNode["status"]) =>
    mode === "overlay" || (mode === "before" ? status !== "added" : status !== "removed");

  /**
   * Push overlapping nodes apart, each by the smaller of a move down or
   * right, so the saved layout stays recognizable. Current nodes are placed
   * first, so in the overlay a removed node gives way to its replacement.
   * Comment boxes grow to keep the nodes that were inside them.
   */
  function untangle(all: Box[]): Box[] {
    const solid = all.filter((b) => b.style !== "comment");
    const order = (b: Box) => (b.node.status === "removed" ? 1 : 0);
    solid.sort((a, b) => order(a) - order(b) || a.x - b.x || a.y - b.y);
    const placed: Box[] = [];
    for (const b of solid) {
      for (let guard = 0; guard < 200; guard++) {
        const hit = placed.find(
          (p) => b.x < p.x + p.w + GAP && p.x < b.x + b.w + GAP && b.y < p.y + p.h + GAP && p.y < b.y + b.h + GAP,
        );
        if (!hit) break;
        const down = hit.y + hit.h + GAP - b.y;
        const right = hit.x + hit.w + GAP - b.x;
        if (down <= right) b.y += down;
        else b.x += right;
      }
      placed.push(b);
    }
    for (const c of all) {
      if (c.style !== "comment") continue;
      const n = c.node;
      const [w0, h0] = [c.w, c.h];
      const inside = solid.filter(
        (b) => b.node.x >= n.x && b.node.y >= n.y && b.node.x < n.x + w0 && b.node.y < n.y + h0,
      );
      for (const b of inside) {
        c.w = Math.max(c.w, b.x + b.w + 16 - c.x);
        c.h = Math.max(c.h, b.y + b.h + 16 - c.y);
      }
    }
    return all;
  }

  const boxes = $derived(untangle(graph.nodes.filter((n) => visible(n.status)).map(measure)));
  const byId = $derived(new Map(boxes.map((b) => [b.node.id, b])));
  const comments = $derived(boxes.filter((b) => b.style === "comment"));
  const nodes = $derived(boxes.filter((b) => b.style !== "comment"));

  function pinY(b: Box, i: number): number {
    if (b.style === "knot" || b.style === "pill") return b.y + b.h / 2;
    return b.y + b.top + i * ROW + ROW / 2;
  }
  function inPin(b: Box, id: string): [number, number] | null {
    if (b.style === "knot") return [b.x + b.w / 2, b.y + b.h / 2];
    const i = b.node.inputs.findIndex((p) => p.id === id);
    return i < 0 ? null : [b.x + PIN, pinY(b, i)];
  }
  function outPin(b: Box, id: string): [number, number] | null {
    if (b.style === "knot") return [b.x + b.w / 2, b.y + b.h / 2];
    const i = b.node.outputs.findIndex((p) => p.id === id);
    return i < 0 ? null : [b.x + b.w - PIN, pinY(b, i)];
  }

  /** Pin/wire colors by type, after the editor's defaults. */
  function pinColor(kind: string | null | undefined): string {
    if (!kind) return "#a0a0a0";
    const [cat, sub] = kind.replace(/\[\]$/, "").split(":");
    switch (cat) {
      case "exec":
        return "#ffffff";
      case "bool":
        return "#940000";
      case "int":
        return "#1fe3af";
      case "int64":
        return "#acf8c8";
      case "real":
      case "float":
      case "double":
        return "#9ff44b";
      case "name":
        return "#cc99ff";
      case "string":
        return "#ff00d4";
      case "text":
        return "#e67f96";
      case "byte":
      case "enum":
        return "#006f65";
      case "object":
        return "#00a8f4";
      case "class":
        return "#5800c0";
      case "softobject":
        return "#97ebff";
      case "softclass":
        return "#ff97ff";
      case "interface":
        return "#f2fcac";
      case "delegate":
      case "mcdelegate":
        return "#ff3838";
      case "struct":
        if (sub === "Vector" || sub === "Vector3f") return "#fcc723";
        if (sub === "Rotator") return "#a0b4ff";
        if (sub === "Transform") return "#ff7300";
        return "#0059cb";
      default:
        return "#a0a0a0";
    }
  }

  /** Header color family, after the editor's node title colors. */
  function headerKind(n: GraphNode): string {
    if (n.kind === "result") return "result";
    if (n.kind !== "expression") return n.kind;
    const c = n.class;
    if (!isK2(n)) return c.includes("Parameter") ? "param" : "material";
    if (c.includes("Event") || c.includes("InputAction") || c.endsWith("InputKey")) return "event";
    if (c === "K2Node_FunctionEntry" || c === "K2Node_FunctionResult") return "entry";
    if (c.includes("DynamicCast")) return "cast";
    if (c.startsWith("K2Node_Variable") || c === "K2Node_Self") return "variable";
    if (c.startsWith("K2Node_MacroInstance") || c === "K2Node_IfThenElse" || c === "K2Node_ExecutionSequence") return "flow";
    if (c === "K2Node_Timeline") return "timeline";
    const exec = [...n.inputs, ...n.outputs].some((p) => p.kind === "exec");
    return exec ? "call" : "pure";
  }
  const headIcon = (h: string) => (h === "call" || h === "pure" ? "ƒ" : h === "event" ? "◆" : h === "flow" ? "⇉" : "");

  type Wire = { link: GraphLink; d: string; color: string; exec: boolean };
  const wires = $derived.by(() => {
    const out: Wire[] = [];
    for (const l of graph.links) {
      if (!visible(l.status)) continue;
      const a = byId.get(l.from);
      const b = byId.get(l.to);
      if (!a || !b) continue;
      const p1 = outPin(a, l.fromPin);
      const p2 = inPin(b, l.toPin);
      if (!p1 || !p2) continue;
      const [x1, y1] = p1;
      const [x2, y2] = p2;
      const dx = Math.min(240, Math.max(50, Math.abs(x2 - x1) * 0.5 + (x2 < x1 ? 80 : 0)));
      const kind = a.node.outputs.find((p) => p.id === l.fromPin)?.kind;
      out.push({
        link: l,
        d: `M${x1},${y1} C${x1 + dx},${y1} ${x2 - dx},${y2} ${x2},${y2}`,
        color: pinColor(kind),
        exec: kind === "exec",
      });
    }
    // Changed wires on top.
    return out.sort((a, b) => Number(!!a.link.status) - Number(!!b.link.status));
  });

  /** Connected pins (`node|in|pin`, `node|out|pin`), drawn filled like the editor. */
  const linked = $derived.by(() => {
    const s = new Set<string>();
    for (const w of wires) {
      s.add(`${w.link.from}|out|${w.link.fromPin}`);
      s.add(`${w.link.to}|in|${w.link.toPin}`);
    }
    return s;
  });

  // ---- Changes list
  const changedNodes = $derived(graph.nodes.filter((n) => n.status || n.moved).filter((n) => n.kind !== "comment" || n.status));
  const linkChanges = $derived(graph.links.filter((l) => l.status));
  const titleOf = (id: string) => graph.nodes.find((n) => n.id === id)?.title ?? id;
  const pinLabel = (id: string, pin: string) => {
    const name = graph.nodes.find((n) => n.id === id)?.inputs.find((p) => p.id === pin)?.name;
    return name ? `.${name}` : "";
  };
  let selected = $state<string | null>(null);
  const selectedNode = $derived(graph.nodes.find((n) => n.id === selected) ?? null);

  // ---- Pan & zoom
  let svg = $state<SVGSVGElement | null>(null);
  let view = $state({ x: 0, y: 0, k: 1 });
  let size = $state({ w: 800, h: 500 });

  function fit() {
    const bs = boxes;
    if (!bs.length) return;
    const minX = Math.min(...bs.map((b) => b.x));
    const minY = Math.min(...bs.map((b) => b.y - (b.node.comment ? 30 : 0)));
    const maxX = Math.max(...bs.map((b) => b.x + b.w));
    const maxY = Math.max(...bs.map((b) => b.y + b.h));
    const k = Math.min(1.25, (size.w - 40) / Math.max(1, maxX - minX), (size.h - 40) / Math.max(1, maxY - minY));
    view = { k, x: (size.w - (maxX - minX) * k) / 2 - minX * k, y: (size.h - (maxY - minY) * k) / 2 - minY * k };
  }

  function focus(id: string) {
    selected = id;
    const b = byId.get(id);
    if (!b) return;
    const k = Math.max(view.k, 1);
    view = { k, x: size.w / 2 - (b.x + b.w / 2) * k, y: size.h / 2 - (b.y + b.h / 2) * k };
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

  const SIGN = { added: "+", removed: "−", changed: "~" } as const;
</script>

{#snippet pin(x: number, y: number, kind: string | null, on: boolean)}
  {#if kind === "exec"}
    <path d="M{x - 5},{y - 6} L{x + 1},{y - 6} L{x + 6},{y} L{x + 1},{y + 6} L{x - 5},{y + 6} Z" class="pin exec" class:on />
  {:else if kind?.endsWith("[]")}
    <g class="pin-grid" style="--pin: {pinColor(kind)}">
      {#each [-4, 0, 4] as gx (gx)}{#each [-4, 0, 4] as gy (gy)}<rect x={x + gx - 1.5} y={y + gy - 1.5} width="3" height="3" />{/each}{/each}
    </g>
  {:else}
    <circle cx={x} cy={y} r="5" class="pin" class:on style="--pin: {pinColor(kind)}" />
  {/if}
{/snippet}

{#snippet value(x: number, y: number, v: Widget)}
  {#if v.t === "bool"}
    <rect x={x} y={y - 8} width="16" height="16" rx="2" class="check" />
    {#if v.on}<path d="M{x + 3.5},{y} l3.5,3.5 l5.5,-7" class="tick" />{/if}
  {:else if v.t === "color"}
    <rect x={x} y={y - 8} width={v.w} height="16" rx="2" class="field" />
    <rect x={x + 2} y={y - 6} width={v.w - 4} height="12" rx="1" fill={v.color} />
  {:else if v.t === "fields"}
    {@const x0 = v.color ? x + 20 : x}
    {#if v.color}<rect x={x} y={y - 8} width="16" height="16" rx="2" fill={v.color} class="sw" />{/if}
    {#each v.fields as f, i (i)}
      {@const fx = x0 + v.fields.slice(0, i).reduce((s, g) => s + g.w + 4, 0)}
      {@const lw = f.label ? tw(f.label, F_LABEL) + 4 : 0}
      {#if f.label}<text x={fx} y={y + 4} class="axis axis-{f.label}">{f.label}</text>{/if}
      <rect x={fx + lw} y={y - 9} width={f.w - lw} height="18" rx="3" class="field" />
      <text x={fx + lw + 5} y={y + 4} class="value">{f.text}</text>
    {/each}
  {:else}
    <rect x={x} y={y - 9} width={v.w} height="18" rx="3" class="field" />
    <text x={x + 6} y={y + 4} class="value">{v.text}</text>
    {#if v.drop}<path d="M{x + v.w - 12},{y - 2} l3.5,4 l3.5,-4" class="drop" />{/if}
  {/if}
{/snippet}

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
        <pattern id="grid-minor" width="16" height="16" patternUnits="userSpaceOnUse" patternTransform="translate({view.x},{view.y}) scale({view.k})">
          <path d="M16 0H0V16" fill="none" class="grid-line" />
        </pattern>
        <pattern id="grid-major" width="128" height="128" patternUnits="userSpaceOnUse" patternTransform="translate({view.x},{view.y}) scale({view.k})">
          <rect width="128" height="128" fill="url(#grid-minor)" />
          <path d="M128 0H0V128" fill="none" class="grid-major" />
        </pattern>
        <linearGradient id="head-shine" x1="0" x2="0" y1="0" y2="1">
          <stop offset="0" stop-color="#fff" stop-opacity="0.16" />
          <stop offset="1" stop-color="#fff" stop-opacity="0" />
        </linearGradient>
        {#each ["event", "call", "pure", "entry", "cast", "flow", "variable", "timeline", "param", "material", "result"] as h (h)}
          <linearGradient id="head-{h}" x1="0" x2="1" y1="0" y2="0">
            <stop offset="0" class="hs hs-{h}" />
            <stop offset="0.75" class="hs hs-{h}" stop-opacity="0.25" />
            <stop offset="1" class="hs hs-{h}" stop-opacity="0" />
          </linearGradient>
        {/each}
      </defs>
      <rect width="100%" height="100%" class="backdrop" />
      <rect width="100%" height="100%" fill="url(#grid-major)" />
      <g transform="translate({view.x},{view.y}) scale({view.k})">
        {#each comments as b (b.node.id)}
          {@const n = b.node}
          <g class="comment {single ? '' : (n.status ?? '')}" style="--c: {n.color ?? 'rgb(255,255,255)'}">
            <rect x={b.x} y={b.y} width={b.w} height={b.h} rx="3" class="c-body" />
            <rect x={b.x} y={b.y} width={b.w} height="32" rx="3" class="c-head" />
            <text x={b.x + 10} y={b.y + 21} class="comment-title">{fitText(n.title.split("\n")[0], "600 16px " + FONT, b.w - 20)}</text>
          </g>
        {/each}

        {#each wires as w (w.link.from + w.link.fromPin + w.link.to + w.link.toPin + w.link.status)}
          <path d={w.d} class="wire {w.link.status ?? ''}" class:exec={w.exec} style="--wire: {w.color}" />
        {/each}

        {#each nodes as b (b.node.id)}
          {@const n = b.node}
          {@const status = single ? "" : (n.status ?? "")}
          <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
          <g
            class="node s-{b.style} h-{b.head} {status}"
            class:selected={selected === n.id}
            onclick={() => (selected = n.id)}
            onpointerdown={(e) => e.stopPropagation()}
          >
            {#if status || selected === n.id}
              <rect x={b.x - 4} y={b.y - 4} width={b.w + 8} height={b.h + 8} rx={b.style === "pill" ? 16 : 9} class="outline" />
            {/if}
            {#if b.style === "knot"}
              <rect x={b.x} y={b.y} width={b.w} height={b.h} rx="9" class="knot-hit" />
              <circle cx={b.x + b.w / 2} cy={b.y + b.h / 2} r="5" class="pin on" style="--pin: {pinColor(n.inputs[0]?.kind ?? n.outputs[0]?.kind)}" />
            {:else if b.style === "pill"}
              {@const o = n.outputs[0]}
              <rect x={b.x} y={b.y} width={b.w} height={b.h} rx="14" class="body" />
              <rect x={b.x} y={b.y} width={b.w} height={b.h} rx="14" class="pill-tint" style="--pin: {pinColor(o?.kind)}" />
              <text x={b.x + 14} y={b.y + b.h / 2 + 4.5} class="pill-label">{n.title}</text>
              {#if o}{@render pin(b.x + b.w - PIN, b.y + b.h / 2, o.kind, linked.has(`${n.id}|out|${o.id}`))}{/if}
            {:else}
              <rect x={b.x} y={b.y} width={b.w} height={b.h} rx="7" class="body" />
              {#if b.style === "compact"}
                {#if n.compact}
                  <text x={b.x + b.sym} y={b.y + b.h / 2 + 8} class="symbol" text-anchor="middle">{n.compact}</text>
                {/if}
              {:else}
                {@const icon = headIcon(b.head)}
                {@const hh = b.subInHead ? HEADER_SUB : HEADER}
                <path d="M{b.x + 1},{b.y + hh} V{b.y + 7} Q{b.x + 1},{b.y + 1} {b.x + 7},{b.y + 1} H{b.x + b.w - 7} Q{b.x + b.w - 1},{b.y + 1} {b.x + b.w - 1},{b.y + 7} V{b.y + hh} Z" fill="url(#head-{b.head})" class="head" />
                <path d="M{b.x + 1},{b.y + hh / 2} V{b.y + 7} Q{b.x + 1},{b.y + 1} {b.x + 7},{b.y + 1} H{b.x + b.w - 7} Q{b.x + b.w - 1},{b.y + 1} {b.x + b.w - 1},{b.y + 7} V{b.y + hh / 2} Z" fill="url(#head-shine)" />
                <line x1={b.x + 1} x2={b.x + b.w - 1} y1={b.y + hh} y2={b.y + hh} class="head-rule" />
                {#if icon}<text x={b.x + 10} y={b.y + 20} class="icon">{icon}</text>{/if}
                <text x={b.x + (icon ? 28 : 10)} y={b.y + 20} class="title">{fitText(n.title, F_TITLE, b.w - (icon ? 36 : 18))}</text>
                {#if n.subtitle}
                  {#if b.subInHead}
                    <text x={b.x + (icon ? 28 : 10)} y={b.y + 36} class="sub">{fitText(n.subtitle, F_SUB, b.w - (icon ? 36 : 18))}</text>
                  {:else}
                    {@const color = swatch(n.subtitle)}
                    {#if color}<rect x={b.x + 10} y={b.y + HEADER + 5} width="11" height="11" rx="2" fill={color} class="sw" />{/if}
                    <text x={b.x + (color ? 26 : 10)} y={b.y + HEADER + 15} class="sub">{fitText(n.subtitle, F_SUB, b.w - (color ? 34 : 18))}</text>
                  {/if}
                {/if}
              {/if}
              {#each b.ins as r, i (r.pin.id)}
                {@const y = pinY(b, i)}
                {@const on = linked.has(`${n.id}|in|${r.pin.id}`)}
                {#if on}<line x1={b.x} x2={b.x + PIN} y1={y} y2={y} class="stub" style="--wire: {pinColor(r.pin.kind)}" />{/if}
                {@render pin(b.x + PIN, y, r.pin.kind, on)}
                {#if r.label}<text x={b.x + 2 * PIN + 2} y={y + 4} class="pin-label">{r.label}</text>{/if}
                {#if r.v}
                  {@render value(b.x + 2 * PIN + 2 + (r.label ? tw(r.label, F_LABEL) + 6 : 0), y, r.v)}
                {/if}
              {/each}
              {#each b.outs as r, i (r.pin.id)}
                {@const y = pinY(b, i)}
                {@const on = linked.has(`${n.id}|out|${r.pin.id}`)}
                {#if on}<line x1={b.x + b.w - PIN} x2={b.x + b.w} y1={y} y2={y} class="stub" style="--wire: {pinColor(r.pin.kind)}" />{/if}
                {@render pin(b.x + b.w - PIN, y, r.pin.kind, on)}
                {#if r.label}<text x={b.x + b.w - 2 * PIN - 2} y={y + 4} class="pin-label" text-anchor="end">{r.label}</text>{/if}
                {#if r.v}
                  {@render value(b.x + b.w - 2 * PIN - 2 - (r.label ? tw(r.label, F_LABEL) + 6 : 0) - r.v.w, y, r.v)}
                {/if}
              {/each}
            {/if}
            {#if n.comment}
              {@const t = fitText(n.comment.split("\n")[0], F_LABEL, 320)}
              {@const cw = tw(t, F_LABEL) + 16}
              <g class="bubble">
                <rect x={b.x} y={b.y - 30} width={cw} height="22" rx="4" />
                <path d="M{b.x + 10},{b.y - 8.5} l5,6 l5,-6 Z" />
                <text x={b.x + 8} y={b.y - 15}>{t}</text>
              </g>
            {/if}
            {#if n.moved && !single}
              <text x={b.x + b.w} y={b.y - 8} class="moved" text-anchor="end">moved</text>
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
        {#each linkChanges as l (l.from + l.fromPin + l.to + l.toPin)}
          <li>
            <button class="item {l.status}" onclick={() => focus(l.to)}>
              <span class="sign">{SIGN[l.status!]}</span>
              <span class="label">{titleOf(l.from)} → {titleOf(l.to)}{pinLabel(l.to, l.toPin)}</span>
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
    user-select: none;
    touch-action: none;
    font-family: Inter, "Segoe UI", system-ui, -apple-system, sans-serif;
  }
  svg.dragging {
    cursor: grabbing;
  }
  .backdrop {
    fill: #1e1e1e;
  }
  .grid-line {
    stroke: #2a2a2a;
    stroke-width: 1;
    vector-effect: non-scaling-stroke;
  }
  .grid-major {
    stroke: #121212;
    stroke-width: 1.5;
    vector-effect: non-scaling-stroke;
  }
  .empty {
    position: absolute;
    inset: 40px 0 auto;
    text-align: center;
  }

  /* Comment boxes */
  .c-body {
    fill: color-mix(in srgb, var(--c) 9%, transparent);
    stroke: color-mix(in srgb, var(--c) 30%, transparent);
  }
  .c-head {
    fill: color-mix(in srgb, var(--c) 38%, rgba(20, 20, 20, 0.7));
  }
  .comment-title {
    fill: #fff;
    font-size: 16px;
    font-weight: 600;
    paint-order: stroke;
    stroke: rgba(0, 0, 0, 0.45);
    stroke-width: 2px;
  }
  .comment.added .c-body {
    stroke: var(--added);
    stroke-width: 2;
  }
  .comment.removed {
    opacity: 0.5;
  }
  .comment.removed .c-body {
    stroke: var(--deleted);
    stroke-width: 2;
    stroke-dasharray: 8 5;
  }
  .comment.changed .c-body {
    stroke: var(--modified);
    stroke-width: 2;
  }

  /* Wires */
  .wire {
    fill: none;
    stroke: var(--wire, #a0a0a0);
    stroke-width: 2;
    stroke-linecap: round;
  }
  .wire.exec {
    stroke-width: 3;
  }
  .wire.added {
    stroke: var(--added);
    stroke-width: 3.5;
    filter: drop-shadow(0 0 3px var(--added));
  }
  .wire.removed {
    stroke: var(--deleted);
    stroke-width: 3;
    stroke-dasharray: 8 5;
  }
  .stub {
    stroke: var(--wire);
    stroke-width: 2;
  }

  /* Nodes */
  .node {
    cursor: pointer;
  }
  .node .body {
    fill: rgba(14, 14, 14, 0.92);
    stroke: rgba(0, 0, 0, 0.9);
    stroke-width: 1;
    filter: drop-shadow(0 3px 5px rgba(0, 0, 0, 0.55));
  }
  .node:hover .body {
    stroke: rgba(255, 255, 255, 0.35);
  }
  .knot-hit {
    fill: transparent;
  }
  .head-rule {
    stroke: rgba(0, 0, 0, 0.55);
    stroke-width: 1;
  }
  .hs {
    stop-color: #5a5a5a;
  }
  .hs-event {
    stop-color: #a01919;
  }
  .hs-call {
    stop-color: #1e5aa8;
  }
  .hs-pure {
    stop-color: #4b8a3a;
  }
  .hs-entry {
    stop-color: #7a3c9c;
  }
  .hs-cast {
    stop-color: #1b7c86;
  }
  .hs-flow,
  .hs-variable {
    stop-color: #6a6a6a;
  }
  .hs-timeline {
    stop-color: #b5761c;
  }
  .hs-param {
    stop-color: #4c7a3c;
  }
  .hs-material {
    stop-color: #4a4a4a;
  }
  .hs-result {
    stop-color: #8a5a28;
  }
  .icon {
    fill: #fff;
    font-size: 14px;
    font-weight: 700;
    font-style: italic;
  }
  .h-event .icon {
    font-size: 11px;
    font-style: normal;
  }
  .title {
    fill: #fff;
    font-size: 13px;
    font-weight: 600;
    paint-order: stroke;
    stroke: rgba(0, 0, 0, 0.5);
    stroke-width: 2px;
  }
  .sub {
    fill: rgba(255, 255, 255, 0.6);
    font-size: 11px;
  }
  .sw {
    stroke: rgba(255, 255, 255, 0.25);
  }
  .symbol {
    fill: rgba(255, 255, 255, 0.4);
    font-size: 22px;
    font-weight: 700;
  }
  .pill-tint {
    fill: color-mix(in srgb, var(--pin) 14%, transparent);
    stroke: color-mix(in srgb, var(--pin) 45%, transparent);
    stroke-width: 1;
  }
  .pill-label {
    fill: #fff;
    font-size: 12px;
    font-weight: 500;
  }

  /* Pins */
  .pin {
    fill: #0e0e0e;
    stroke: var(--pin, #a0a0a0);
    stroke-width: 1.8;
  }
  .pin.on {
    fill: var(--pin, #a0a0a0);
  }
  .pin.exec {
    fill: transparent;
    stroke: #fff;
    stroke-width: 1.6;
    stroke-linejoin: round;
  }
  .pin.exec.on {
    fill: #fff;
  }
  .pin-grid rect {
    fill: var(--pin);
  }
  .pin-label {
    fill: #e8e8e8;
    font-size: 12px;
  }

  /* Default values: the editor's inline widgets */
  .field {
    fill: #070707;
    stroke: #4a4a4a;
    stroke-width: 1;
  }
  .value {
    fill: #fff;
    font-size: 11.5px;
    font-weight: 500;
  }
  .axis {
    font-size: 12px;
    font-weight: 600;
  }
  .axis-X {
    fill: #e5605a;
  }
  .axis-Y {
    fill: #6fd36f;
  }
  .axis-Z {
    fill: #5a9cf5;
  }
  .axis-W,
  .axis-R,
  .axis-G,
  .axis-B,
  .axis-A {
    fill: #c8c8c8;
  }
  .check {
    fill: #070707;
    stroke: #6a6a6a;
    stroke-width: 1;
  }
  .tick {
    fill: none;
    stroke: #fff;
    stroke-width: 2;
    stroke-linecap: round;
    stroke-linejoin: round;
  }
  .drop {
    fill: none;
    stroke: #bbb;
    stroke-width: 1.4;
  }

  /* Changes */
  .outline {
    fill: none;
    stroke-width: 2.5;
  }
  .node.added .outline {
    stroke: var(--added);
    filter: drop-shadow(0 0 4px var(--added));
  }
  .node.removed {
    opacity: 0.45;
  }
  .node.removed .outline {
    stroke: var(--deleted);
    stroke-dasharray: 8 5;
  }
  .node.changed .outline {
    stroke: var(--modified);
    filter: drop-shadow(0 0 4px var(--modified));
  }
  .node.selected .outline {
    stroke: #f2a33a;
    stroke-width: 3;
  }
  .node.selected.added .outline,
  .node.selected.changed .outline,
  .node.selected.removed .outline {
    stroke-width: 4;
  }
  .bubble rect,
  .bubble path {
    fill: #d8d8d8;
  }
  .bubble text {
    fill: #111;
    font-size: 12px;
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
