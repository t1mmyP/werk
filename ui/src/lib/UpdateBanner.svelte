<script lang="ts">
  // Hint shown on the home page and the start screen when a newer werk. is
  // available. The update itself happens in Settings → Updates.
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";
  import { settingsApi } from "./settingsApi";
  import { onUpdateAvailable, updateApi, type UpdateInfo } from "./updateApi";

  /** Placement (margins) set by the page that shows the hint. */
  let { style = "" }: { style?: string } = $props();

  /** Dismissed for this session (per version, so a newer one shows again). */
  const DISMISSED = "werk.update-dismissed";

  let info = $state<UpdateInfo | null>(null);
  let dismissed = $state<string | null>(sessionStorage.getItem(DISMISSED));

  onMount(() => {
    updateApi.status().then((s) => (info = s.available), () => {});
    const un = onUpdateAvailable((i) => (info = i));
    return () => {
      un.then((f) => f());
    };
  });

  function dismiss() {
    if (!info) return;
    dismissed = info.version;
    sessionStorage.setItem(DISMISSED, info.version);
  }
</script>

{#if info && dismissed !== info.version}
  <div class="update-banner" role="status" {style}>
    <Icon name="download" size={15} />
    <span class="text"><strong>werk. {info.version}</strong> is available.</span>
    <span class="spacer"></span>
    <button class="primary" onclick={() => settingsApi.openSettings("updates")}>Go to update</button>
    <button class="close" title="Later" aria-label="Hide until next start" onclick={dismiss}>
      <Icon name="x" size={14} />
    </button>
  </div>
{/if}

<style>
  .update-banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 10px 8px 14px;
    border: 1px solid var(--border-hover);
    background: var(--bg-2);
    font-size: 13px;
  }
  .spacer {
    flex: 1;
  }
  .text {
    min-width: 0;
  }
  .close {
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    padding: 0;
    border-color: transparent;
    background: transparent;
    color: var(--text-dim);
  }
  .close:hover {
    color: var(--text);
    background: var(--accent-soft);
  }
</style>
