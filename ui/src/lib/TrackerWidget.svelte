<script lang="ts">
  import {
    api,
    errorText,
    relativeTime,
    type AccessView,
    type RepoInfo,
    type TrackerItem,
    type TrackerKind,
  } from "./api";
  import Icon from "./Icon.svelte";

  // Open pull requests and issues on the home page; a click opens the item in
  // its own tab. Shares the host/account resolution with "People with access".
  let {
    info,
    access,
    onOpen,
    onManageAccounts,
  }: {
    info: RepoInfo;
    /** null while the home page is still asking the host. */
    access: AccessView | null;
    onOpen: (kind: TrackerKind, number: number | null) => void;
    onManageAccounts: () => void;
  } = $props();

  const SHOWN = 6;

  let tab = $state<TrackerKind>("pull");
  let lists = $state<Record<TrackerKind, TrackerItem[] | null>>({ pull: null, issue: null });
  let errors = $state<Record<TrackerKind, string | null>>({ pull: null, issue: null });
  let loading = $state(false);

  const supported = $derived(
    access?.status === "ok" && ["github", "gitlab", "gitea"].includes(access.account?.provider ?? ""),
  );

  // Load once the host is known, and again for another repository.
  $effect(() => {
    void info.path;
    if (supported) load();
  });

  async function load() {
    loading = true;
    errors = { pull: null, issue: null };
    const one = (kind: TrackerKind) =>
      api.trackerList(kind, "open").then(
        (items) => (lists[kind] = items),
        (e) => ((lists[kind] = null), (errors[kind] = errorText(e))),
      );
    await Promise.all([one("pull"), one("issue")]);
    loading = false;
  }

  function secs(iso: string): number {
    const t = Date.parse(iso);
    return Number.isNaN(t) ? 0 : t / 1000;
  }

  const items = $derived(lists[tab]);
  const noun = $derived(tab === "pull" ? "pull requests" : "issues");
  const count = (k: TrackerKind) => lists[k]?.length ?? null;
</script>

<section class="card">
  <div class="head">
    <div class="tabs" role="tablist">
      {#each [["pull", "Pull requests", "pr"], ["issue", "Issues", "issue"]] as const as [id, label, icon] (id)}
        <button role="tab" aria-selected={tab === id} class:active={tab === id} onclick={() => (tab = id)}>
          <Icon name={icon} size={14} />
          <span>{label}</span>
          {#if count(id) != null}<span class="count">{count(id)! >= 50 ? "50+" : count(id)}</span>{/if}
        </button>
      {/each}
    </div>
    <span class="spacer"></span>
    {#if supported}
      <button class="ghost tiny" title="Reload" aria-label="Reload" disabled={loading} onclick={load}>
        <span class:spin={loading}><Icon name="fetch" size={13} /></span>
      </button>
    {/if}
  </div>

  {#if !access}
    <p class="dim pad">Asking the host…</p>
  {:else if access.status === "noRemote"}
    <p class="dim pad">This project is not on a git host yet.</p>
  {:else if access.status === "noAccount"}
    <div class="pad">
      <p class="dim">Connect a git account for <span class="mono">{access.host}</span> to see {noun}.</p>
      <button onclick={onManageAccounts}>Manage git accounts</button>
    </div>
  {:else if !supported}
    <p class="dim pad">werk. shows {noun} for GitHub, GitLab and Gitea.</p>
  {:else if errors[tab]}
    <p class="err pad">{errors[tab]}</p>
  {:else if !items}
    <p class="dim pad">Loading…</p>
  {:else}
    <ul>
      {#each items.slice(0, SHOWN) as it (it.number)}
        <li>
          <button class="row" onclick={() => onOpen(tab, it.number)} title={it.title}>
            <span class="ico" class:draft={it.draft}><Icon name={tab === "pull" ? "pr" : "issue"} size={14} /></span>
            <span class="main">
              <span class="title">{it.title}</span>
              <span class="meta dim">
                #{it.number}{#if it.author} · {it.author.login}{/if} · {relativeTime(secs(it.updatedAt))}
                {#if it.draft}<span class="tag">Draft</span>{/if}
              </span>
            </span>
            {#if it.comments}
              <span class="comments dim"><Icon name="comment" size={11} />{it.comments}</span>
            {/if}
          </button>
        </li>
      {:else}
        <li class="none dim">No open {noun}.</li>
      {/each}
    </ul>
    <div class="foot">
      <button class="link" onclick={() => onOpen(tab, null)}>
        {items.length > SHOWN ? `All ${items.length >= 50 ? "50+" : items.length} open ${noun}` : `Open ${noun === "issues" ? "Issues" : "Pull requests"}`} →
      </button>
      <span class="spacer"></span>
      <button class="ghost new" onclick={() => onOpen(tab, -1)}><Icon name="plus" size={12} /> New</button>
    </div>
  {/if}
</section>

<style>
  .card {
    border: 1px solid var(--border);
    background: var(--bg-2);
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: stretch;
    padding: 0 8px 0 6px;
    border-bottom: 1px solid var(--border);
    min-height: 40px;
  }
  .tabs {
    display: flex;
    gap: 2px;
  }
  .tabs button {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px;
    border: none;
    border-radius: 0;
    background: none;
    font-weight: 600;
    color: var(--text-dim);
  }
  .tabs button::after {
    content: "";
    position: absolute;
    left: 6px;
    right: 6px;
    bottom: -1px;
    height: 2px;
    background: transparent;
  }
  .tabs button:hover {
    color: var(--text);
  }
  .tabs button.active {
    color: var(--text);
  }
  .tabs button.active::after {
    background: var(--accent);
  }
  .count {
    min-width: 18px;
    padding: 0 5px;
    border-radius: 9px;
    font-size: 10.5px;
    line-height: 16px;
    text-align: center;
    background: var(--bg-3);
    border: 1px solid var(--border);
    color: var(--text-dim);
  }
  .tabs button.active .count {
    background: var(--accent);
    border-color: var(--accent);
    color: var(--accent-fg);
  }
  .spacer {
    flex: 1;
  }
  .tiny {
    align-self: center;
    padding: 3px 5px;
    display: grid;
    place-items: center;
    color: var(--text-dim);
  }
  .tiny:hover:not(:disabled) {
    color: var(--text);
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
  .pad {
    padding: 10px 14px;
    margin: 0;
  }
  .pad p {
    margin: 0 0 8px;
  }
  .err {
    color: #ffb4b0;
    font-size: 12px;
    white-space: pre-wrap;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 4px 0;
  }
  .row {
    width: 100%;
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 6px 12px;
    border: none;
    border-radius: 0;
    background: transparent;
    text-align: left;
  }
  .row:hover {
    background: var(--accent-soft);
  }
  .ico {
    color: var(--added);
    padding-top: 1px;
  }
  .ico.draft {
    color: var(--text-dim);
  }
  .main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .title {
    font-weight: 500;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .meta {
    font-size: 11px;
  }
  .tag {
    margin-left: 4px;
    padding: 0 5px;
    border: 1px solid var(--border);
    border-radius: 8px;
    font-size: 10px;
  }
  .comments {
    display: flex;
    align-items: center;
    gap: 3px;
    font-size: 11px;
    padding-top: 2px;
  }
  .none {
    padding: 8px 14px;
  }
  .foot {
    display: flex;
    align-items: center;
    padding: 6px 10px 8px 14px;
    border-top: 1px solid var(--border);
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    font-size: 12px;
    color: var(--text-dim);
  }
  .link:hover {
    color: var(--text);
  }
  .new {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 2px 8px;
    font-size: 12px;
  }
</style>
