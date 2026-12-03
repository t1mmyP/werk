<script lang="ts">
  import { avatarColor, initials } from "./avatar";

  /** A person's picture, or coloured initials when there is none (or it fails to load). */
  let { url, name, size = 24, ring = false }: { url: string | null | undefined; name: string; size?: number; ring?: boolean } =
    $props();

  let broken = $state(false);
  $effect.pre(() => {
    void url;
    broken = false;
  });
</script>

<span
  class="avatar"
  class:ring
  style:width="{size}px"
  style:height="{size}px"
  style:font-size="{Math.round(size * 0.42)}px"
  style:background={!url || broken ? avatarColor(name.toLowerCase()) : undefined}
>
  {#if url && !broken}
    <img src={url} alt="" loading="lazy" referrerpolicy="no-referrer" onerror={() => (broken = true)} />
  {:else}
    {initials(name)}
  {/if}
</span>

<style>
  .avatar {
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 50%;
    overflow: hidden;
    background: var(--bg-3);
    color: #fff;
    font-weight: 600;
    line-height: 1;
    user-select: none;
  }
  .ring {
    box-shadow: 0 0 0 2px var(--bg-2);
  }
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
</style>
