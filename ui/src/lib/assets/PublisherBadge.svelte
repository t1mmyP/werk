<script lang="ts">
  import PersonAvatar from "../PersonAvatar.svelte";
  import ProviderIcon from "../ProviderIcon.svelte";
  import { publisherOf } from "./publisher.svelte";

  // Who published a version: picture with the icon of their git account in the
  // corner, name and (optionally) the username on the host.
  let {
    name,
    email,
    size = 26,
    detail = true,
    sub = null,
  }: { name: string; email: string; size?: number; detail?: boolean; sub?: string | null } = $props();

  const p = $derived(publisherOf(name, email));
  const title = $derived(`${p.name} <${p.email}>${p.handle ? ` · ${p.provider}: ${p.handle}` : ` · ${p.provider}`}`);
</script>

<span class="publisher" {title}>
  <span class="pic" style:width="{size}px" style:height="{size}px">
    <PersonAvatar url={p.avatar} name={p.name} {size} />
    <span class="provider" style:width="{Math.round(size * 0.55)}px" style:height="{Math.round(size * 0.55)}px">
      <ProviderIcon name={p.icon} size={Math.round(size * 0.4)} />
    </span>
  </span>
  {#if detail}
    <span class="who">
      <span class="n">{p.name}</span>
      {#if sub || p.handle}<span class="h">{sub ?? `@${p.handle}`}</span>{/if}
    </span>
  {/if}
</span>

<style>
  .publisher {
    display: inline-flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    vertical-align: middle;
  }
  .pic {
    position: relative;
    flex: none;
  }
  .provider {
    position: absolute;
    right: -4px;
    bottom: -3px;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: var(--bg-2);
    box-shadow: 0 0 0 1.5px var(--bg-2);
    color: var(--text);
  }
  .who {
    display: flex;
    flex-direction: column;
    min-width: 0;
    line-height: 1.25;
  }
  .n {
    font-size: 12px;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .h {
    font-size: 11px;
    color: var(--text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
