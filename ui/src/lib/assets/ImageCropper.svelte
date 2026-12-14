<script lang="ts">
  import Dialog from "../Dialog.svelte";

  // Crops an image for an asset's picture, which is always square: a square
  // frame over the image that can be moved and resized at its corners. The
  // result is at most OUT_SIDE pixels: a JPEG, or a PNG when it has
  // transparent pixels.
  let {
    src,
    onDone,
    onClose,
  }: {
    /** The image (data URL). */
    src: string;
    /** The cropped picture as a data URL. */
    onDone: (dataUrl: string) => void;
    onClose: () => void;
  } = $props();

  const OUT_SIDE = 512;
  const STAGE_W = 560;
  const STAGE_H = 380;
  const MIN = 16;
  const HANDLES = ["nw", "ne", "sw", "se"] as const;

  /** The frame in image pixels (always square). */
  type Frame = { x: number; y: number; size: number };
  type Handle = "move" | (typeof HANDLES)[number];

  let img = $state<HTMLImageElement | null>(null);
  let error = $state<string | null>(null);
  let crop = $state<Frame>({ x: 0, y: 0, size: 0 });
  let stage = $state<HTMLElement>();

  const nw = $derived(img?.naturalWidth ?? 0);
  const nh = $derived(img?.naturalHeight ?? 0);
  /** Screen pixels per image pixel. */
  const scale = $derived(nw && nh ? Math.min(STAGE_W / nw, STAGE_H / nh, 4) : 1);
  const outSide = $derived(Math.max(1, Math.round(Math.min(crop.size, OUT_SIDE))));

  $effect(() => {
    const image = new Image();
    image.onload = () => {
      img = image;
      reset();
    };
    image.onerror = () => (error = "The image could not be read.");
    image.src = src;
  });

  /** The largest square, centred. */
  function reset() {
    if (!nw || !nh) return;
    const size = Math.min(nw, nh);
    crop = { x: (nw - size) / 2, y: (nh - size) / 2, size };
  }

  const clamp = (v: number, lo: number, hi: number) => Math.min(Math.max(v, lo), hi);

  let drag: { handle: Handle; start: Frame; px: number; py: number } | null = null;

  /** Pointer position in image pixels. */
  function point(e: PointerEvent) {
    const r = stage!.getBoundingClientRect();
    return { x: (e.clientX - r.left) / scale, y: (e.clientY - r.top) / scale };
  }

  function down(e: PointerEvent, handle: Handle) {
    if (e.button !== 0) return;
    e.preventDefault();
    e.stopPropagation();
    const p = point(e);
    drag = { handle, start: { ...crop }, px: p.x, py: p.y };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function move(e: PointerEvent) {
    if (!drag) return;
    const p = point(e);
    const s = drag.start;
    if (drag.handle === "move") {
      crop = { ...s, x: clamp(s.x + p.x - drag.px, 0, nw - s.size), y: clamp(s.y + p.y - drag.py, 0, nh - s.size) };
      return;
    }
    // A corner: the opposite corner stays, the frame stays square and inside the image.
    const left = drag.handle.endsWith("w");
    const top = drag.handle.startsWith("n");
    const ax = left ? s.x + s.size : s.x;
    const ay = top ? s.y + s.size : s.y;
    const max = Math.min(left ? ax : nw - ax, top ? ay : nh - ay);
    const size = clamp(Math.max(Math.abs(p.x - ax), Math.abs(p.y - ay)), Math.min(MIN, max), max);
    crop = { x: left ? ax - size : ax, y: top ? ay - size : ay, size };
  }

  function up() {
    drag = null;
  }

  /** Arrow keys move the frame (Shift: by 10 pixels). */
  function key(e: KeyboardEvent) {
    const step = (e.shiftKey ? 10 : 1) / scale;
    const d = { ArrowLeft: [-step, 0], ArrowRight: [step, 0], ArrowUp: [0, -step], ArrowDown: [0, step] }[e.key];
    if (!d) return;
    e.preventDefault();
    crop = { ...crop, x: clamp(crop.x + d[0], 0, nw - crop.size), y: clamp(crop.y + d[1], 0, nh - crop.size) };
  }

  function apply() {
    if (!img) return;
    const canvas = document.createElement("canvas");
    canvas.width = outSide;
    canvas.height = outSide;
    const ctx = canvas.getContext("2d")!;
    ctx.imageSmoothingQuality = "high";
    ctx.drawImage(img, crop.x, crop.y, crop.size, crop.size, 0, 0, outSide, outSide);
    const pixels = ctx.getImageData(0, 0, outSide, outSide).data;
    let transparent = false;
    for (let i = 3; i < pixels.length; i += 4) {
      if (pixels[i] < 250) {
        transparent = true;
        break;
      }
    }
    onDone(transparent ? canvas.toDataURL("image/png") : canvas.toDataURL("image/jpeg", 0.9));
  }
</script>

<Dialog title="Crop picture" icon="crop" submitLabel="Use picture" canSubmit={!!img} width={620} onSubmit={apply} {onClose}>
  {#if error}
    <p class="err">{error}</p>
  {:else if img}
    <div class="frame">
      <div
        class="stage"
        role="application"
        aria-label="Image to crop"
        bind:this={stage}
        style:width="{nw * scale}px"
        style:height="{nh * scale}px"
        onpointermove={move}
        onpointerup={up}
        onpointercancel={up}
      >
        <img {src} alt="" draggable="false" />
        <div
          class="crop"
          role="slider"
          tabindex="0"
          aria-label="Crop frame; arrow keys move it"
          aria-valuenow={Math.round(crop.x)}
          style:left="{crop.x * scale}px"
          style:top="{crop.y * scale}px"
          style:width="{crop.size * scale}px"
          style:height="{crop.size * scale}px"
          onpointerdown={(e) => down(e, "move")}
          onkeydown={key}
        >
          <span class="grid v1"></span><span class="grid v2"></span><span class="grid h1"></span><span class="grid h2"></span>
          {#each HANDLES as h (h)}
            <span
              class="handle {h}"
              role="presentation"
              onpointerdown={(e) => down(e, h)}
            ></span>
          {/each}
        </div>
      </div>
    </div>
    <p class="note">
      Drag the frame to move it, its corners to resize it. Saved as {outSide} × {outSide} px
      (from {Math.round(crop.size)} × {Math.round(crop.size)}).
      <button type="button" class="link" onclick={reset}>Largest square</button>
    </p>
  {:else}
    <p class="note">Loading…</p>
  {/if}
</Dialog>

<style>
  button.link {
    padding: 0;
    border: none;
    background: none;
    font-size: 11px;
    color: var(--text-dim);
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .frame {
    display: grid;
    place-items: center;
    min-height: 200px;
    padding: 12px;
    border-radius: 8px;
    border: 1px solid var(--border);
    /* checkerboard shows transparency */
    background-color: var(--bg);
    background-image:
      linear-gradient(45deg, rgba(255, 255, 255, 0.04) 25%, transparent 25%, transparent 75%, rgba(255, 255, 255, 0.04) 75%),
      linear-gradient(45deg, rgba(255, 255, 255, 0.04) 25%, transparent 25%, transparent 75%, rgba(255, 255, 255, 0.04) 75%);
    background-size: 16px 16px;
    background-position:
      0 0,
      8px 8px;
  }
  .stage {
    position: relative;
    overflow: hidden;
    touch-action: none;
    user-select: none;
  }
  .stage img {
    display: block;
    width: 100%;
    height: 100%;
    pointer-events: none;
  }
  .crop {
    position: absolute;
    box-sizing: border-box;
    border: 1px solid rgba(255, 255, 255, 0.9);
    box-shadow: 0 0 0 9999px rgba(0, 0, 0, 0.55);
    cursor: move;
    outline: none;
  }
  .crop:focus-visible {
    border-color: var(--unpushed);
  }
  .grid {
    position: absolute;
    background: rgba(255, 255, 255, 0.28);
    pointer-events: none;
  }
  .v1,
  .v2 {
    top: 0;
    bottom: 0;
    width: 1px;
  }
  .v1 {
    left: 33.33%;
  }
  .v2 {
    left: 66.66%;
  }
  .h1,
  .h2 {
    left: 0;
    right: 0;
    height: 1px;
  }
  .h1 {
    top: 33.33%;
  }
  .h2 {
    top: 66.66%;
  }
  .handle {
    position: absolute;
    width: 12px;
    height: 12px;
    margin: -6px;
    background: #fff;
    border: 1px solid rgba(0, 0, 0, 0.5);
    border-radius: 2px;
  }
  .nw {
    left: 0;
    top: 0;
    cursor: nwse-resize;
  }
  .ne {
    right: 0;
    top: 0;
    cursor: nesw-resize;
  }
  .sw {
    left: 0;
    bottom: 0;
    cursor: nesw-resize;
  }
  .se {
    right: 0;
    bottom: 0;
    cursor: nwse-resize;
  }
  .err {
    color: #ffb4b0;
  }
</style>
