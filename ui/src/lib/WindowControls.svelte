<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { isMac } from "./window";

  const win = getCurrentWindow();
  let maximized = $state(false);

  onMount(() => {
    const sync = () => win.isMaximized().then((m) => (maximized = m));
    sync();
    const un = win.onResized(sync);
    return () => {
      un.then((f) => f());
    };
  });
</script>

<!-- macOS draws its own traffic lights on the left. -->
{#if !isMac}
  <div class="controls" data-no-drag>
    <button title="Minimise" aria-label="Minimise" onclick={() => win.minimize()}>
      <svg viewBox="0 0 10 10" width="10" height="10"><path d="M0 5h10" /></svg>
    </button>
    <button title={maximized ? "Restore" : "Maximise"} aria-label="Maximise" onclick={() => win.toggleMaximize()}>
      {#if maximized}
        <svg viewBox="0 0 10 10" width="10" height="10"><path d="M2.5 2.5V.5h7v7h-2M.5 2.5h7v7h-7z" /></svg>
      {:else}
        <svg viewBox="0 0 10 10" width="10" height="10"><path d="M.5.5h9v9h-9z" /></svg>
      {/if}
    </button>
    <button class="close" title="Close" aria-label="Close" onclick={() => win.close()}>
      <svg viewBox="0 0 10 10" width="10" height="10"><path d="M.5.5l9 9M9.5.5l-9 9" /></svg>
    </button>
  </div>
{/if}

<style>
  .controls {
    display: flex;
    align-self: stretch;
    flex: none;
  }
  button {
    width: 46px;
    height: 100%;
    min-height: 32px;
    display: grid;
    place-items: center;
    padding: 0;
    border: none;
    border-radius: 0;
    background: transparent;
    color: var(--text-dim);
  }
  button:hover:not(:disabled) {
    background: var(--bg-3);
    color: var(--text);
  }
  button.close:hover:not(:disabled) {
    background: #c42b1c;
    color: #fff;
  }
  svg {
    fill: none;
    stroke: currentColor;
    stroke-width: 1;
    shape-rendering: crispEdges;
  }
</style>
