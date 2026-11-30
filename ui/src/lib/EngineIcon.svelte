<script lang="ts" module>
  import { siGodotengine, siUnity, siUnrealengine } from "simple-icons";
  import type { EngineKind } from "./api";

  type Icon = { path: string; color: string; title: string; evenodd?: boolean };

  // TouchDesigner has no Simple Icons entry, so it gets a plain mark of our
  // own: a rounded tile with the letters "TD" cut out. It is drawn as one
  // even-odd path (no <text>), so it renders the same in every WebView and
  // font setup and lets the row background show through the letters.
  const TOUCHDESIGNER =
    // tile
    "M6 2H18a4 4 0 0 1 4 4V18a4 4 0 0 1-4 4H6a4 4 0 0 1-4-4V6a4 4 0 0 1 4-4Z" +
    // T
    "M4.5 7H10.5V9H8.5V17H6.5V9H4.5Z" +
    // D, with its counter
    "M12 7H14.5a5 5 0 0 1 0 10H12Z" +
    "M14 9H14.5a3 3 0 0 1 0 6H14Z";

  // Brand logos from Simple Icons (CC0). Unreal and Unity are black/white
  // marks, so they take the text colour; the TouchDesigner mark does too.
  const ICONS: Partial<Record<EngineKind, Icon>> = {
    unreal: { path: siUnrealengine.path, color: "currentColor", title: siUnrealengine.title },
    unity: { path: siUnity.path, color: "currentColor", title: siUnity.title },
    touchdesigner: { path: TOUCHDESIGNER, color: "currentColor", title: "TouchDesigner", evenodd: true },
    godot: { path: siGodotengine.path, color: `#${siGodotengine.hex}`, title: siGodotengine.title },
  };
</script>

<script lang="ts">
  let { kind, size = 14 }: { kind: EngineKind; size?: number } = $props();
  const icon = $derived(ICONS[kind]);
</script>

{#if icon}
  <svg role="img" aria-label={icon.title} viewBox="0 0 24 24" width={size} height={size} fill={icon.color}>
    <path d={icon.path} fill-rule={icon.evenodd ? "evenodd" : undefined} />
  </svg>
{/if}

<style>
  svg {
    flex: none;
    display: inline-block;
    vertical-align: middle;
  }
</style>
