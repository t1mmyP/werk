<script lang="ts">
  import { onMount } from "svelte";
  import Icon from "./Icon.svelte";

  let {
    paths,
    onConfirm,
    onCancel,
  }: {
    paths: string[];
    /** `dontAsk`: the "Don't ask again" box was ticked. */
    onConfirm: (dontAsk: boolean) => void;
    onCancel: () => void;
  } = $props();

  let dontAsk = $state(false);
  let confirmBtn = $state<HTMLButtonElement>();

  onMount(() => {
    confirmBtn?.focus();
    // Capture phase, so the Changes view's own shortcuts (Enter stages,
    // Escape clears the selection) never see these keys while the dialog is open.
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopImmediatePropagation();
        onCancel();
      } else if (e.key === "Enter" && (e.target as HTMLElement | null)?.tagName !== "BUTTON") {
        e.preventDefault();
        e.stopImmediatePropagation();
        onConfirm(dontAsk);
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  const SHOWN = 8;
  const dir = (p: string) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/") + 1) : "");
  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);
</script>

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && onCancel()}>
  <div class="dialog" role="alertdialog" aria-modal="true" aria-labelledby="discard-title">
    <header>
      <span class="ico"><Icon name="alert" size={18} /></span>
      <h2 id="discard-title">Discard changes</h2>
      <button class="ghost close" aria-label="Close" onclick={onCancel}><Icon name="x" size={14} /></button>
    </header>

    <div class="body">
      <p>
        Discard the changes in {paths.length === 1 ? "this file" : `these ${paths.length.toLocaleString()} files`}?
        This cannot be undone. Untracked files are deleted.
      </p>
      <ul class="files">
        {#each paths.slice(0, SHOWN) as f (f)}
          <li title={f}><span class="dim">{dir(f)}</span>{base(f)}</li>
        {/each}
        {#if paths.length > SHOWN}
          <li class="dim">… and {(paths.length - SHOWN).toLocaleString()} more</li>
        {/if}
      </ul>
    </div>

    <footer>
      <label class="dim">
        <input type="checkbox" bind:checked={dontAsk} />
        Don't ask again
      </label>
      <span class="spacer"></span>
      <button onclick={onCancel}>Cancel</button>
      <button class="danger" bind:this={confirmBtn} onclick={() => onConfirm(dontAsk)}>Discard</button>
    </footer>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    background: rgba(0, 0, 0, 0.6);
    display: grid;
    place-items: center;
    z-index: 60;
  }
  .dialog {
    width: min(480px, calc(100vw - 48px));
    max-height: calc(100vh - 48px);
    display: flex;
    flex-direction: column;
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: 12px;
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.6);
  }
  header,
  footer {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 12px 16px;
  }
  header {
    border-bottom: 1px solid var(--border);
  }
  footer {
    border-top: 1px solid var(--border);
  }
  .ico {
    display: grid;
    color: var(--modified);
  }
  h2 {
    flex: 1;
    margin: 0;
    font-size: 14px;
  }
  .close {
    display: grid;
    padding: 4px;
  }
  .body {
    padding: 14px 16px;
    overflow: auto;
    min-height: 0;
  }
  p {
    margin: 0 0 12px;
    line-height: 1.5;
    color: var(--text);
  }
  .files {
    list-style: none;
    margin: 0;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg);
    font-family: var(--mono);
    font-size: 12px;
  }
  .files li {
    padding: 2px 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .dim {
    color: var(--text-dim);
  }
  label {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
  }
  .spacer {
    flex: 1;
  }
  button.danger {
    color: #ffb4b0;
    border-color: rgba(229, 96, 90, 0.45);
  }
  button.danger:hover:not(:disabled) {
    border-color: var(--deleted);
  }
</style>
