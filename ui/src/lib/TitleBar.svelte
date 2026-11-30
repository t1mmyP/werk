<script lang="ts">
  // Slim window title bar above the project toolbar: werk logo (back to all
  // projects), the open project's name, and the window controls. Empty space
  // drags the window; double-click maximises (see `dragRegion`).
  import WindowControls from "./WindowControls.svelte";
  import { dragRegion, isMac } from "./window";

  let { project = null, onHome }: { project?: string | null; onHome?: () => void } = $props();
</script>

<div class="titlebar" class:mac={isMac} use:dragRegion>
  {#if onHome}
    <button class="logo" title="Back to all projects" aria-label="werk. – back to all projects" onclick={onHome}>werk.</button>
  {:else}
    <span class="logo">werk.</span>
  {/if}
  {#if project}
    <span class="sep">/</span>
    <span class="project" title={project}>{project}</span>
  {/if}
  <span class="spacer"></span>
  <WindowControls />
</div>

<style>
  .titlebar {
    display: flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    flex: none;
    padding-left: 12px;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
    user-select: none;
  }
  /* Room for the native traffic lights (overlay title bar). */
  .titlebar.mac {
    padding-left: 78px;
    padding-right: 12px;
  }
  .logo {
    font-family: "Bitcount Single", var(--mono);
    font-size: 17px;
    font-weight: 500;
    line-height: 1;
    color: #fff;
    padding: 3px 6px;
    margin-left: -6px;
    border: none;
    border-radius: 6px;
    background: transparent;
    text-shadow: 0 0 12px rgba(255, 255, 255, 0.2);
  }
  button.logo:hover:not(:disabled) {
    background: var(--bg-3);
  }
  .sep {
    color: var(--text-dim);
    font-size: 12px;
  }
  .project {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 12px;
    color: var(--text-dim);
  }
  .spacer {
    flex: 1;
    align-self: stretch;
  }
</style>
