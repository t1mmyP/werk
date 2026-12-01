<script lang="ts" module>
  import { siGodotengine, siUnity, siUnrealengine } from "simple-icons";
  import type { EngineKind } from "./api";

  type Icon = { path: string; color: string; title: string };

  // Brand logos from Simple Icons (CC0). Unreal and Unity are black/white
  // marks, so they take the text colour. TouchDesigner has no Simple Icons
  // entry; its app icon is drawn below.
  const ICONS: Partial<Record<EngineKind, Icon>> = {
    unreal: { path: siUnrealengine.path, color: "currentColor", title: siUnrealengine.title },
    unity: { path: siUnity.path, color: "currentColor", title: siUnity.title },
    godot: { path: siGodotengine.path, color: `#${siGodotengine.hex}`, title: siGodotengine.title },
  };
</script>

<script lang="ts">
  let { kind, size = 14 }: { kind: EngineKind; size?: number } = $props();
  const icon = $derived(ICONS[kind]);
</script>

{#if kind === "touchdesigner"}
  <!-- TouchDesigner's app icon: an olive tile split down the middle, four
       corner nodes wired to a central ring. Traced from TouchDesigner.exe
       on a 256 grid; lines are a little bolder so they survive at 14px. -->
  <svg role="img" aria-label="TouchDesigner" viewBox="0 0 256 256" width={size} height={size}>
    <rect x="5" y="5" width="246" height="246" fill="#848F64" stroke="#000" stroke-width="10" />
    <g stroke="#000" stroke-width="10">
      <line x1="128" y1="5" x2="128" y2="251" />
      <line x1="50" y1="50" x2="206" y2="206" />
      <line x1="206" y1="50" x2="50" y2="206" />
    </g>
    <g fill="#000">
      <rect x="32" y="32" width="38" height="38" />
      <rect x="186" y="32" width="38" height="38" />
      <rect x="32" y="186" width="38" height="38" />
      <rect x="186" y="186" width="38" height="38" />
    </g>
    <circle cx="128" cy="128" r="56" fill="#fff" stroke="#000" stroke-width="12" />
    <rect x="113" y="113" width="30" height="30" fill="#000" />
  </svg>
{:else if icon}
  <svg role="img" aria-label={icon.title} viewBox="0 0 24 24" width={size} height={size} fill={icon.color}>
    <path d={icon.path} />
  </svg>
{/if}

<style>
  svg {
    flex: none;
    display: inline-block;
    vertical-align: middle;
  }
</style>
