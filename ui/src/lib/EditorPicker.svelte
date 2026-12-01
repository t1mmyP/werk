<script lang="ts">
  import { onMount } from "svelte";
  import { editorIcons, type EditorInfo } from "./api";
  import Icon from "./Icon.svelte";

  let {
    editors,
    // No fallback: Svelte forbids `bind:value={undefined}` against one, and a
    // missing setting arrives as undefined. Both mean "the default entry".
    value = $bindable(),
    defaultLabel,
    defaultEditor = null,
  }: {
    editors: EditorInfo[];
    /** Chosen editor id; null = the default entry. */
    value: string | null | undefined;
    /** Text of the first entry (null value), e.g. "Automatic" or "Use default". */
    defaultLabel: string;
    /** Editor the default entry resolves to, shown as its icon and name. */
    defaultEditor?: EditorInfo | null;
  } = $props();

  // Icons arrive after the names (reading them from the programs is slower).
  let icons = $state<Record<string, string>>({});
  onMount(() => {
    editorIcons().then((i) => (icons = i));
  });

  const name = `editor-${Math.random().toString(36).slice(2)}`;
  const missing = $derived(!!value && !editors.some((e) => e.id === value));
</script>

{#snippet icon(e: EditorInfo | null | undefined)}
  {#if e && icons[e.id]}<img src={icons[e.id]} alt="" />{:else}<span class="generic"><Icon name="code" size={14} /></span>{/if}
{/snippet}

<div class="picker" role="radiogroup">
  <label class:checked={!value}>
    <input type="radio" {name} checked={!value} onchange={() => (value = null)} />
    {@render icon(defaultEditor)}
    <span class="text">{defaultLabel}{#if defaultEditor}<span class="dim"> · {defaultEditor.name}</span>{/if}</span>
  </label>
  {#each editors as e (e.id)}
    <label class:checked={value === e.id} title={e.path}>
      <input type="radio" {name} checked={value === e.id} onchange={() => (value = e.id)} />
      {@render icon(e)}
      <span class="text">{e.name}</span>
    </label>
  {/each}
  {#if missing}
    <label class="checked">
      <input type="radio" {name} checked />
      {@render icon(null)}
      <span class="text">{value} <span class="dim">(not installed)</span></span>
    </label>
  {/if}
</div>

<style>
  .picker {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(190px, 1fr));
    gap: 4px;
  }
  label {
    display: flex !important;
    flex-direction: row !important;
    align-items: center;
    gap: 8px !important;
    margin: 0 !important;
    padding: 6px 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    cursor: pointer;
    color: var(--text) !important;
    font-size: 12px;
  }
  label.checked {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  input {
    display: none;
  }
  img,
  .generic {
    width: 18px;
    height: 18px;
    flex: none;
  }
  .generic {
    display: grid;
    place-items: center;
    color: var(--text-dim);
  }
  .text {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
