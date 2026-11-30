<script lang="ts" generics="T extends string">
  import Icon, { type IconName } from "./Icon.svelte";

  // One tab style for every page: text tabs with a white bar on the bottom
  // edge of the bar they sit in. Give the parent a bottom border.
  let {
    tabs,
    active,
    onSelect,
  }: {
    tabs: { id: T; label: string; icon?: IconName; count?: number | string }[];
    active: T;
    onSelect: (id: T) => void;
  } = $props();
</script>

<div class="tabs" role="tablist">
  {#each tabs as t (t.id)}
    <button
      role="tab"
      class:active={active === t.id}
      aria-selected={active === t.id}
      onclick={() => onSelect(t.id)}
    >
      {#if t.icon}<Icon name={t.icon} size={15} />{/if}
      <span>{t.label}</span>
      {#if t.count}<span class="count">{t.count}</span>{/if}
    </button>
  {/each}
</div>

<style>
  .tabs {
    display: flex;
    align-self: stretch;
    gap: 4px;
  }
  button {
    position: relative;
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 0 12px;
    background: none;
    border: none;
    border-radius: 0;
    font-weight: 600;
    color: var(--text-dim);
  }
  button::after {
    content: "";
    position: absolute;
    left: 8px;
    right: 8px;
    bottom: -1px;
    height: 2px;
    border-radius: 2px 2px 0 0;
    background: transparent;
    transition: background 0.12s;
  }
  button:hover {
    color: var(--text);
  }
  button:hover::after {
    background: var(--border-hover);
  }
  button.active {
    color: var(--text);
  }
  button.active::after {
    background: var(--accent);
  }
  button:focus-visible {
    outline: none;
    color: var(--text);
    background: var(--accent-soft);
  }
  .count {
    min-width: 18px;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 11px;
    line-height: 17px;
    text-align: center;
    font-weight: 600;
    background: var(--bg-3);
    border: 1px solid var(--border);
    color: var(--text-dim);
  }
  button.active .count {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
  }
</style>
