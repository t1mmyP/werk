<script lang="ts" module>
  /** "Color_Ribbon_Effect" → "CR", "moonfall" → "MO", "MyGame" → "MG". */
  export function initials(name: string): string {
    const words = name
      .replace(/([a-z])([A-Z])/g, "$1 $2")
      .split(/[\s\-_.]+/)
      .filter(Boolean);
    if (words.length >= 2) return (words[0][0] + words[1][0]).toUpperCase();
    return (words[0] ?? "?").slice(0, 2).toUpperCase();
  }

  /** Stable hue per project, so a project keeps its colour across sessions. */
  function hue(key: string): number {
    let h = 0;
    for (const c of key) h = (h * 31 + c.charCodeAt(0)) >>> 0;
    return h % 360;
  }
</script>

<script lang="ts">
  let {
    src,
    name,
    colorKey,
    size = 56,
  }: { src: string | null; name: string; colorKey: string; size?: number } = $props();

  let broken = $state(false);
  const h = $derived(hue(colorKey));
</script>

{#if src && !broken}
  <img class="icon" {src} alt="" width={size} height={size} style:--size="{size}px" onerror={() => (broken = true)} />
{:else}
  <div
    class="icon fallback"
    style:--size="{size}px"
    style:background="linear-gradient(135deg, hsl({h} 55% 42%), hsl({(h + 40) % 360} 50% 30%))"
    aria-hidden="true"
  >
    {initials(name)}
  </div>
{/if}

<style>
  .icon {
    flex: none;
    width: var(--size);
    height: var(--size);
    border-radius: calc(var(--size) * 0.22);
    object-fit: contain;
  }
  img.icon {
    background: var(--bg-3);
  }
  .fallback {
    display: grid;
    place-items: center;
    color: rgba(255, 255, 255, 0.92);
    font-weight: 700;
    font-size: calc(var(--size) * 0.36);
    letter-spacing: 0.02em;
    user-select: none;
  }
</style>
