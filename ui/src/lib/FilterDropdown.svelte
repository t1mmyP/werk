<script lang="ts" module>
  export interface FilterOption {
    value: string;
    label: string;
    /** Shown dimmed after the label, e.g. a GitLab path. */
    detail?: string | null;
    count?: number;
  }
</script>

<script lang="ts">
  import { onMount, type Snippet } from "svelte";
  import Icon, { type IconName } from "./Icon.svelte";

  // A toolbar button that picks one value of a filter (or "All"). Options can
  // carry their own icon and actions (e.g. rename) through snippets.
  let {
    label,
    icon,
    options,
    value,
    allLabel = "All",
    onChange,
    optionIcon,
    optionActions,
  }: {
    label: string;
    icon: IconName;
    options: FilterOption[];
    value: string | null;
    allLabel?: string;
    onChange: (value: string | null) => void;
    optionIcon?: Snippet<[FilterOption]>;
    optionActions?: Snippet<[FilterOption, () => void]>;
  } = $props();

  let open = $state(false);
  let root = $state<HTMLElement>();
  const selected = $derived(options.find((o) => o.value === value) ?? null);

  onMount(() => {
    const close = (e: MouseEvent) => {
      if (root && !root.contains(e.target as Node)) open = false;
    };
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && (open = false);
    window.addEventListener("click", close);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("click", close);
      window.removeEventListener("keydown", onKey);
    };
  });

  function pick(v: string | null) {
    open = false;
    onChange(v);
  }
</script>

<div class="filter" bind:this={root}>
  <button
    class="trigger"
    class:active={!!selected}
    aria-haspopup="listbox"
    aria-expanded={open}
    title={selected ? `${label}: ${selected.label}` : `Filter by ${label.toLowerCase()}`}
    onclick={() => (open = !open)}
  >
    {#if selected && optionIcon}
      {@render optionIcon(selected)}
    {:else}
      <Icon name={icon} size={13} />
    {/if}
    <span class="text">{selected ? selected.label : label}</span>
    {#if selected}
      <span
        class="clear"
        role="button"
        tabindex="0"
        aria-label="Clear {label.toLowerCase()} filter"
        onclick={(e) => {
          e.stopPropagation();
          pick(null);
        }}
        onkeydown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            e.stopPropagation();
            pick(null);
          }
        }}><Icon name="x" size={11} /></span
      >
    {:else}
      <span class="chev"><Icon name="chevron" size={11} /></span>
    {/if}
  </button>
  {#if open}
    <div class="menu" role="listbox" aria-label={label}>
      <button class="ghost opt" role="option" aria-selected={!selected} onclick={() => pick(null)}>
        <span class="check">{#if !selected}<Icon name="check" size={12} />{/if}</span>
        <span class="lbl">{allLabel}</span>
      </button>
      {#if options.length}<div class="sep"></div>{/if}
      {#each options as o (o.value)}
        <div class="opt-row">
          <button class="ghost opt" role="option" aria-selected={o.value === value} onclick={() => pick(o.value)}>
            <span class="check">{#if o.value === value}<Icon name="check" size={12} />{/if}</span>
            {#if optionIcon}<span class="oico">{@render optionIcon(o)}</span>{/if}
            <span class="lbl">{o.label}</span>
            {#if o.detail}<span class="detail dim">{o.detail}</span>{/if}
            {#if o.count != null}<span class="count dim">{o.count}</span>{/if}
          </button>
          {#if optionActions}
            <span class="acts">{@render optionActions(o, () => (open = false))}</span>
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .filter {
    position: relative;
  }
  .trigger {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 28px;
    max-width: 200px;
    padding: 0 8px 0 10px;
    font-size: 12px;
    border-radius: 6px;
    color: var(--text-dim);
  }
  .trigger.active {
    color: var(--text);
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chev,
  .clear {
    display: grid;
    flex: none;
  }
  .clear {
    padding: 2px;
    border-radius: 4px;
  }
  .clear:hover {
    background: var(--bg-3);
  }
  .menu {
    position: absolute;
    top: 32px;
    left: 0;
    z-index: 20;
    display: flex;
    flex-direction: column;
    min-width: 220px;
    max-width: 340px;
    max-height: 60vh;
    overflow: auto;
    padding: 4px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    border-radius: 6px;
    box-shadow: 0 8px 28px rgba(0, 0, 0, 0.7);
  }
  .sep {
    height: 1px;
    margin: 4px 2px;
    background: var(--border);
    flex: none;
  }
  .opt-row {
    display: flex;
    align-items: center;
    border-radius: 4px;
  }
  .opt-row:hover {
    background: var(--accent-soft);
  }
  .opt {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    text-align: left;
    font-size: 12px;
  }
  .opt:hover {
    background: var(--accent-soft);
  }
  .opt-row .opt:hover {
    background: none;
  }
  .check {
    width: 12px;
    display: grid;
    flex: none;
  }
  .oico {
    display: grid;
    flex: none;
  }
  .lbl {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .detail {
    min-width: 0;
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: 11px;
  }
  .count {
    margin-left: auto;
    padding-left: 8px;
    font-variant-numeric: tabular-nums;
    font-size: 11px;
  }
  .acts {
    display: flex;
    gap: 2px;
    padding-right: 4px;
    opacity: 0;
  }
  .opt-row:hover .acts,
  .opt-row:focus-within .acts {
    opacity: 1;
  }
</style>
