<script lang="ts" module>
  export interface Activity {
    /** "Fetch", "Pull", "Push" … */
    label: string;
    state: "running" | "done" | "failed";
    /** Milliseconds since the epoch. */
    started: number;
    ended?: number;
    /** Git's output, or the error message. */
    detail?: string;
  }
</script>

<script lang="ts">
  import { onMount } from "svelte";
  import { entryOf, relativeTime, type Account, type BranchInfo, type RepoInfo } from "./api";
  import Icon from "./Icon.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";

  let {
    info,
    current,
    account,
    activity,
    onAccount,
  }: {
    info: RepoInfo;
    current: BranchInfo | undefined;
    account: Account | null;
    activity: Activity | null;
    onAccount: () => void;
  } = $props();

  // Re-render the relative times every 30 s.
  let now = $state(Date.now());
  onMount(() => {
    const t = setInterval(() => (now = Date.now()), 30_000);
    return () => clearInterval(t);
  });

  const VERB: Record<string, string> = { Fetch: "Fetching", Pull: "Pulling", Push: "Pushing" };

  const synced = $derived.by(() => {
    void now;
    if (!info.remotes.length) return "No remote";
    return info.lastSynced ? `Synced ${relativeTime(info.lastSynced)}` : "Never synced";
  });

  const activityText = $derived.by(() => {
    if (!activity) return "";
    if (activity.state === "running") return `${VERB[activity.label] ?? activity.label}…`;
    return activity.state === "done" ? `${activity.label} finished` : `${activity.label} failed`;
  });

  const activityTitle = $derived.by(() => {
    if (!activity) return "";
    const remote = current?.upstream ?? info.remotes[0] ?? "remote";
    const lines = [`${activityText} (${info.headBranch ?? "detached"} ↔ ${remote})`];
    lines.push(`Started ${new Date(activity.started).toLocaleTimeString()}`);
    if (activity.ended) lines.push(`Took ${((activity.ended - activity.started) / 1000).toFixed(1)} s`);
    const detail = activity.detail?.trim();
    if (detail) lines.push("", detail);
    else if (activity.state === "done") lines.push("", "Everything up to date.");
    return lines.join("\n");
  });

  const syncTitle = $derived(
    info.lastSynced
      ? `Last fetch, pull or push: ${new Date(info.lastSynced * 1000).toLocaleString()}`
      : "No fetch, pull or push recorded yet",
  );
</script>

<footer>
  <span class="item branch" title={current?.upstream ? `Tracks ${current.upstream}` : "No upstream branch"}>
    <Icon name="branch" size={13} />
    <span class="mono">{info.headBranch ?? "detached"}</span>
    {#if current?.ahead}
      <span class="ahead" title="{current.ahead} commit(s) not pushed yet">↑{current.ahead}</span>
    {/if}
    {#if current?.behind}
      <span class="behind" title="{current.behind} commit(s) on the remote to pull">↓{current.behind}</span>
    {/if}
  </span>

  <button class="item account" title="Git account for this project" onclick={onAccount}>
    <ProviderIcon name={account ? entryOf(account).icons[0] : "git"} size={13} />
    {account ? account.label : "System git account"}
  </button>

  <span class="spacer"></span>

  {#if activity}
    <span class="item activity {activity.state}" title={activityTitle}>
      {#if activity.state === "running"}
        <span class="spin"><Icon name="fetch" size={12} /></span>
      {:else}
        <Icon name={activity.state === "done" ? "check" : "alert"} size={12} />
      {/if}
      {activityText}
    </span>
  {/if}

  <span class="item dim" title={syncTitle}>
    <Icon name="history" size={12} />
    {synced}
  </span>
</footer>

<style>
  footer {
    display: flex;
    align-items: center;
    gap: 2px;
    height: 24px;
    flex: none;
    padding: 0 6px;
    border-top: 1px solid var(--border);
    background: var(--bg-2);
    font-size: 11.5px;
    color: var(--text-dim);
    user-select: none;
  }
  .item {
    display: flex;
    align-items: center;
    gap: 5px;
    height: 100%;
    padding: 0 8px;
    white-space: nowrap;
    min-width: 0;
  }
  .branch .mono {
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    max-width: 260px;
  }
  .ahead {
    color: var(--unpushed);
    font-weight: 700;
  }
  .behind {
    color: var(--text);
    font-weight: 700;
  }
  .account {
    border: none;
    border-radius: 0;
    background: none;
    font: inherit;
    color: inherit;
  }
  .account:hover:not(:disabled) {
    background: var(--bg-3);
    color: var(--text);
  }
  .spacer {
    flex: 1;
  }
  .activity {
    cursor: default;
  }
  .activity.running {
    color: var(--text);
  }
  .activity.done {
    color: var(--added);
  }
  .activity.failed {
    color: var(--deleted);
  }
  .spin {
    display: grid;
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
