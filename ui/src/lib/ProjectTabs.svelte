<script lang="ts" module>
  export type ProjectTab = { path: string; name: string; icon: string | null };
</script>

<script lang="ts">
  // Open projects as tabs in the title bar. Clicking one switches the project
  // view to it; × (or a middle click) closes it; + goes to the start screen to
  // open another one. Empty space around the tabs still drags the window.
  import Icon from "./Icon.svelte";
  import ProjectIcon from "./ProjectIcon.svelte";

  let {
    tabs,
    active,
    onSelect,
    onClose,
    onNew,
  }: {
    tabs: ProjectTab[];
    /** Path of the shown project; null on the start screen. */
    active: string | null;
    onSelect: (path: string) => void;
    onClose: (path: string) => void;
    /** Optional: the + button (hidden when not set). */
    onNew?: () => void;
  } = $props();

  function onKey(e: KeyboardEvent, i: number) {
    const step = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!step) return;
    e.preventDefault();
    const next = tabs[(i + step + tabs.length) % tabs.length];
    onSelect(next.path);
    const strip = (e.currentTarget as HTMLElement).parentElement?.parentElement;
    requestAnimationFrame(() => strip?.querySelector<HTMLElement>(".tab.active")?.focus());
  }
</script>

<div class="strip" role="tablist" aria-label="Open projects">
  {#each tabs as t, i (t.path)}
    <div class="slot" class:active={t.path === active}>
      <div
        class="tab"
        class:active={t.path === active}
        role="tab"
        tabindex={t.path === active || (active === null && i === 0) ? 0 : -1}
        aria-selected={t.path === active}
        title={t.path}
        onclick={() => onSelect(t.path)}
        onkeydown={(e) => {
          if (e.key === "Enter" || e.key === " ") {
            e.preventDefault();
            onSelect(t.path);
          } else onKey(e, i);
        }}
        onauxclick={(e) => {
          if (e.button === 1) {
            e.preventDefault();
            onClose(t.path);
          }
        }}
      >
        <ProjectIcon src={t.icon} name={t.name} colorKey={t.path} size={16} />
        <span class="name">{t.name}</span>
      </div>
      <button class="close" title="Close project" aria-label={`Close ${t.name}`} onclick={() => onClose(t.path)}>
        <Icon name="x" size={12} />
      </button>
    </div>
  {/each}
  {#if onNew}
    <button class="new" title="Open another project" aria-label="Open another project" onclick={onNew}>
      <Icon name="plus" size={14} />
    </button>
  {/if}
</div>

<style>
  .strip {
    display: flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    overflow-x: auto;
    scrollbar-width: none;
  }
  .strip::-webkit-scrollbar {
    display: none;
  }
  .slot {
    position: relative;
    flex: 0 1 200px;
    min-width: 90px;
    display: flex;
    align-items: center;
    border: 1px solid transparent;
    border-radius: 8px;
    transition: background 0.12s, border-color 0.12s;
  }
  .slot:hover {
    background: var(--bg-2);
  }
  .slot.active {
    background: var(--bg-3);
    border-color: var(--border);
    box-shadow: inset 0 1px 0 rgba(255, 255, 255, 0.05);
  }
  .tab {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    height: 32px;
    padding: 0 28px 0 9px;
    border-radius: 8px;
    font-size: 12px;
    color: var(--text-dim);
    cursor: default;
    outline: none;
  }
  .tab:focus-visible {
    box-shadow: 0 0 0 1px var(--border-hover);
  }
  .slot:hover .tab,
  .tab.active {
    color: var(--text);
  }
  .name {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .close {
    position: absolute;
    right: 5px;
    width: 20px;
    height: 20px;
    display: grid;
    place-items: center;
    padding: 0;
    border: none;
    border-radius: 5px;
    background: transparent;
    color: var(--text-dim);
    opacity: 0;
    transition: opacity 0.12s, background 0.12s;
  }
  .slot:hover .close,
  .slot.active .close,
  .close:focus-visible {
    opacity: 1;
  }
  .close:hover:not(:disabled) {
    background: var(--border);
    color: var(--text);
  }
  .new {
    flex: none;
    width: 28px;
    height: 28px;
    display: grid;
    place-items: center;
    padding: 0;
    border: none;
    border-radius: 7px;
    background: transparent;
    color: var(--text-dim);
  }
  .new:hover:not(:disabled) {
    background: var(--bg-3);
    color: var(--text);
  }
</style>
