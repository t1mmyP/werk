<script lang="ts">
  import { errorText, relativeTime, type RepoInfo } from "../api";
  import { assetsApi, kindLabel, type AssetList, type AssetSummary } from "../assetsApi";
  import Icon from "../Icon.svelte";
  import AssetEditDialog from "./AssetEditDialog.svelte";
  import PublisherBadge from "./PublisherBadge.svelte";
  import { loadPublisherContext } from "./publisher.svelte";

  // All assets of the project as a table, one page per category (character,
  // prop, …). Opening an asset shows it in its own window.
  let {
    info,
    reload = 0,
    onChanged,
  }: {
    info: RepoInfo;
    /** Bumped by the app when the repository changed (refresh, test ended, …). */
    reload?: number;
    /** Called after anything that changed the repository (commits, working copy). */
    onChanged: () => void;
  } = $props();

  const ALL = "*";

  let list = $state<AssetList | null>(null);
  let loading = $state(true);
  let listError = $state<string | null>(null);
  let page = $state(ALL);
  let search = $state("");
  let selected = $state<string | null>(null);
  let thumbs = $state<Record<string, string | null>>({});
  /** What each thumbnail was loaded for (see load). */
  const thumbKeys = new Map<string, string>();
  let syncing = $state(false);
  let message = $state<{ text: string; tone: "ok" | "warn" } | null>(null);
  let creating = $state(false);
  let sort = $state<{ key: "name" | "kind" | "version" | "updated" | "publisher"; desc: boolean }>({ key: "name", desc: false });

  const test = $derived(list?.test ?? null);

  /** Pages: everything, the standard kinds, then any other kind a manifest uses. */
  const pages = $derived.by(() => {
    const assets = list?.assets ?? [];
    const kinds = [...(list?.kinds ?? [])];
    for (const a of assets) if (!kinds.includes(a.kind)) kinds.push(a.kind);
    return [
      { id: ALL, label: "All", count: assets.length },
      ...kinds.map((k) => ({ id: k, label: kindLabel(k), count: assets.filter((a) => a.kind === k).length })),
    ];
  });

  const rows = $derived.by(() => {
    const q = search.trim().toLowerCase();
    const shown = (list?.assets ?? []).filter(
      (a) =>
        (page === ALL || a.kind === page) &&
        (!q || a.name.toLowerCase().includes(q) || (a.description ?? "").toLowerCase().includes(q)),
    );
    const dir = sort.desc ? -1 : 1;
    const key = (a: AssetSummary): string | number => {
      switch (sort.key) {
        case "name":
          return a.name.toLowerCase();
        case "kind":
          return kindLabel(a.kind).toLowerCase();
        case "version":
          return a.latest?.number ?? 0;
        case "updated":
          return a.latest?.time ?? 0;
        case "publisher":
          return a.latest?.author.toLowerCase() ?? "";
      }
    };
    return shown.sort((a, b) => {
      const x = key(a);
      const y = key(b);
      return (x < y ? -1 : x > y ? 1 : a.name.localeCompare(b.name)) * dir;
    });
  });

  let lastPath = "";
  $effect(() => {
    void reload;
    const path = info.path;
    if (path !== lastPath) {
      lastPath = path;
      list = null;
      selected = null;
      thumbs = {};
      thumbKeys.clear();
      loadPublisherContext();
      page = ALL;
      loading = true;
      load().then(() => backgroundSync());
    } else {
      load();
    }
  });

  async function load() {
    try {
      const l = await assetsApi.list();
      list = l;
      listError = null;
      // Again when the picture, the files or their state changed.
      for (const a of l.assets) {
        const key = JSON.stringify([a.thumbnail, a.members, a.latest?.commit, a.dirty]);
        if (thumbKeys.get(a.id) !== key) {
          thumbKeys.set(a.id, key);
          loadThumb(a.id);
        }
      }
    } catch (e) {
      listError = errorText(e);
    } finally {
      loading = false;
    }
  }

  async function loadThumb(id: string) {
    if (!(id in thumbs)) thumbs[id] = null;
    thumbs[id] = await assetsApi.thumbnail(id).catch(() => null);
  }

  /** Fetches versions others published (quietly; offline is fine). */
  async function backgroundSync() {
    if (!list?.hasRemote) return;
    const r = await assetsApi.sync(false).catch(() => null);
    if (r && (r.fetched || r.renumbered.length)) await load();
  }

  const pad = (n: number) => String(n).padStart(3, "0");

  async function syncNow() {
    syncing = true;
    message = null;
    try {
      const r = await assetsApi.sync(true);
      const parts = [];
      if (r.fetched) parts.push(`${r.fetched} new from the team`);
      if (r.pushed) parts.push(`${r.pushed} uploaded`);
      for (const [, from, to] of r.renumbered) parts.push(`your v${pad(from)} is now v${pad(to)}`);
      message = { text: parts.length ? `Versions synced: ${parts.join(", ")}.` : "All versions are up to date.", tone: "ok" };
      await load();
    } catch (e) {
      message = { text: errorText(e), tone: "warn" };
    } finally {
      syncing = false;
    }
  }

  function open(a: AssetSummary) {
    selected = a.id;
    assetsApi.openWindow(a.id, a.name).catch((e) => (message = { text: errorText(e), tone: "warn" }));
  }

  function sortBy(key: typeof sort.key) {
    sort = sort.key === key ? { key, desc: !sort.desc } : { key, desc: key === "updated" || key === "version" };
  }

  /** Arrow keys move the selection, Enter opens. */
  function onKey(e: KeyboardEvent) {
    if (!rows.length || (e.target as HTMLElement).tagName === "INPUT") return;
    const i = rows.findIndex((r) => r.id === selected);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      const next = e.key === "ArrowDown" ? Math.min(rows.length - 1, i + 1) : Math.max(0, i - 1);
      selected = rows[next].id;
      document.getElementById(`asset-row-${selected}`)?.scrollIntoView({ block: "nearest" });
    } else if (e.key === "Enter" && i >= 0) {
      e.preventDefault();
      open(rows[i]);
    }
  }

  function status(a: AssetSummary): { label: string; tone: "dim" | "mod" | "new" | "ok" } {
    if (test?.assetId === a.id) return { label: `Testing ${test.label}`, tone: "mod" };
    if (!a.latest) return { label: "No version yet", tone: "new" };
    if (a.dirty.length) return { label: `${a.dirty.length} unsaved`, tone: "mod" };
    if (a.changedSinceLatest) return { label: `Changed since ${a.latest.label}`, tone: "mod" };
    return { label: "Up to date", tone: "ok" };
  }
</script>

<div class="assets">
  {#if loading && !list}
    <div class="center"><span class="spin"><Icon name="fetch" size={18} /></span></div>
  {:else if listError}
    <div class="center"><p class="err">{listError}</p></div>
  {:else if list}
    <div class="pages" role="tablist">
      {#each pages as p (p.id)}
        <button role="tab" class:active={page === p.id} class:unused={!p.count} aria-selected={page === p.id} onclick={() => (page = p.id)}>
          {p.label}
          <span class="count">{p.count}</span>
        </button>
      {/each}
    </div>

    <div class="toolbar">
      <label class="search">
        <Icon name="search" size={13} />
        <input bind:value={search} placeholder="Filter assets" spellcheck="false" />
      </label>
      {#if message}
        <span class="message {message.tone}">
          {message.text}
          <button class="tiny" aria-label="Dismiss" onclick={() => (message = null)}><Icon name="x" size={11} /></button>
        </span>
      {/if}
      <span class="spacer"></span>
      {#if list.hasRemote}
        <button class="with-icon" title="Download versions the team published and upload yours" disabled={syncing} onclick={syncNow}>
          <span class="ico" class:spin={syncing}><Icon name="fetch" size={14} /></span> Sync versions
        </button>
      {/if}
      <button class="primary with-icon" onclick={() => (creating = true)}><Icon name="plus" size={14} /> New asset</button>
    </div>

    {#if list.assets.length === 0}
      <div class="center">
        <div class="empty">
          <Icon name="layers" size={28} />
          <p>No assets yet</p>
          <p>
            An asset groups the files of one thing, a character, a prop, a material, across Unreal, Unity and source
            files. Publish versions of it and bring any of them back later.
          </p>
        </div>
      </div>
    {:else}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="table-wrap" tabindex="0" role="grid" onkeydown={onKey}>
        <table>
          <thead>
            <tr>
              <th class="pic"></th>
              {@render head("name", "Name")}
              {#if page === ALL}{@render head("kind", "Type")}{/if}
              {@render head("version", "Version")}
              <th>Status</th>
              {@render head("publisher", "Published by")}
              {@render head("updated", "Last published")}
              <th class="act"></th>
            </tr>
          </thead>
          <tbody>
            {#each rows as a (a.id)}
              {@const s = status(a)}
              <tr
                id="asset-row-{a.id}"
                class:selected={selected === a.id}
                onclick={() => (selected = a.id)}
                ondblclick={() => open(a)}
              >
                <td class="pic">
                  <span class="thumb">
                    {#if thumbs[a.id]}<img src={thumbs[a.id]} alt="" />{:else}<Icon name="layers" size={14} />{/if}
                  </span>
                </td>
                <td class="name">
                  <span class="n">{a.name}</span>
                  {#if a.description}<span class="d">{a.description}</span>{/if}
                </td>
                {#if page === ALL}<td class="dim">{kindLabel(a.kind)}</td>{/if}
                <td class="mono">
                  {a.latest?.label ?? "–"}
                  {#if a.versionCount > 1}<span class="dim"> / {a.versionCount}</span>{/if}
                </td>
                <td><span class="st {s.tone}">{s.label}</span></td>
                <td class="publisher">
                  {#if a.latest}<PublisherBadge name={a.latest.author} email={a.latest.email} />{:else}<span class="dim">–</span>{/if}
                </td>
                <td class="dim">
                  {#if a.latest}<span title={new Date(a.latest.time * 1000).toLocaleString()}>{relativeTime(a.latest.time)}</span>{:else}–{/if}
                </td>
                <td class="act">
                  <button class="open" title="Open {a.name} in its own window" onclick={(e) => (e.stopPropagation(), open(a))}>
                    Open <Icon name="external" size={12} />
                  </button>
                </td>
              </tr>
            {:else}
              <tr class="none">
                <td colspan="8">
                  {search.trim() ? "No asset matches the filter." : `No ${page === ALL ? "" : kindLabel(page).toLowerCase() + " "}assets yet.`}
                </td>
              </tr>
            {/each}
          </tbody>
        </table>
      </div>
    {/if}
    {#each list.broken as [path, error] (path)}
      <p class="broken" title={error}><Icon name="alert" size={13} /> {path} cannot be read: {error}</p>
    {/each}
  {/if}
</div>

{#snippet head(key: typeof sort.key, label: string)}
  <th>
    <button class="sort" class:on={sort.key === key} onclick={() => sortBy(key)}>
      {label}
      {#if sort.key === key}<span class="arrow" class:desc={sort.desc}><Icon name="chevron" size={11} /></span>{/if}
    </button>
  </th>
{/snippet}

{#if creating && list}
  <AssetEditDialog
    kinds={list.kinds}
    defaultKind={page === ALL ? undefined : page}
    onClose={() => (creating = false)}
    onSaved={(a) => {
      creating = false;
      selected = a.id;
      message = { text: `Created ${a.name}.`, tone: "ok" };
      onChanged();
      open(a);
    }}
  />
{/if}

<style>
  .assets {
    height: 100%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .center {
    flex: 1;
    display: grid;
    place-items: center;
    padding: 24px;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    color: var(--text-dim);
    text-align: center;
    max-width: 420px;
  }
  .empty p {
    margin: 4px 0 0;
  }
  .empty p:first-of-type {
    color: var(--text);
  }
  .err {
    color: #ffb4b0;
    white-space: pre-wrap;
  }
  .dim {
    color: var(--text-dim);
  }
  .mono {
    font-family: var(--mono);
    font-size: 12px;
  }
  .spin {
    display: inline-grid;
    animation: spin 0.9s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
  button.tiny {
    padding: 2px 4px;
    display: inline-grid;
    place-items: center;
    color: inherit;
    border: none;
    background: none;
  }
  .with-icon {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .ico {
    display: inline-grid;
  }

  /* ---- category pages ---- */
  .pages {
    display: flex;
    gap: 2px;
    padding: 0 16px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-2);
    overflow-x: auto;
    flex: none;
  }
  .pages button {
    position: relative;
    flex: none;
    display: flex;
    flex-wrap: nowrap;
    align-items: center;
    gap: 6px;
    padding: 10px 12px;
    border: none;
    border-radius: 0;
    background: none;
    color: var(--text-dim);
    font-weight: 600;
    white-space: nowrap;
  }
  .pages button::after {
    content: "";
    position: absolute;
    left: 8px;
    right: 8px;
    bottom: -1px;
    height: 2px;
    border-radius: 2px 2px 0 0;
  }
  .pages button:hover,
  .pages button.active {
    color: var(--text);
  }
  .pages button.active::after {
    background: var(--accent);
  }
  .pages button.unused:not(.active) {
    opacity: 0.55;
  }
  .count {
    min-width: 18px;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 11px;
    line-height: 17px;
    text-align: center;
    background: var(--bg-3);
    border: 1px solid var(--border);
  }

  /* ---- toolbar ---- */
  .toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 16px;
    flex: none;
  }
  .search {
    width: 260px;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--bg);
    color: var(--text-dim);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    padding: 5px 0;
  }
  .spacer {
    flex: 1;
  }
  .message {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 12px;
    color: var(--text-dim);
    min-width: 0;
  }
  .message.warn {
    color: var(--modified);
  }

  /* ---- table ---- */
  .table-wrap {
    flex: 1;
    min-height: 0;
    overflow: auto;
    margin: 0 16px 16px;
    border: 1px solid var(--border);
    border-radius: 8px;
    outline: none;
  }
  .table-wrap:focus-visible {
    border-color: var(--border-hover);
  }
  table {
    width: 100%;
    border-collapse: collapse;
    font-size: 13px;
  }
  thead th {
    position: sticky;
    top: 0;
    z-index: 1;
    background: var(--bg-2);
    border-bottom: 1px solid var(--border);
    text-align: left;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-dim);
    font-weight: 600;
    padding: 0 10px;
    height: 32px;
    white-space: nowrap;
  }
  .sort {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    font: inherit;
    text-transform: inherit;
    letter-spacing: inherit;
  }
  .sort:hover,
  .sort.on {
    color: var(--text);
  }
  .arrow {
    display: inline-grid;
    transform: rotate(180deg);
  }
  .arrow.desc {
    transform: none;
  }
  tbody tr + tr td {
    border-top: 1px solid var(--border);
  }
  tbody tr:hover {
    background: var(--accent-soft);
  }
  tbody tr.selected {
    background: var(--selection);
  }
  td {
    padding: 6px 10px;
    vertical-align: middle;
    white-space: nowrap;
  }
  .pic {
    width: 44px;
    padding-right: 0;
  }
  .thumb {
    width: 34px;
    height: 34px;
    display: grid;
    place-items: center;
    border-radius: 6px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    color: var(--text-dim);
    overflow: hidden;
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  td.publisher {
    max-width: 200px;
  }
  td.name {
    width: 36%;
    max-width: 0;
  }
  .name .n {
    display: block;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .name .d {
    display: block;
    font-size: 12px;
    color: var(--text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .st {
    font-size: 12px;
  }
  .st.mod {
    color: var(--modified);
  }
  .st.new {
    color: var(--unpushed);
  }
  .st.ok {
    color: var(--added);
  }
  .act {
    width: 1%;
    text-align: right;
  }
  .open {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    padding: 3px 9px;
    opacity: 0;
  }
  tr:hover .open,
  tr.selected .open {
    opacity: 1;
  }
  .none td {
    padding: 18px 14px;
    color: var(--text-dim);
  }
  .broken {
    margin: 0 16px 8px;
    color: #ffb4b0;
    font-size: 12px;
    display: flex;
    gap: 6px;
    align-items: center;
  }
</style>
