<script lang="ts">
  import {
    api,
    errorText,
    NEW_RELEASE,
    relativeTime,
    type AccessView,
    type Release,
    type RepoInfo,
    type TrackerItem,
    type TrackerKind,
  } from "./api";
  import Icon from "./Icon.svelte";
  import { listTracker } from "./trackerStore.svelte";

  // Open pull requests and issues on the home page; a click opens the item in
  // its own tab. Shares the host/account resolution with "People with access".
  let {
    info,
    access,
    onOpen,
    onOpenRelease,
    onManageAccounts,
  }: {
    info: RepoInfo;
    /** null while the home page is still asking the host. */
    access: AccessView | null;
    onOpen: (kind: TrackerKind, number: number | null) => void;
    onOpenRelease: (id: string | null) => void;
    onManageAccounts: () => void;
  } = $props();

  const SHOWN = 6;

  type Tab = TrackerKind | "release";
  let tab = $state<Tab>("pull");
  let lists = $state<Record<TrackerKind, TrackerItem[] | null>>({ pull: null, issue: null });
  let releases = $state<Release[] | null>(null);
  let errors = $state<Record<Tab, string | null>>({ pull: null, issue: null, release: null });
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
    errors = { pull: null, issue: null, release: null };
    const one = (kind: TrackerKind) =>
      listTracker(info.path, kind, "open").then(
        (items) => (lists[kind] = items),
        (e) => ((lists[kind] = null), (errors[kind] = errorText(e))),
      );
    const rel = api.releaseList().then(
      (r) => (releases = r),
      (e) => ((releases = null), (errors.release = errorText(e))),
    );
    await Promise.all([one("pull"), one("issue"), rel]);
    loading = false;
  }

  function secs(iso: string): number {
    const t = Date.parse(iso);
    return Number.isNaN(t) ? 0 : t / 1000;
  }

  const items = $derived(tab === "release" ? null : lists[tab]);
  const noun = $derived(tab === "pull" ? "pull requests" : tab === "issue" ? "issues" : "releases");
  const count = (k: Tab) => (k === "release" ? null : (lists[k]?.length ?? null));
  /** The tracker kind of the pull request / issue tabs. */
  const kind = $derived<TrackerKind>(tab === "issue" ? "issue" : "pull");
  const loaded = $derived(tab === "release" ? releases : items);
</script>

<section class="card">
  <div class="head">
    <div class="tabs" role="tablist">
      {#each [["pull", "PRs", "pr", "Pull requests"], ["issue", "Issues", "issue", "Issues"], ["release", "Releases", "release", "Releases"]] as const as [id, label, icon, full] (id)}
        <button role="tab" aria-selected={tab === id} class:active={tab === id} title={full} onclick={() => (tab = id)}>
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
  {:else if !loaded}
    <p class="dim pad">Loading…</p>
  {:else if tab === "release"}
    <ul>
      {#each (releases ?? []).slice(0, SHOWN) as r (r.id)}
        <li>
          <button class="row" onclick={() => onOpenRelease(r.id)} title={r.name}>
            <span class="ico" class:draft={r.draft || !r.latest} class:pre={r.prerelease}><Icon name="release" size={14} /></span>
            <span class="main">
              <span class="title">{r.name}</span>
              <span class="meta dim">
                <span class="mono">{r.tag}</span> · {r.draft ? "draft" : relativeTime(secs(r.publishedAt ?? r.createdAt))}
                {#if r.latest}<span class="tag latest">Latest</span>{/if}
                {#if r.prerelease}<span class="tag pre">Pre-release</span>{/if}
                {#if r.draft}<span class="tag">Draft</span>{/if}
              </span>
            </span>
          </button>
        </li>
      {:else}
        <li class="none dim">No releases yet.</li>
      {/each}
    </ul>
    <div class="foot">
      <button class="link" onclick={() => onOpenRelease(null)}>
        {(releases?.length ?? 0) > SHOWN ? `All ${releases!.length} releases` : "Open Releases"} →
      </button>
      <span class="spacer"></span>
      <button class="ghost new" onclick={() => onOpenRelease(NEW_RELEASE)}><Icon name="plus" size={12} /> New</button>
    </div>
  {:else if items}
    <ul>
      {#each items.slice(0, SHOWN) as it (it.number)}
        <li>
          <button class="row" onclick={() => onOpen(kind, it.number)} title={it.title}>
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
      <button class="link" onclick={() => onOpen(kind, null)}>
        {items.length > SHOWN ? `All ${items.length >= 50 ? "50+" : items.length} open ${noun}` : `Open ${noun === "issues" ? "Issues" : "Pull requests"}`} →
      </button>
      <span class="spacer"></span>
      <button class="ghost new" onclick={() => onOpen(kind, -1)}><Icon name="plus" size={12} /> New</button>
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
    white-space: nowrap;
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
  .ico.pre {
    color: var(--modified);
  }
  .tag.latest {
    color: var(--added);
    border-color: color-mix(in srgb, var(--added) 55%, transparent);
  }
  .tag.pre {
    color: var(--modified);
    border-color: color-mix(in srgb, var(--modified) 55%, transparent);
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
