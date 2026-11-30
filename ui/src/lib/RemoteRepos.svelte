<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onMount, untrack } from "svelte";
  import { api, entryOf, errorText, type Account } from "./api";
  import { ago, canBrowse, cloneApi, type RemoteRepo } from "./cloneApi";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { onSettingsChanged, settingsApi } from "./settingsApi";

  let { query = "" }: { query?: string } = $props();

  let accounts = $state<Account[]>([]);
  let loaded = $state(false);
  let selected = $state<string | null>(null);
  let repos = $state<Record<string, RemoteRepo[]>>({});
  let errors = $state<Record<string, string>>({});
  let loading = $state<string | null>(null);

  const browsable = $derived(accounts.filter(canBrowse));
  const account = $derived(browsable.find((a) => a.id === selected) ?? null);
  const list = $derived(selected ? repos[selected] : undefined);
  const shown = $derived.by(() => {
    const q = query.trim().toLowerCase();
    if (!list || !q) return list ?? [];
    return list.filter((r) => [r.fullName, r.description].some((s) => s.toLowerCase().includes(q)));
  });

  onMount(() => {
    loadAccounts();
    const un = onSettingsChanged(() => loadAccounts());
    return () => un.then((f) => f());
  });

  async function loadAccounts() {
    try {
      const [all, d] = await Promise.all([api.listAccounts(), settingsApi.defaults()]);
      accounts = all;
      const ok = all.filter(canBrowse);
      if (!ok.some((a) => a.id === selected)) {
        selected = (ok.find((a) => a.id === d.defaultAccountId) ?? ok[0])?.id ?? null;
      }
    } catch (e) {
      errors = { ...errors, "": errorText(e) };
    } finally {
      loaded = true;
    }
  }

  // Requests in flight, per account; not reactive on purpose.
  const pending = new Set<string>();

  $effect(() => {
    const id = selected;
    if (!id || repos[id] || errors[id]) return;
    // `load` reads and writes `errors`/`loading` synchronously; untracked, or
    // those writes would re-run this effect and fire request after request
    // (which GitHub answers with a 403 "secondary rate limit").
    untrack(() => load(id));
  });

  async function load(id: string) {
    if (pending.has(id)) return;
    pending.add(id);
    loading = id;
    const { [id]: _, ...rest } = errors;
    errors = rest;
    try {
      repos = { ...repos, [id]: await cloneApi.accountRepos(id) };
    } catch (e) {
      errors = { ...errors, [id]: errorText(e) };
    } finally {
      pending.delete(id);
      if (loading === id) loading = null;
    }
  }

  function clone(r: RemoteRepo) {
    cloneApi.openWindow({ url: r.cloneUrl, accountId: selected }).catch((e) => {
      errors = { ...errors, [selected ?? ""]: errorText(e) };
    });
  }
</script>

{#if !loaded}
  <p class="dim pad">…</p>
{:else if !browsable.length}
  <div class="empty">
    <h2>No connected git account</h2>
    <p class="dim">
      {accounts.length
        ? "None of your accounts has a token stored, so werk. cannot list their repositories."
        : "Connect a GitHub, GitLab, Gitea or Bitbucket account to clone its repositories from here."}
    </p>
    <button class="primary" onclick={() => settingsApi.openSettings("accounts")}>Git accounts…</button>
  </div>
{:else}
  <div class="accounts">
    {#each browsable as a (a.id)}
      <button class="acct" class:active={a.id === selected} onclick={() => (selected = a.id)} title="{a.username} @ {a.host}">
        <ProviderIcon name={entryOf(a).icons[0]} size={14} />
        {a.label}
        {#if repos[a.id]}<span class="dim">{repos[a.id].length}</span>{/if}
      </button>
    {/each}
    <span class="spacer"></span>
    {#if selected}
      <button class="ghost" title="Reload" disabled={loading === selected} onclick={() => selected && load(selected)}>⟳</button>
    {/if}
  </div>

  {#if selected && errors[selected]}
    <div class="error">{errors[selected]}</div>
  {:else if loading === selected && !list}
    <p class="dim pad">Loading repositories of {account?.label}…</p>
  {:else if list}
    <div class="list">
      <div class="row head dim" aria-hidden="true">
        <span>Repository</span>
        <span>Description</span>
        <span>Visibility</span>
        <span>Updated</span>
        <span></span>
      </div>
      {#each shown as r (r.fullName)}
        <div
          class="row item"
          role="button"
          tabindex="0"
          title={r.cloneUrl}
          onclick={() => clone(r)}
          onkeydown={(e) => e.key === "Enter" && clone(r)}
        >
          <div class="namecol">
            <div class="name">{r.name}</div>
            <div class="sub dim">{r.fullName}</div>
          </div>
          <div class="cell dim" title={r.description}>{r.description || "—"}</div>
          <div class="cell dim">{r.private ? "Private" : "Public"}</div>
          <div class="cell dim">{ago(r.updatedAt)}</div>
          <div class="cell actions">
            {#if r.webUrl}
              <button
                class="ghost web"
                title="Open on the web"
                onclick={(e) => {
                  e.stopPropagation();
                  openUrl(r.webUrl);
                }}>↗</button
              >
            {/if}
            <button class="pill">Clone…</button>
          </div>
        </div>
      {:else}
        <p class="dim pad">{query ? `No repository matches "${query}".` : "This account has no repositories."}</p>
      {/each}
    </div>
  {/if}
{/if}
{#if errors[""]}<div class="error">{errors[""]}</div>{/if}

<style>
  .accounts {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 14px 24px 10px;
    flex-wrap: wrap;
  }
  .acct {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 3px 10px;
    font-size: 12px;
    background: transparent;
    border-color: transparent;
    color: var(--text-dim);
  }
  .acct:hover {
    color: var(--text);
  }
  .acct.active {
    color: var(--text);
    border-color: var(--border);
    background: var(--bg-2);
  }
  .spacer {
    flex: 1;
  }
  .list {
    border-top: 1px solid var(--border);
  }
  .row {
    display: grid;
    grid-template-columns: minmax(0, 1.6fr) minmax(0, 2fr) 80px 110px 120px;
    gap: 16px;
    align-items: center;
    padding: 6px 24px;
  }
  .row.head {
    position: sticky;
    top: 0;
    z-index: 2;
    padding-top: 5px;
    padding-bottom: 5px;
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    background: var(--bg);
    border-bottom: 1px solid var(--border);
  }
  .item {
    cursor: pointer;
    border-bottom: 1px solid color-mix(in srgb, var(--border) 50%, transparent);
  }
  .item:hover,
  .item:focus-visible {
    background: var(--accent-soft);
    outline: none;
  }
  .item:focus-visible {
    box-shadow: inset 2px 0 0 var(--accent);
  }
  .namecol {
    min-width: 0;
  }
  .name {
    font-weight: 600;
    font-size: 13.5px;
    color: #fff;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .cell {
    min-width: 0;
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 6px;
    opacity: 0;
  }
  .item:hover .actions,
  .item:focus-within .actions {
    opacity: 1;
  }
  .web {
    padding: 0 6px;
  }
  .pill {
    font-size: 11px;
    padding: 1px 10px;
    border-radius: 10px;
  }
  .pad {
    padding: 14px 24px;
    margin: 0;
  }
  .empty {
    max-width: 440px;
    margin: 10vh auto 0;
    text-align: center;
  }
  .empty h2 {
    margin: 0;
    font-size: 15px;
  }
  .empty p {
    margin: 8px 0 20px;
  }
  .error {
    margin: 16px 24px;
    padding: 8px 10px;
    border: 1px solid var(--deleted);
    border-radius: 6px;
    color: #ffb4b0;
    white-space: pre-wrap;
  }
</style>
