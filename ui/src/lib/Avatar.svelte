<script lang="ts">
  import { avatarColor, avatarFailed, avatarUrl, initials, markAvatarFailed } from "./avatar";

  let { name, email, size = 20 }: { name: string; email: string; size?: number } = $props();

  const url = $derived(avatarUrl(email, size));
  let broken = $state(false);
  // A new author (rows are reused while scrolling/refreshing) gets a fresh try,
  // unless that picture is already known to be missing.
  $effect.pre(() => {
    broken = !url || avatarFailed(url);
  });
</script>

<span
  class="avatar"
  style:width="{size}px"
  style:height="{size}px"
  style:font-size="{Math.round(size * 0.45)}px"
  style:background={broken ? avatarColor(email.toLowerCase() || name) : undefined}
  title="{name} <{email}>"
>
  {#if url && !broken}
    <img
      src={url}
      alt=""
      loading="lazy"
      referrerpolicy="no-referrer"
      onerror={() => {
        markAvatarFailed(url);
        broken = true;
      }}
    />
  {:else}
    {initials(name, email)}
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
  img {
    width: 100%;
    height: 100%;
    object-fit: cover;
    display: block;
  }
</style>
