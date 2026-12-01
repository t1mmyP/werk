<script lang="ts">
  import type { ToeLink, ToeNetwork, ToeNode, ToeStatus } from "../api";
  import { familyColor, isAnnotation, opPath, outIndex, param, parentOf, rgb, shown } from "./td";

  // One TouchDesigner network (the inside of a COMP), drawn after TD's
  // network editor: operator tiles at their saved positions with the family
  // colored name strip, input connectors on the left, outputs on the right,
  // flags in the strip and annotate boxes behind. Changes are outlined:
  // added green, removed red (faded), changed yellow, moved tiles leave a
  // ghost where they were. Drag to pan, wheel to zoom, double-click a COMP
  // to go inside, U to go up, H to fit — like in TouchDesigner. Esc and the
  // mouse back / forward buttons step through the networks visited (onBack).
  let {
    network,
    networks,
    single = false,
    selected = $bindable(null),
    focusTick = 0,
    onNavigate,
    onBack,
    canBack = false,
  }: {
    network: ToeNetwork;
    /** Every network by path, for the miniature inside COMP tiles. */
    networks: Map<string, ToeNetwork>;
    single?: boolean;
    /** Name of the selected operator in this network. */
    selected?: string | null;
    /** Bumped by the parent to center the view on `selected`. */
    focusTick?: number;
    /** Opens a network; `select` picks an operator in it (the COMP when going up). */
    onNavigate: (path: string, select?: string | null) => void;
    /** Back to the previously visited network (Esc, mouse back button). */
    onBack: () => void;
    canBack?: boolean;
  } = $props();

  type Mode = "overlay" | "before" | "after";
  let mode = $state<Mode>("overlay");
  const visible = (s: ToeStatus | null) =>
    single || mode === "overlay" || (mode === "before" ? s !== "added" : s !== "removed");
  const statusOf = (s: ToeStatus | null) => (single ? "" : (s ?? ""));

  const NAME_H = 20;
  const FONT = 'Inter, "Segoe UI", system-ui, -apple-system, sans-serif';
  const F_NAME = `500 12px ${FONT}`;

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
  function fit(text: string, font: string, max: number): string {
    if (max <= 0) return "";
    if (tw(text, font) <= max) return text;
    let lo = 0;
    let hi = text.length;
    while (lo < hi) {
      const mid = (lo + hi + 1) >> 1;
      if (tw(text.slice(0, mid) + "…", font) <= max) lo = mid;
      else hi = mid - 1;
    }
    return lo ? text.slice(0, lo) + "…" : "";
  }
  /** Monospace text cut to `chars` characters. */
  const clip = (text: string, chars: number) => (text.length > chars ? text.slice(0, Math.max(0, chars - 1)) + "…" : text);

  // ---- Layout. TouchDesigner's y axis points up; screen y = -(y + h).
  type Box = {
    node: ToeNode;
    x: number;
    y: number;
    w: number;
    h: number;
    ins: number;
    compIns: number;
    outs: number;
  };

  function rectOf(n: ToeNode) {
    const t = mode === "before" && n.oldTile ? n.oldTile : n.tile;
    return { x: t.x, y: -(t.y + t.h), w: Math.max(t.w, 40), h: Math.max(t.h, NAME_H + 10) };
  }

  const shownNodes = $derived(network.nodes.filter((n) => visible(n.status)));
  const notes = $derived(shownNodes.filter(isAnnotation));
  const boxes = $derived.by(() => {
    const m = new Map<string, Box>();
    for (const n of shownNodes) if (!isAnnotation(n)) m.set(n.name, { node: n, ...rectOf(n), ins: 0, compIns: 0, outs: 1 });
    // Connector counts from both versions, so tiles keep their connectors between modes.
    for (const l of network.links) {
      const t = m.get(l.to);
      if (t) {
        if (l.comp) t.compIns = Math.max(t.compIns, l.index + 1);
        else t.ins = Math.max(t.ins, l.index + 1);
      }
      const f = l.external ? null : m.get(l.from);
      if (f) f.outs = Math.max(f.outs, outIndex(l.fromOutput) + 1);
    }
    return m;
  });
  const tiles = $derived([...boxes.values()]);

  /** Viewer area: the tile above the name strip. */
  const viewH = (b: { h: number }) => b.h - NAME_H;
  function inY(b: Box, slot: number): number {
    const n = Math.max(1, b.ins + b.compIns);
    return b.y + (viewH(b) * (slot + 1)) / (n + 1);
  }
  function outY(b: Box, i: number): number {
    return b.y + (viewH(b) * (i + 1)) / (b.outs + 1);
  }

  type Wire = { link: ToeLink; d: string; color: string; x: number; y: number };
  const wires = $derived.by(() => {
    const out: Wire[] = [];
    for (const l of network.links) {
      if (!visible(l.status)) continue;
      const t = boxes.get(l.to);
      if (!t) continue;
      const ty = inY(t, l.comp ? t.ins + l.index : l.index);
      const tx = t.x;
      const f = l.external ? null : boxes.get(l.from);
      if (!f) {
        out.push({ link: l, d: `M${tx - 28},${ty} H${tx}`, color: "#8a8a8a", x: tx - 32, y: ty });
        continue;
      }
      const fx = f.x + f.w;
      const fy = outY(f, outIndex(l.fromOutput));
      const dx = Math.max(30, Math.abs(tx - fx) * 0.45);
      out.push({
        link: l,
        d: `M${fx},${fy} C${fx + dx},${fy} ${tx - dx},${ty} ${tx},${ty}`,
        color: familyColor(f.node.family),
        x: 0,
        y: 0,
      });
    }
    return out;
  });

  /** Dashed lines from docked operators to the one they are docked to. */
  const docks = $derived.by(() => {
    const out: { from: Box; to: Box }[] = [];
    for (const b of tiles) {
      const host = b.node.dock ? boxes.get(b.node.dock.split("/").pop()!) : null;
      if (host) out.push({ from: b, to: host });
    }
    return out;
  });

  // ---- Viewer contents
  function datLines(n: ToeNode): string[] | null {
    const d = n.data.find((d) => d.kind === "text");
    return d?.text != null ? d.text.split("\n") : null;
  }
  function datTable(n: ToeNode): string[][] | null {
    const d = n.data.find((d) => d.kind === "table");
    return d?.text != null ? d.text.split("\n").map((r) => r.split("\t")) : null;
  }

  /** Children of a COMP, scaled into its viewer area. */
  function miniature(b: Box) {
    const inner = networks.get(b.node.path);
    if (!inner) return null;
    const kids = inner.nodes.filter((n) => !isAnnotation(n)).slice(0, 300);
    if (!kids.length) return null;
    const minX = Math.min(...kids.map((n) => n.tile.x));
    const maxX = Math.max(...kids.map((n) => n.tile.x + n.tile.w));
    const minY = Math.min(...kids.map((n) => -(n.tile.y + n.tile.h)));
    const maxY = Math.max(...kids.map((n) => -n.tile.y));
    const pad = 8;
    const aw = b.w - 2 * pad;
    const ah = viewH(b) - 2 * pad;
    // Capped, so a COMP with one or two operators inside doesn't show them as big blocks.
    const k = Math.min(0.18, aw / Math.max(1, maxX - minX), ah / Math.max(1, maxY - minY));
    const ox = b.x + pad + (aw - (maxX - minX) * k) / 2;
    const oy = b.y + pad + (ah - (maxY - minY) * k) / 2;
    return kids.map((n) => ({
      key: n.name,
      x: ox + (n.tile.x - minX) * k,
      y: oy + (-(n.tile.y + n.tile.h) - minY) * k,
      w: Math.max(1.5, n.tile.w * k),
      h: Math.max(1.5, n.tile.h * k),
      color: familyColor(n.family),
      status: n.status,
    }));
  }

  function noteBox(n: ToeNode) {
    const r = rectOf(n);
    const num = (name: string) => {
      const v = Number(param(n, name)?.value);
      return Number.isFinite(v) ? v : null;
    };
    const [cr, cg, cb] = [num("Backcolorr"), num("Backcolorg"), num("Backcolorb")];
    const color = cr != null && cg != null && cb != null ? rgb([cr, cg, cb]) : rgb(n.color);
    const kind = param(n, "Mode")?.value ?? "annotate";
    const title = kind === "comment" ? "" : shown(param(n, "Titletext"));
    const body = kind === "networkbox" ? "" : shown(param(n, "Bodytext"));
    const titleH = title ? Math.min(r.h, num("Titleheight") ?? 40) : 0;
    return { ...r, color: color ?? "rgb(115,115,115)", title, body: body.replace(/\\n/g, "\n").split("\n"), titleH };
  }

  // ---- Pan & zoom
  let svg = $state<SVGSVGElement | null>(null);
  let view = $state({ x: 0, y: 0, k: 1 });
  let size = $state({ w: 0, h: 0 });

  function fitView() {
    const all = network.nodes.map((n) => {
      const t = n.tile;
      return { x: t.x, y: -(t.y + t.h), w: t.w, h: t.h };
    });
    if (!all.length || !size.w) return;
    const minX = Math.min(...all.map((b) => b.x));
    const minY = Math.min(...all.map((b) => b.y));
    const maxX = Math.max(...all.map((b) => b.x + b.w));
    const maxY = Math.max(...all.map((b) => b.y + b.h));
    const k = Math.min(1.6, (size.w - 60) / Math.max(1, maxX - minX), (size.h - 60) / Math.max(1, maxY - minY));
    view = { k, x: (size.w - (maxX - minX) * k) / 2 - minX * k, y: (size.h - (maxY - minY) * k) / 2 - minY * k };
  }

  function center(name: string) {
    const b = boxes.get(name) ?? (() => {
      const n = network.nodes.find((n) => n.name === name);
      return n ? { ...rectOf(n) } : null;
    })();
    if (!b || !size.w) return;
    const k = Math.max(view.k, 0.9);
    view = { k, x: size.w / 2 - (b.x + b.w / 2) * k, y: size.h / 2 - (b.y + b.h / 2) * k };
  }

  // Fit when another network comes in or the canvas first gets its size.
  let fittedFor: string | null = null;
  $effect(() => {
    void size.w;
    if (network.path !== fittedFor && size.w > 0) {
      fittedFor = network.path;
      fitView();
    }
  });
  let focusedTick = 0;
  $effect(() => {
    if (focusTick !== focusedTick && size.w > 0 && selected) {
      focusedTick = focusTick;
      center(selected);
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
    const k = Math.min(4, Math.max(0.03, view.k * Math.exp(-e.deltaY * 0.0015)));
    view = { k, x: mx - ((mx - view.x) * k) / view.k, y: my - ((my - view.y) * k) / view.k };
  }

  let drag = $state<{ x: number; y: number; vx: number; vy: number; moved: boolean } | null>(null);
  function onDown(e: PointerEvent) {
    if (e.button !== 0 && e.button !== 1) return;
    svg?.focus();
    drag = { x: e.clientX, y: e.clientY, vx: view.x, vy: view.y, moved: false };
    (e.currentTarget as Element).setPointerCapture(e.pointerId);
  }
  function onMove(e: PointerEvent) {
    if (!drag) return;
    const dx = e.clientX - drag.x;
    const dy = e.clientY - drag.y;
    if (Math.abs(dx) + Math.abs(dy) > 3) drag.moved = true;
    view = { ...view, x: drag.vx + dx, y: drag.vy + dy };
  }
  function onUp() {
    if (drag && !drag.moved) selected = null;
    drag = null;
  }

  function enter(n: ToeNode) {
    if (n.family === "COMP" && networks.has(n.path)) onNavigate(n.path);
  }
  function goUp() {
    if (network.path) onNavigate(parentOf(network.path), network.path.split("/").pop()!);
  }
  function onKey(e: KeyboardEvent) {
    if (e.ctrlKey || e.altKey || e.metaKey) return;
    if (e.key === "u" || e.key === "U") {
      goUp();
    } else if (e.key === "h" || e.key === "H") fitView();
    else if (e.key === "Enter" && selected) {
      const n = network.nodes.find((n) => n.name === selected);
      if (n) enter(n);
    } else if (e.key === "Escape" || e.key === "Backspace") onBack();
    else return;
    e.preventDefault();
  }

  const crumbs = $derived.by(() => {
    const parts = network.path ? network.path.split("/") : [];
    return parts.map((name, i) => ({ name, path: parts.slice(0, i + 1).join("/") }));
  });
</script>

<div class="editor">
  <div class="toolbar">
    <button class="ghost tiny back" title="Back (Esc or the mouse back button)" disabled={!canBack && !network.path} onclick={onBack}>‹</button>
    <nav class="pathbar mono" aria-label="Network path">
      <button class="crumb" class:here={!network.path} onclick={() => onNavigate("")}>/</button>
      {#each crumbs as c, i (c.path)}
        {#if i}<span class="sep">/</span>{/if}
        <button class="crumb" class:here={c.path === network.path} onclick={() => onNavigate(c.path)}>{c.name}</button>
      {/each}
    </nav>
    {#if network.status && !single}<span class="net-status {network.status}">{network.status}</span>{/if}
    <span class="spacer"></span>
    {#if !single}
      <div class="switch">
        {#each [["before", "Before"], ["overlay", "Overlay"], ["after", "After"]] as const as [m, label] (m)}
          <button class="ghost tiny" class:active={mode === m} onclick={() => (mode = m)}>{label}</button>
        {/each}
      </div>
    {/if}
    {#if network.path}
      <button class="ghost tiny" title="Go to the parent network (U)" onclick={goUp}>Up</button>
    {/if}
    <button class="ghost tiny" title="Home: fit the whole network (H)" onclick={fitView}>Home</button>
  </div>

  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <svg
    bind:this={svg}
    class:dragging={drag?.moved}
    role="application"
    aria-label="TouchDesigner network {opPath(network.path)}"
    tabindex="0"
    onwheel={onWheel}
    onpointerdown={onDown}
    onpointermove={onMove}
    onpointerup={onUp}
    onpointercancel={() => (drag = null)}
    onkeydown={onKey}
  >
    <defs>
      <pattern id="td-dots" width="40" height="40" patternUnits="userSpaceOnUse" patternTransform="translate({view.x},{view.y}) scale({view.k})">
        <circle cx="0" cy="0" r="1.4" class="dot" />
      </pattern>
      <pattern id="td-checker" width="12" height="12" patternUnits="userSpaceOnUse">
        <rect width="12" height="12" fill="#1c1c1c" />
        <rect width="6" height="6" fill="#2a2a2a" />
        <rect x="6" y="6" width="6" height="6" fill="#2a2a2a" />
      </pattern>
    </defs>
    <rect width="100%" height="100%" class="backdrop" />
    <rect width="100%" height="100%" fill="url(#td-dots)" />
    <g transform="translate({view.x},{view.y}) scale({view.k})">
      <!-- Annotate COMPs: comments and network boxes behind everything -->
      {#each notes as n (n.name)}
        {@const a = noteBox(n)}
        {@const st = statusOf(n.status)}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <g
          class="note {st}"
          class:selected={selected === n.name}
          style="--c: {a.color}"
          onclick={() => (selected = n.name)}
          onpointerdown={(e) => e.stopPropagation()}
        >
          <rect x={a.x} y={a.y} width={a.w} height={a.h} class="note-body" />
          {#if a.titleH}
            <rect x={a.x} y={a.y} width={a.w} height={a.titleH} class="note-head" />
            <text x={a.x + 12} y={a.y + Math.min(a.titleH, 40) * 0.68} class="note-title" style="font-size: {Math.min(28, Math.max(12, a.titleH * 0.5))}px">
              {fit(a.title, `600 ${Math.min(28, Math.max(12, a.titleH * 0.5))}px ${FONT}`, a.w - 24)}
            </text>
          {/if}
          {#each a.body.slice(0, Math.floor((a.h - a.titleH - 12) / 20)) as line, i (i)}
            <text x={a.x + 12} y={a.y + a.titleH + 24 + i * 20} class="note-text">{fit(line, `14px ${FONT}`, a.w - 24)}</text>
          {/each}
        </g>
      {/each}

      {#if mode === "overlay" && !single}
        {#each tiles.filter((b) => b.node.oldTile) as b (b.node.name)}
          {@const o = b.node.oldTile!}
          <rect x={o.x} y={-(o.y + o.h)} width={o.w} height={o.h} class="ghost-tile" />
          <line x1={o.x + o.w / 2} y1={-(o.y + o.h / 2)} x2={b.x + b.w / 2} y2={b.y + b.h / 2} class="ghost-move" />
        {/each}
      {/if}

      {#each docks as d (d.from.node.name)}
        <line
          x1={d.from.x + d.from.w / 2}
          y1={d.from.y + d.from.h / 2}
          x2={d.to.x + d.to.w / 2}
          y2={d.to.y + d.to.h / 2}
          class="dock"
        />
      {/each}

      {#each wires as w (w.link.to + w.link.index + w.link.comp + w.link.from + (w.link.status ?? ""))}
        <path d={w.d} class="wire {statusOf(w.link.status)}" class:external={w.link.external} style="--wire: {w.color}" />
        {#if w.link.external}
          <text x={w.x} y={w.y + 4} class="ext-label" text-anchor="end">{w.link.from}</text>
        {/if}
      {/each}

      {#each tiles as b (b.node.name)}
        {@const n = b.node}
        {@const st = statusOf(n.status)}
        {@const fam = familyColor(n.family)}
        {@const vh = viewH(b)}
        {@const bypass = n.flags.includes("bypass")}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <g
          class="op {st}"
          class:selected={selected === n.name}
          class:bypass
          style="--fam: {fam}; --tint: {rgb(n.color) ?? 'rgb(140,140,140)'}"
          onclick={() => (selected = n.name)}
          ondblclick={() => enter(n)}
          onpointerdown={(e) => e.stopPropagation()}
        >
          <title>{opPath(n.path)} · {n.opType} {n.family}</title>
          {#if st || selected === n.name}
            <rect x={b.x - 5} y={b.y - 5} width={b.w + 10} height={b.h + 10} rx="4" class="outline" />
          {/if}
          <rect x={b.x} y={b.y} width={b.w} height={b.h} class="tile" />

          <!-- Viewer -->
          {#if n.viewer}
            {#if n.family === "DAT"}
              {@const table = datTable(n)}
              {@const lines = table ? null : datLines(n)}
              <rect x={b.x + 1} y={b.y + 1} width={b.w - 2} height={vh - 1} class="view dat-view" />
              {#if table}
                {@const cols = Math.min(4, Math.max(1, ...table.map((r) => r.length)))}
                {@const cw = (b.w - 8) / cols}
                {#each table.slice(0, Math.floor((vh - 6) / 11)) as row, r (r)}
                  {#each row.slice(0, cols) as cell, c (c)}
                    <rect x={b.x + 4 + c * cw} y={b.y + 4 + r * 11} width={cw} height="11" class="cell" />
                    <text x={b.x + 6 + c * cw} y={b.y + 12.5 + r * 11} class="dat-text">{clip(cell, Math.floor((cw - 4) / 4.6))}</text>
                  {/each}
                {/each}
              {:else if lines}
                {#each lines.slice(0, Math.floor((vh - 6) / 10)) as line, i (i)}
                  <text x={b.x + 5} y={b.y + 12 + i * 10} class="dat-text">{clip(line.replace(/\t/g, "  "), Math.floor((b.w - 10) / 4.6))}</text>
                {/each}
              {/if}
            {:else if n.family === "COMP"}
              {@const mini = miniature(b)}
              <rect x={b.x + 1} y={b.y + 1} width={b.w - 2} height={vh - 1} class="view comp-view" />
              {#if mini}
                {#each mini as m (m.key)}
                  <rect x={m.x} y={m.y} width={m.w} height={m.h} fill={m.color} class="mini {single ? '' : (m.status ?? '')}" />
                {/each}
              {:else}
                <text x={b.x + b.w / 2} y={b.y + vh / 2 + 5} class="type-label" text-anchor="middle">{n.opType}</text>
              {/if}
            {:else}
              <rect x={b.x + 1} y={b.y + 1} width={b.w - 2} height={vh - 1} class="view" fill={n.family === "TOP" ? "url(#td-checker)" : undefined} />
              {#if n.family === "CHOP"}
                {#each [0.25, 0.5, 0.75] as f (f)}
                  <line x1={b.x + 1} x2={b.x + b.w - 1} y1={b.y + vh * f} y2={b.y + vh * f} class="chop-grid" />
                {/each}
              {/if}
              <text x={b.x + b.w / 2} y={b.y + vh / 2 + 5} class="type-label" text-anchor="middle">{n.opType}</text>
            {/if}
          {:else}
            <text x={b.x + b.w / 2} y={b.y + vh / 2 + 6} class="type-big" text-anchor="middle">{fit(n.opType, `600 15px ${FONT}`, b.w - 12)}</text>
          {/if}

          <!-- Name strip -->
          <rect x={b.x} y={b.y + vh} width={b.w} height={NAME_H} class="strip" />
          <text x={b.x + 6} y={b.y + vh + 14.5} class="name">{fit(n.name, F_NAME, b.w - 12 - n.flags.length * 11)}</text>
          {#each ["display", "render", "lock", "export"].filter((f) => n.flags.includes(f)) as f, i (f)}
            {@const fx = b.x + b.w - 9 - i * 11}
            {@const fy = b.y + vh + NAME_H / 2}
            {#if f === "lock"}
              <rect x={fx - 3.5} y={fy - 1} width="7" height="5.5" rx="1" class="flag-lock" />
              <path d="M{fx - 2},{fy - 1} v-2 a2,2 0 0 1 4,0 v2" class="flag-lock-loop" />
            {:else}
              <circle cx={fx} cy={fy} r="3.6" class="flag flag-{f}"><title>{f} flag</title></circle>
            {/if}
          {/each}

          <!-- Connectors -->
          {#each Array(b.ins + b.compIns) as _, i (i)}
            <rect x={b.x - 6} y={inY(b, i) - 5} width="6" height="10" class="conn" class:comp-conn={i >= b.ins} />
          {/each}
          {#each Array(b.outs) as _, i (i)}
            <rect x={b.x + b.w} y={outY(b, i) - 5} width="6" height="10" class="conn" />
          {/each}

          {#if bypass}
            <rect x={b.x} y={b.y} width={b.w} height={vh} class="bypass-veil" />
          {/if}
          {#if n.innerChanges && !single}
            <g class="badge">
              <circle cx={b.x + b.w} cy={b.y} r="11" />
              <text x={b.x + b.w} y={b.y + 4} text-anchor="middle">{n.innerChanges > 99 ? "99+" : n.innerChanges}</text>
              <title>{n.innerChanges} change{n.innerChanges === 1 ? "" : "s"} inside — double-click to open</title>
            </g>
          {/if}
          {#if n.moved && !single && !n.status}
            <text x={b.x} y={b.y - 9} class="moved">moved</text>
          {/if}
        </g>
      {/each}
    </g>
  </svg>
  {#if !network.nodes.length}<div class="empty dim">This network is empty.</div>{/if}
</div>

<style>
  .editor {
    position: relative;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
  }
  .toolbar {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
    min-width: 0;
  }
  .pathbar {
    display: flex;
    align-items: center;
    gap: 2px;
    min-width: 0;
    overflow: hidden;
    font-size: 12px;
    background: #1a1a1a;
    border: 1px solid #333;
    border-radius: 3px;
    padding: 1px 4px;
  }
  .crumb {
    background: none;
    border: none;
    padding: 1px 3px;
    color: var(--text-dim);
    font: inherit;
    cursor: pointer;
    white-space: nowrap;
    border-radius: 2px;
  }
  .crumb:hover {
    color: var(--text);
    background: var(--accent-soft);
  }
  .crumb.here {
    color: var(--text);
  }
  .sep {
    color: #555;
  }
  .net-status {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .net-status.added {
    color: var(--added);
  }
  .net-status.removed {
    color: var(--deleted);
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
    cursor: default;
    user-select: none;
    touch-action: none;
    outline: none;
    font-family: Inter, "Segoe UI", system-ui, -apple-system, sans-serif;
  }
  svg.dragging {
    cursor: grabbing;
  }
  .backdrop {
    fill: #131315;
  }
  .dot {
    fill: #2a2a2f;
  }
  .back {
    font-size: 15px;
    line-height: 1;
    padding: 0 6px;
  }
  .empty {
    position: absolute;
    inset: 60px 0 auto;
    text-align: center;
  }

  /* Annotate boxes */
  .note-body {
    fill: color-mix(in srgb, var(--c) 22%, transparent);
    stroke: color-mix(in srgb, var(--c) 55%, transparent);
    stroke-width: 1.5;
    vector-effect: non-scaling-stroke;
  }
  .note-head {
    fill: color-mix(in srgb, var(--c) 70%, #000);
  }
  .note-title {
    fill: #f2f2f2;
    font-weight: 600;
  }
  .note-text {
    fill: #d8d8d8;
    font-size: 14px;
  }
  .note.selected .note-body {
    stroke: #fff;
  }
  .note.added .note-body {
    stroke: var(--added);
    stroke-width: 2.5;
  }
  .note.removed {
    opacity: 0.45;
  }
  .note.removed .note-body {
    stroke: var(--deleted);
    stroke-dasharray: 8 5;
    stroke-width: 2.5;
  }
  .note.changed .note-body {
    stroke: var(--modified);
    stroke-width: 2.5;
  }

  /* Wires */
  .wire {
    fill: none;
    stroke: color-mix(in srgb, var(--wire) 80%, #ddd);
    stroke-width: 2.2;
    stroke-linecap: round;
  }
  .wire.external {
    stroke-dasharray: 4 3;
  }
  .wire.added {
    stroke: var(--added);
    stroke-width: 3.5;
    filter: drop-shadow(0 0 3px var(--added));
  }
  .wire.removed {
    stroke: var(--deleted);
    stroke-width: 3;
    stroke-dasharray: 7 5;
    opacity: 0.8;
  }
  .ext-label {
    fill: #9a9a9a;
    font-size: 10px;
    font-family: var(--mono);
  }
  .dock {
    stroke: #8a8a8a;
    stroke-width: 1.2;
    stroke-dasharray: 3 4;
  }
  .ghost-tile {
    fill: none;
    stroke: var(--modified);
    stroke-width: 1.5;
    stroke-dasharray: 5 4;
    opacity: 0.55;
  }
  .ghost-move {
    stroke: var(--modified);
    stroke-width: 1;
    stroke-dasharray: 2 4;
    opacity: 0.5;
  }

  /* Operator tiles */
  .op {
    cursor: pointer;
  }
  .tile {
    fill: color-mix(in srgb, var(--tint) 22%, #1a1a1c);
    stroke: #3a3a40;
    stroke-width: 1;
  }
  .view {
    fill: #1b1b1b;
  }
  .dat-view {
    fill: #161616;
  }
  .comp-view {
    fill: #222;
  }
  .cell {
    fill: none;
    stroke: #333;
    stroke-width: 0.6;
  }
  .dat-text {
    fill: #cfcfcf;
    font-family: var(--mono);
    font-size: 7.6px;
  }
  .chop-grid {
    stroke: #2c2c2c;
    stroke-width: 1;
  }
  .mini {
    opacity: 0.75;
  }
  .mini.added {
    opacity: 1;
    stroke: var(--added);
    stroke-width: 1.5;
  }
  .mini.removed {
    opacity: 0.3;
    stroke: var(--deleted);
    stroke-width: 1.5;
  }
  .mini.changed {
    opacity: 1;
    stroke: var(--modified);
    stroke-width: 1.5;
  }
  .type-label {
    fill: #6c6c6c;
    font-size: 11px;
  }
  .type-big {
    fill: color-mix(in srgb, var(--fam) 75%, #fff);
    font-size: 15px;
    font-weight: 600;
  }
  .strip {
    fill: color-mix(in srgb, var(--fam) 62%, #111);
  }
  .name {
    fill: #f4f4f4;
    font-size: 12px;
    font-weight: 500;
  }
  .flag {
    stroke: #111;
    stroke-width: 0.8;
  }
  .flag-display {
    fill: #3f9dff;
  }
  .flag-render {
    fill: #c070ff;
  }
  .flag-export {
    fill: #7fe07f;
  }
  .flag-lock {
    fill: #e9e9e9;
  }
  .flag-lock-loop {
    fill: none;
    stroke: #e9e9e9;
    stroke-width: 1.2;
  }
  .conn {
    fill: color-mix(in srgb, var(--fam) 55%, #333);
    stroke: #0c0c0c;
    stroke-width: 0.8;
  }
  .comp-conn {
    fill: #7a7a7a;
  }
  .bypass-veil {
    fill: rgba(205, 175, 40, 0.18);
    pointer-events: none;
  }
  .op.bypass .strip {
    fill: #6b5f2b;
  }
  .outline {
    fill: none;
    stroke-width: 2.5;
  }
  .op.selected .outline {
    stroke: #fff;
  }
  .op.added .outline {
    stroke: var(--added);
    filter: drop-shadow(0 0 4px var(--added));
  }
  .op.removed {
    opacity: 0.45;
  }
  .op.removed .outline {
    stroke: var(--deleted);
    stroke-dasharray: 7 5;
  }
  .op.changed .outline {
    stroke: var(--modified);
    filter: drop-shadow(0 0 4px var(--modified));
  }
  .op.selected.added .outline,
  .op.selected.removed .outline,
  .op.selected.changed .outline {
    stroke-width: 4;
  }
  .badge circle {
    fill: var(--modified);
    stroke: #111;
    stroke-width: 1.5;
  }
  .badge text {
    fill: #111;
    font-size: 11px;
    font-weight: 700;
  }
  .moved {
    fill: var(--modified);
    font-size: 11px;
  }
</style>
