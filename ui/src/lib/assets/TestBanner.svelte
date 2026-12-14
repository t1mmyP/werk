<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { errorText } from "../api";
  import { assetsApi, type AssetTestState } from "../assetsApi";
  import Icon from "../Icon.svelte";

  // Shown on every tab while an asset version is being tested: the asset's
  // files show an old version in the working copy until it is kept or discarded.
  let {
    test,
    onEnded,
    onError,
    onOpen,
  }: {
    test: AssetTestState;
    onEnded: () => void;
    onError: (msg: string) => void;
    onOpen: () => void;
  } = $props();

  let busy = $state<"keep" | "discard" | null>(null);

  async function keep() {
    busy = "keep";
    try {
      await assetsApi.keepTest();
      onEnded();
    } catch (e) {
      onError(errorText(e));
    } finally {
      busy = null;
    }
  }

  async function discard() {
    const ok = await ask(
      `Put ${test.assetName} back the way it was before the test?${test.stash ? " Your earlier changes come back from the stash." : ""} Changes you made to its files during the test are lost.`,
      { title: "Discard test", kind: "warning", okLabel: "Discard" },
    );
    if (!ok) return;
    busy = "discard";
    try {
      await assetsApi.discardTest();
      onEnded();
    } catch (e) {
      onError(errorText(e));
    } finally {
      busy = null;
    }
  }
</script>

<div class="banner" role="status">
  <Icon name="play" size={14} />
  <span class="text">
    Testing <button class="link" onclick={onOpen}>{test.assetName} {test.label}</button>: {test.paths.length}
    {test.paths.length === 1 ? "file shows" : "files show"} this version in your working copy.
  </span>
  <button disabled={!!busy} onclick={discard}>{busy === "discard" ? "Discarding…" : "Discard"}</button>
  <button class="primary" disabled={!!busy} onclick={keep}>{busy === "keep" ? "Keeping…" : `Keep ${test.label}`}</button>
</div>

<style>
  .banner {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 14px;
    border-bottom: 1px solid rgba(227, 179, 65, 0.35);
    background: rgba(227, 179, 65, 0.1);
    color: var(--modified);
    font-size: 12px;
  }
  .text {
    flex: 1;
    color: var(--text);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    color: var(--modified);
    font-weight: 600;
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  button:not(.link) {
    font-size: 12px;
    padding: 3px 10px;
  }
</style>
