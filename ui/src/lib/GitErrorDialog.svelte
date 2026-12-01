<script lang="ts" module>
  export interface ProblemAction {
    label: string;
    title?: string;
    primary?: boolean;
    danger?: boolean;
    run: () => Promise<unknown> | unknown;
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import type { GitProblem } from "./gitErrors";
  import Icon from "./Icon.svelte";

  let {
    problem,
    actions,
    onShowFile,
    onRevealFile,
    onClose,
  }: {
    problem: GitProblem;
    actions: ProblemAction[];
    /** Opens the file in the Changes tab (the dialog closes). */
    onShowFile: (path: string) => void;
    /** Shows the file in Explorer / Finder. */
    onRevealFile: (path: string) => void;
    onClose: () => void;
  } = $props();

  let running = $state<string | null>(null);
  let showRaw = $state(false);

  const untracked = $derived(new Set(problem.untracked));

  async function act(a: ProblemAction) {
    running = a.label;
    try {
      await a.run();
    } finally {
      running = null;
    }
  }

  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !running) {
        e.preventDefault();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  const dir = (p: string) => (p.includes("/") ? p.slice(0, p.lastIndexOf("/") + 1) : "");
  const base = (p: string) => p.slice(p.lastIndexOf("/") + 1);
</script>

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && !running && onClose()}>
  <div class="dialog" role="alertdialog" aria-modal="true" aria-labelledby="git-error-title">
    <header>
      <span class="ico"><Icon name="alert" size={18} /></span>
      <h2 id="git-error-title">{problem.title}</h2>
      <button class="ghost close" aria-label="Close" disabled={!!running} onclick={onClose}><Icon name="x" size={14} /></button>
    </header>

    <div class="body">
      <p>{problem.explanation}</p>

      {#if problem.files.length}
        <ul class="files">
          {#each problem.files as f (f)}
            <li>
              <button class="file" title="Show in Changes" onclick={() => onShowFile(f)}>
                <Icon name="file" size={14} />
                <span class="name"><span class="dim">{dir(f)}</span>{base(f)}</span>
                {#if untracked.has(f)}<span class="tag">untracked</span>{/if}
              </button>
              <button class="ghost small reveal" title="Show in folder" aria-label="Show {f} in folder" onclick={() => onRevealFile(f)}>
                <Icon name="folder" size={14} />
              </button>
            </li>
          {/each}
        </ul>
      {/if}

      <button class="ghost small details" onclick={() => (showRaw = !showRaw)}>
        <span class="chev" class:open={showRaw}><Icon name="chevron" size={11} /></span>
        Git output
      </button>
      {#if showRaw}<pre>{problem.raw}</pre>{/if}
    </div>

    <footer>
      <span class="spacer"></span>
      <button disabled={!!running} onclick={onClose}>Close</button>
      {#each actions as a (a.label)}
        <button class:primary={a.primary} class:danger={a.danger} title={a.title} disabled={!!running} onclick={() => act(a)}>
          {running === a.label ? `${a.label}…` : a.label}
        </button>
      {/each}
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
    width: min(560px, calc(100vw - 48px));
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
    flex-wrap: wrap;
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
    margin: 0 0 12px;
    padding: 4px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg);
    max-height: 220px;
    overflow: auto;
  }
  .files li {
    display: flex;
    align-items: center;
  }
  .file {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    border-color: transparent;
    background: transparent;
    text-align: left;
    color: var(--text-dim);
  }
  .file:hover:not(:disabled) {
    background: var(--accent-soft);
    border-color: transparent;
    color: var(--text);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-family: var(--mono);
    font-size: 12px;
    color: var(--text);
    text-decoration: underline;
    text-decoration-color: transparent;
  }
  .file:hover .name {
    text-decoration-color: var(--text-dim);
  }
  .dim {
    color: var(--text-dim);
  }
  .tag {
    font-size: 10px;
    padding: 0 6px;
    border-radius: 8px;
    border: 1px solid var(--border);
    color: var(--text-dim);
  }
  .reveal {
    display: grid;
    padding: 4px 6px;
    color: var(--text-dim);
  }
  .reveal:hover:not(:disabled) {
    color: var(--text);
  }
  .details {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 2px 4px;
    color: var(--text-dim);
    font-size: 12px;
  }
  .chev {
    display: grid;
    transform: rotate(-90deg);
    transition: transform 0.12s;
  }
  .chev.open {
    transform: none;
  }
  pre {
    margin: 6px 0 0;
    padding: 8px 10px;
    border-radius: 6px;
    background: var(--bg);
    border: 1px solid var(--border);
    white-space: pre-wrap;
    font-family: var(--mono);
    font-size: 11.5px;
    max-height: 200px;
    overflow: auto;
    color: var(--text-dim);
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
