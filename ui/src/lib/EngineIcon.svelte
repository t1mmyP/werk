<script lang="ts" module>
  import { siGodotengine, siUnity, siUnrealengine } from "simple-icons";
  import type { EngineKind } from "./api";

  // Brand logos from Simple Icons (CC0). Unreal and Unity are black/white
  // marks, so they take the text colour. TouchDesigner has no Simple Icons
  // entry and is drawn as a small "TD" mark below.
  const ICONS: Partial<Record<EngineKind, { path: string; color: string; title: string }>> = {
    unreal: { path: siUnrealengine.path, color: "currentColor", title: siUnrealengine.title },
    unity: { path: siUnity.path, color: "currentColor", title: siUnity.title },
    godot: { path: siGodotengine.path, color: `#${siGodotengine.hex}`, title: siGodotengine.title },
  };
</script>

<script lang="ts">
  let { kind, size = 14 }: { kind: EngineKind; size?: number } = $props();
  const icon = $derived(ICONS[kind]);
</script>

{#if icon}
  <svg role="img" aria-label={icon.title} viewBox="0 0 24 24" width={size} height={size} fill={icon.color}>
    <path d={icon.path} />
  </svg>
{:else if kind === "touchdesigner"}
  <svg role="img" aria-label="TouchDesigner" viewBox="0 0 24 24" width={size} height={size}>
    <rect x="1" y="3" width="22" height="18" rx="4" fill="currentColor" opacity="0.9" />
    <text x="12" y="16.5" text-anchor="middle" font-size="11" font-weight="700" font-family="system-ui, sans-serif" fill="var(--bg)">TD</text>
  </svg>
{/if}

<style>
  svg {
    flex: none;
    display: inline-block;
    vertical-align: middle;
  }
</style>
