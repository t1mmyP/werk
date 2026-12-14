<script lang="ts">
  // Window title bar shared by the home screen and the project view: werk logo
  // (back to all projects), the open project's name or a tagline, optional
  // actions on the right, and the window controls. Empty space drags the
  // window; double-click maximises (see `dragRegion`).
  //
  // On macOS the native traffic lights sit in this bar (overlay title bar);
  // `trafficLightPosition` in app/tauri.macos.conf.json centres them in its
  // height, so keep the two in sync when changing `--titlebar-h`.
  import type { Snippet } from "svelte";
  import WindowControls from "./WindowControls.svelte";
  import { dragRegion, isMac } from "./window";

  let {
    project = null,
    tagline = null,
    onHome,
    tabs,
    actions,
  }: {
    project?: string | null;
    tagline?: string | null;
    onHome?: () => void;
    /** Open project tabs; shown instead of the project name / tagline. */
    tabs?: Snippet;
    actions?: Snippet;
  } = $props();
</script>

<div class="titlebar" class:mac={isMac} use:dragRegion>
  {#if onHome}
    <button class="logo" title="Back to all projects" aria-label="werk. – back to all projects" onclick={onHome}>werk.</button>
  {:else}
    <span class="logo">werk.</span>
  {/if}
  {#if tabs}
    <div class="tabs">{@render tabs()}</div>
  {:else if project}
    <span class="sep">/</span>
    <span class="project" title={project}>{project}</span>
  {:else if tagline}
    <span class="tagline">{tagline}</span>
  {/if}
  <span class="spacer"></span>
  {#if actions}
    <div class="actions">{@render actions()}</div>
  {/if}
  <WindowControls />
</div>

<style>
  .titlebar {
    --titlebar-h: 56px;
    display: flex;
    align-items: center;
    gap: 8px;
    height: var(--titlebar-h);
    flex: none;
    padding-left: 24px;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }
  /* Room for the native traffic lights (overlay title bar). */
  .titlebar.mac {
    padding-left: 96px;
    padding-right: 16px;
  }
  .logo {
    font-family: "Bitcount Single", var(--mono);
    font-size: 28px;
    font-weight: 500;
    line-height: 1;
    color: #fff;
    padding: 3px 6px;
    margin-left: -6px;
    border: none;
    border-radius: 6px;
    background: transparent;
    text-shadow: 0 0 18px rgba(255, 255, 255, 0.25);
  }
  button.logo:hover:not(:disabled) {
    background: var(--bg-3);
  }
  .sep {
    color: var(--text-dim);
    font-size: 12px;
  }
  .project,
  .tagline {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--text-dim);
  }
  .tagline {
    margin-left: 6px;
  }
  .tabs {
    flex: 0 1 auto;
    min-width: 0;
    display: flex;
    margin-left: 10px;
  }
  .spacer {
    flex: 1;
    min-width: 24px;
    align-self: stretch;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex: none;
  }
</style>
