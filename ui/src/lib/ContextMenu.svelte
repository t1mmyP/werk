<script lang="ts" module>
  import type { IconName } from "./Icon.svelte";

  export type MenuItem =
    | {
        label: string;
        icon?: IconName;
        /** Shown dimmed on the right, e.g. a shortcut or a count. */
        hint?: string;
        danger?: boolean;
        disabled?: boolean;
        title?: string;
        run: () => unknown;
      }
    | { separator: true }
    | { heading: string };

  /** Where a menu opens and what it shows; `null` = closed. */
  export type MenuState = { x: number; y: number; items: MenuItem[] } | null;

  /** Menu state for a right-click event. */
  export function menuAt(e: MouseEvent, items: MenuItem[]): MenuState {
    e.preventDefault();
    e.stopPropagation();
    return { x: e.clientX, y: e.clientY, items };
  }
</script>

<script lang="ts">
  import { onMount, tick } from "svelte";
  import Icon from "./Icon.svelte";

  let { menu, onClose }: { menu: NonNullable<MenuState>; onClose: () => void } = $props();

  let el = $state<HTMLElement>();
  let pos = $state({ left: 0, top: 0 });

  // Keep the menu inside the window: flip left / up when it would overflow.
  $effect(() => {
    const { x, y } = menu;
    void menu.items;
    pos = { left: x, top: y };
    tick().then(() => {
      if (!el) return;
      const r = el.getBoundingClientRect();
      pos = {
        left: x + r.width > innerWidth - 4 ? Math.max(4, x - r.width) : x,
        top: y + r.height > innerHeight - 4 ? Math.max(4, innerHeight - r.height - 4) : y,
      };
    });
  });

  onMount(() => {
    const onDown = (e: PointerEvent) => {
      if (el && !el.contains(e.target as Node)) onClose();
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopImmediatePropagation();
        onClose();
      }
    };
    window.addEventListener("pointerdown", onDown, true);
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("blur", onClose);
    window.addEventListener("resize", onClose);
    return () => {
      window.removeEventListener("pointerdown", onDown, true);
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("blur", onClose);
      window.removeEventListener("resize", onClose);
    };
  });

  function pick(run: () => unknown) {
    onClose();
    run();
  }
</script>

<div
  class="menu"
  role="menu"
  tabindex="-1"
  bind:this={el}
  style:left="{pos.left}px"
  style:top="{pos.top}px"
  oncontextmenu={(e) => e.preventDefault()}
>
  {#each menu.items as item, i (i)}
    {#if "separator" in item}
      <div class="sep" role="separator"></div>
    {:else if "heading" in item}
      <div class="heading">{item.heading}</div>
    {:else}
      <button
        class="item"
        class:danger={item.danger}
        role="menuitem"
        disabled={item.disabled}
        title={item.title}
        onclick={() => pick(item.run)}
      >
        <span class="ico">{#if item.icon}<Icon name={item.icon} size={13} />{/if}</span>
        <span class="label">{item.label}</span>
        {#if item.hint}<span class="hint">{item.hint}</span>{/if}
      </button>
    {/if}
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 100;
    min-width: 200px;
    max-width: 360px;
    padding: 4px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    border-radius: 7px;
    box-shadow: 0 10px 32px rgba(0, 0, 0, 0.7);
    outline: none;
    user-select: none;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    padding: 5px 8px;
    border: none;
    border-radius: 4px;
    background: transparent;
    text-align: left;
  }
  .item:hover:not(:disabled) {
    background: var(--accent-soft);
  }
  .item.danger {
    color: #ffb4b0;
  }
  .item.danger:hover:not(:disabled) {
    background: rgba(229, 96, 90, 0.16);
  }
  .ico {
    width: 14px;
    flex: none;
    display: grid;
    place-items: center;
    color: var(--text-dim);
  }
  .danger .ico {
    color: inherit;
  }
  .label {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .hint {
    font-size: 11px;
    color: var(--text-dim);
  }
  .sep {
    height: 1px;
    margin: 4px 6px;
    background: var(--border);
  }
  .heading {
    padding: 4px 8px 2px 30px;
    font-size: 10.5px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
