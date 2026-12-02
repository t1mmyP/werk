<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  // A modal in the style of the git error dialog: header, body, footer with
  // actions. Enter submits (outside text areas), Escape cancels.
  let {
    title,
    icon = "alert",
    tone = "neutral",
    submitLabel,
    submitDanger = false,
    canSubmit = true,
    busy = false,
    width = 480,
    onSubmit,
    onClose,
    children,
  }: {
    title: string;
    icon?: IconName;
    tone?: "neutral" | "warn" | "danger";
    submitLabel: string;
    submitDanger?: boolean;
    canSubmit?: boolean;
    /** While true, the buttons are disabled and the submit label gets an ellipsis. */
    busy?: boolean;
    width?: number;
    onSubmit: () => unknown;
    onClose: () => void;
    children: Snippet;
  } = $props();

  let form = $state<HTMLFormElement>();

  onMount(() => {
    // Focus the first field, else the submit button.
    const first = form?.querySelector<HTMLElement>("input:not([type=checkbox]):not([type=radio]), select, textarea");
    (first ?? form?.querySelector<HTMLElement>("button[type=submit]"))?.focus();
    // Capture phase: views behind the dialog never see these keys.
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !busy) {
        e.preventDefault();
        e.stopImmediatePropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });
</script>

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && !busy && onClose()}>
  <div class="dialog" role="dialog" aria-modal="true" aria-label={title} style:width="min({width}px, calc(100vw - 48px))">
  <form
    bind:this={form}
    onsubmit={(e) => {
      e.preventDefault();
      if (canSubmit && !busy) onSubmit();
    }}
  >
    <header>
      <span class="ico {tone}"><Icon name={icon} size={17} /></span>
      <h2>{title}</h2>
      <button type="button" class="ghost close" aria-label="Close" disabled={busy} onclick={onClose}>
        <Icon name="x" size={14} />
      </button>
    </header>
    <div class="body">
      {@render children()}
    </div>
    <footer>
      <span class="spacer"></span>
      <button type="button" disabled={busy} onclick={onClose}>Cancel</button>
      <button type="submit" class:primary={!submitDanger} class:danger={submitDanger} disabled={!canSubmit || busy}>
        {busy ? `${submitLabel}…` : submitLabel}
      </button>
    </footer>
  </form>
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
  .dialog,
  form {
    max-height: calc(100vh - 48px);
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .dialog {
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
    color: var(--text-dim);
  }
  .ico.warn {
    color: var(--modified);
  }
  .ico.danger {
    color: var(--deleted);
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
    display: flex;
    flex-direction: column;
    gap: 12px;
    line-height: 1.5;
  }
  .body :global(p) {
    margin: 0;
  }
  .body :global(.field) {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .body :global(.field > span) {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-dim);
  }
  .body :global(.check) {
    display: flex;
    align-items: flex-start;
    gap: 8px;
  }
  .body :global(.check input) {
    margin-top: 3px;
  }
  .body :global(.check small),
  .body :global(.note) {
    display: block;
    color: var(--text-dim);
    font-size: 12px;
  }
  .spacer {
    flex: 1;
  }
  button.danger {
    background: rgba(229, 96, 90, 0.2);
    color: #ffb4b0;
    border-color: rgba(229, 96, 90, 0.55);
    font-weight: 600;
  }
  button.danger:hover:not(:disabled) {
    border-color: var(--deleted);
  }
</style>
