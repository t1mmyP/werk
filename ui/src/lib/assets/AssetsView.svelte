<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { errorText, relativeTime, type RepoInfo } from "../api";
  import {
    assetsApi,
    kindLabel,
    nextLabel,
    type AssetDetail,
    type AssetList,
    type AssetSummary,
    type AssetVersion,
    type RestoreMode,
  } from "../assetsApi";
  import Icon from "../Icon.svelte";
  import AssetEditDialog from "./AssetEditDialog.svelte";
  import PublishDialog from "./PublishDialog.svelte";
  import RestoreDialog from "./RestoreDialog.svelte";

  let {
    info,
    reload = 0,
    onChanged,
    onOpenCommit,
  }: {
    info: RepoInfo;
    /** Bumped by the app when the repository changed (refresh, test ended, …). */
    reload?: number;
    /** Called after anything that changed the repository (commits, working copy). */
    onChanged: () => void;
    onOpenCommit: (id: string) => void;
  } = $props();

  let list = $state<AssetList | null>(null);
  let loading = $state(true);
  let listError = $state<string | null>(null);
  let selected = $state<string | null>(null);
  let detail = $state<AssetDetail | null>(null);
  let detailError = $state<string | null>(null);
  let search = $state("");
  let thumbs = $state<Record<string, string | null>>({});
  let syncing = $state(false);
  let message = $state<{ text: string; tone: "ok" | "warn" } | null>(null);
  let showFiles = $state(false);

  // dialogs
  let editing = $state<AssetSummary | "new" | null>(null);
  let publishing = $state<AssetSummary | null>(null);
  let restoring = $state<{ version: AssetVersion; mode: RestoreMode } | null>(null);

  const filtered = $derived(
    (list?.assets ?? []).filter((a) => {
      const q = search.trim().toLowerCase();
      return !q || a.name.toLowerCase().includes(q) || a.kind.toLowerCase().includes(q);
    }),
  );
  const test = $derived(list?.test ?? null);

  let lastPath = "";
  $effect(() => {
    void reload;
    const path = info.path;
    if (path !== lastPath) {
      lastPath = path;
      list = null;
      selected = null;
      detail = null;
      thumbs = {};
      loading = true;
      load().then(() => backgroundSync());
    } else {
      load();
    }
  });

  async function load() {
    try {
      const l = await assetsApi.list();
      // A test ended (kept or discarded in the bar): its message is out of date.
      if (list?.test && !l.test && message?.text.startsWith("Testing")) message = null;
      list = l;
      listError = null;
      if (!selected || !l.assets.some((a) => a.id === selected)) selected = l.assets[0]?.id ?? null;
      for (const a of l.assets) if (!(a.id in thumbs)) loadThumb(a.id);
      await loadDetail();
    } catch (e) {
      listError = errorText(e);
    } finally {
      loading = false;
    }
  }

  async function loadThumb(id: string) {
    thumbs[id] = null;
    thumbs[id] = await assetsApi.thumbnail(id).catch(() => null);
  }

  async function loadDetail() {
    const id = selected;
    if (!id) {
      detail = null;
      return;
    }
    try {
      const d = await assetsApi.detail(id);
      if (selected === id) {
        detail = d;
        detailError = null;
      }
    } catch (e) {
      if (selected === id) detailError = errorText(e);
    }
  }

  function select(id: string) {
    if (selected === id) return;
    selected = id;
    detail = null;
    showFiles = false;
    loadDetail();
  }

  /** Fetches versions others published (quietly; offline is fine). */
  async function backgroundSync() {
    if (!list?.hasRemote) return;
    const r = await assetsApi.sync(false).catch(() => null);
    if (r && (r.fetched || r.renumbered.length)) await load();
  }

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

  const pad = (n: number) => String(n).padStart(3, "0");

  /** The app refreshes and bumps `reload`, which reloads this view. */
  function afterChange(text?: string, tone: "ok" | "warn" = "ok") {
    message = text ? { text, tone } : null;
    onChanged();
  }

  async function removeAsset(a: AssetSummary) {
    const ok = await ask(
      `Remove the asset “${a.name}”? Its files and versions stay in the project, only the asset definition is removed (as a commit).`,
      { title: "Remove asset", kind: "warning", okLabel: "Remove" },
    );
    if (!ok) return;
    try {
      await assetsApi.remove(a.id);
      selected = null;
      afterChange(`Removed ${a.name}.`);
    } catch (e) {
      message = { text: errorText(e), tone: "warn" };
    }
  }

  function status(a: AssetSummary): { label: string; tone: "dim" | "mod" | "new" } {
    if (test?.assetId === a.id) return { label: `testing ${test.label}`, tone: "mod" };
    if (!a.latest) return { label: "no version yet", tone: "new" };
    if (a.dirty.length) return { label: "unsaved changes", tone: "mod" };
    if (a.changedSinceLatest) return { label: `changed since ${a.latest.label}`, tone: "mod" };
    return { label: a.latest.label, tone: "dim" };
  }

  /** Version labels per commit id, for the work history. */
  const versionsByCommit = $derived.by(() => {
    const m = new Map<string, string[]>();
    for (const v of detail?.versions ?? []) m.set(v.commit, [...(m.get(v.commit) ?? []), v.label]);
    return m;
  });
</script>

<div class="assets">
  {#if loading && !list}
    <div class="center"><span class="spin"><Icon name="fetch" size={18} /></span></div>
  {:else if listError}
    <div class="center"><p class="err">{listError}</p></div>
  {:else if list && list.assets.length === 0 && !list.broken.length}
    <div class="center">
      <div class="empty">
        <Icon name="layers" size={28} />
        <p>No assets yet</p>
        <p>
          An asset groups the files of one thing, a character, a prop, a material, across Unreal, Unity and source files.
          Publish versions of it and bring any of them back later.
        </p>
        <button class="primary" onclick={() => (editing = "new")}><Icon name="plus" size={14} /> New asset</button>
      </div>
    </div>
  {:else if list}
    <aside class="list-pane">
      <div class="toolbar">
        <label class="search">
          <Icon name="search" size={13} />
          <input bind:value={search} placeholder="Filter assets" spellcheck="false" />
        </label>
        {#if list.hasRemote}
          <button class="tiny" title="Sync versions with the team" disabled={syncing} onclick={syncNow}>
            <span class:spin={syncing}><Icon name="fetch" size={14} /></span>
          </button>
        {/if}
        <button class="new" title="New asset" onclick={() => (editing = "new")}><Icon name="plus" size={14} /> New</button>
      </div>
      <ul class="items">
        {#each filtered as a (a.id)}
          {@const s = status(a)}
          <li>
            <button class="row" class:active={selected === a.id} onclick={() => select(a.id)}>
              <span class="thumb small">
                {#if thumbs[a.id]}<img src={thumbs[a.id]} alt="" />{:else}<Icon name="layers" size={16} />{/if}
              </span>
              <span class="meta">
                <span class="name">{a.name}</span>
                <span class="sub">{kindLabel(a.kind)} · <span class="st {s.tone}">{s.label}</span></span>
              </span>
            </button>
          </li>
        {:else}
          <li class="none dim">No asset matches.</li>
        {/each}
        {#each list.broken as [path, error] (path)}
          <li class="none broken" title={error}><Icon name="alert" size={13} /> {path} cannot be read</li>
        {/each}
      </ul>
    </aside>

    <section class="detail">
      {#if message}
        <div class="message {message.tone}">
          <span>{message.text}</span>
          <button class="tiny" aria-label="Dismiss" onclick={() => (message = null)}><Icon name="x" size={12} /></button>
        </div>
      {/if}

      {#if detailError}
        <p class="err">{detailError}</p>
      {:else if !detail}
        <div class="center"><span class="spin"><Icon name="fetch" size={18} /></span></div>
      {:else}
        {@const a = detail.asset}
        <header class="head">
          <span class="thumb big">
            {#if thumbs[a.id]}<img src={thumbs[a.id]} alt="" />{:else}<Icon name="layers" size={32} />{/if}
          </span>
          <div class="title">
            <h2>{a.name}</h2>
            <div class="sub">
              <span class="chip">{kindLabel(a.kind)}</span>
              <span>{a.versionCount} {a.versionCount === 1 ? "version" : "versions"}</span>
              <span>·</span>
              <button class="link" onclick={() => (showFiles = !showFiles)}>
                {detail.files.count.toLocaleString()} {detail.files.count === 1 ? "file" : "files"}
              </button>
            </div>
            {#if a.description}<p class="desc">{a.description}</p>{/if}
          </div>
          <div class="actions">
            <button title="Edit asset" onclick={() => (editing = a)}><Icon name="edit" size={14} /> Edit</button>
            <button class="tiny" title="Remove asset" onclick={() => removeAsset(a)}><Icon name="trash" size={14} /></button>
            <button
              class="primary"
              disabled={test?.assetId === a.id}
              title={test?.assetId === a.id ? "Keep or discard the running test first" : ""}
              onclick={() => (publishing = a)}
            >
              <Icon name="tag" size={14} /> Publish {nextLabel(a.latest)}
            </button>
          </div>
        </header>

        {#if showFiles}
          <div class="files">
            <div class="patterns">
              {#each a.members as m (m)}<code>{m}</code>{/each}
            </div>
            <ul>
              {#each detail.files.paths as p (p)}
                <li class:dirty={a.dirty.includes(p)} title={p}>{p}</li>
              {/each}
              {#if detail.files.count > detail.files.paths.length}
                <li class="dim">… and {(detail.files.count - detail.files.paths.length).toLocaleString()} more</li>
              {/if}
            </ul>
          </div>
        {/if}

        {#if test?.assetId !== a.id && (a.dirty.length || a.changedSinceLatest)}
          <p class="hint">
            <Icon name="alert" size={13} />
            {#if a.dirty.length}
              {a.dirty.length === 1 ? "1 file has" : `${a.dirty.length} files have`} unsaved changes.
            {/if}
            {#if a.changedSinceLatest && a.latest}
              Committed changes since {a.latest.label}.
            {/if}
            Publish {nextLabel(a.latest)} to mark this state.
          </p>
        {/if}

        <h3>Versions</h3>
        {#if detail.versions.length === 0}
          <p class="dim pad">No version yet. Publish one to be able to come back to this state.</p>
        {:else}
          <ul class="versions">
            {#each detail.versions as v, i (v.number)}
              <li>
                <span class="label">{v.label}</span>
                <span class="vmeta">
                  <span class="note-text">
                    {v.note || "No description"}
                    {#if i === 0}<span class="chip latest">latest</span>{/if}
                    {#if test?.assetId === a.id && test.number === v.number}<span class="chip testing">testing</span>{/if}
                  </span>
                  <span class="sub">
                    {v.author} · {relativeTime(v.time)} ·
                    <button class="link mono" title="Show commit in History" onclick={() => onOpenCommit(v.commit)}>{v.shortCommit}</button>
                    {#if v.assetName && v.assetName !== a.name}· was “{v.assetName}”{/if}
                    {#if v.published === false}
                      · <span class="local" title="Only on this computer; sync to upload">not uploaded</span>
                    {/if}
                  </span>
                </span>
                <span class="vactions">
                  <button disabled={!!test} title={test ? "Another test is running" : "Put this version into the working copy to try it"} onclick={() => (restoring = { version: v, mode: "test" })}>
                    <Icon name="play" size={12} /> Test
                  </button>
                  <button disabled={!!test} title={test ? "Another test is running" : "Restore this version and commit it"} onclick={() => (restoring = { version: v, mode: "overwrite" })}>
                    <Icon name="restore" size={12} /> Overwrite
                  </button>
                </span>
              </li>
            {/each}
          </ul>
        {/if}

        <h3>Work history</h3>
        {#if detail.commits.length === 0}
          <p class="dim pad">No commit has changed these files yet.</p>
        {:else}
          <ul class="commits">
            {#each detail.commits as c (c.id)}
              <li>
                <button class="crow" onclick={() => onOpenCommit(c.id)}>
                  <span class="summary">{c.summary}</span>
                  {#each versionsByCommit.get(c.id) ?? [] as l (l)}<span class="chip">{l}</span>{/each}
                  <span class="sub">{c.author.name} · {relativeTime(c.author.time)}</span>
                  <span class="mono dim">{c.shortId}</span>
                </button>
              </li>
            {/each}
          </ul>
        {/if}
      {/if}
    </section>
  {/if}
</div>

{#if editing && list}
  <AssetEditDialog
    asset={editing === "new" ? null : editing}
    kinds={list.kinds}
    projectPath={info.path}
    onClose={() => (editing = null)}
    onSaved={(a) => {
      const created = editing === "new";
      editing = null;
      selected = a.id;
      delete thumbs[a.id];
      afterChange(created ? `Created ${a.name}. Publish v001 to mark its first state.` : `Saved ${a.name}.`);
    }}
  />
{/if}

{#if publishing && list}
  <PublishDialog
    asset={publishing}
    hasRemote={list.hasRemote}
    onClose={() => (publishing = null)}
    onDone={(v, pushError) => {
      const name = publishing?.name ?? "";
      publishing = null;
      afterChange(
        pushError ? `Published ${name} ${v.label} on this computer. Upload failed: ${pushError}` : `Published ${name} ${v.label}.`,
        pushError ? "warn" : "ok",
      );
    }}
  />
{/if}

{#if restoring && detail}
  <RestoreDialog
    asset={detail.asset}
    version={restoring.version}
    mode={restoring.mode}
    onClose={() => (restoring = null)}
    onDone={(r) => {
      const { version, mode } = restoring!;
      const name = detail?.asset.name ?? "";
      restoring = null;
      const files = `${r.changed} ${r.changed === 1 ? "file" : "files"}`;
      afterChange(
        mode === "test"
          ? `Testing ${name} ${version.label}: ${files} changed in the working copy. Keep or discard it in the bar above.`
          : `Restored ${name} to ${version.label} (${files}, committed).${r.stashed ? " Your earlier changes are in a stash." : ""}`,
      );
    }}
  />
{/if}

<style>
  .assets {
    height: 100%;
    display: flex;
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
  .empty button {
    margin-top: 12px;
    display: inline-flex;
    align-items: center;
    gap: 6px;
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
    font-size: 11px;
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
    padding: 3px 5px;
    display: inline-grid;
    place-items: center;
    color: var(--text-dim);
  }
  button.tiny:hover:not(:disabled) {
    color: var(--text);
  }
  button.link {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    text-decoration: underline;
    text-decoration-color: var(--border-hover);
    text-underline-offset: 2px;
  }
  button.link:hover {
    color: var(--text);
  }
  .chip {
    display: inline-block;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 11px;
    line-height: 17px;
    border: 1px solid var(--border);
    background: var(--bg-3);
    color: var(--text-dim);
    font-weight: 600;
  }
  .chip.latest {
    color: var(--added);
    border-color: rgba(79, 191, 106, 0.4);
  }
  .chip.testing {
    color: var(--modified);
    border-color: rgba(227, 179, 65, 0.4);
  }

  /* ---- list ---- */
  .list-pane {
    width: 300px;
    flex: none;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    background: var(--bg-2);
    min-height: 0;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px;
  }
  .search {
    flex: 1;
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
  .new {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .items {
    list-style: none;
    margin: 0;
    padding: 0;
    flex: 1;
    overflow: auto;
    border-top: 1px solid var(--border);
  }
  .items li + li {
    border-top: 1px solid var(--border);
  }
  .none {
    padding: 14px;
    font-size: 12px;
  }
  .broken {
    color: #ffb4b0;
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border: none;
    border-radius: 0;
    background: transparent;
    text-align: left;
  }
  .row:hover {
    background: var(--accent-soft);
  }
  .row.active {
    background: var(--selection);
  }
  .thumb {
    flex: none;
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
  .thumb.small {
    width: 38px;
    height: 38px;
  }
  .thumb.big {
    width: 84px;
    height: 84px;
    border-radius: 10px;
  }
  .meta {
    display: flex;
    flex-direction: column;
    min-width: 0;
    gap: 2px;
  }
  .name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub {
    font-size: 12px;
    color: var(--text-dim);
  }
  .st.mod {
    color: var(--modified);
  }
  .st.new {
    color: var(--unpushed);
  }

  /* ---- detail ---- */
  .detail {
    flex: 1;
    min-width: 0;
    overflow: auto;
    padding: 18px 24px 32px;
    display: flex;
    flex-direction: column;
  }
  .message {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 10px;
    margin-bottom: 14px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    font-size: 12px;
  }
  .message span {
    flex: 1;
    white-space: pre-wrap;
  }
  .message.warn {
    border-color: rgba(227, 179, 65, 0.45);
    color: var(--modified);
  }
  .head {
    display: flex;
    gap: 16px;
    align-items: flex-start;
  }
  .title {
    flex: 1;
    min-width: 0;
  }
  .title h2 {
    margin: 2px 0 6px;
    font-size: 20px;
  }
  .title .sub {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .desc {
    margin: 8px 0 0;
    color: var(--text-dim);
  }
  .actions {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .actions button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .files {
    margin-top: 14px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-2);
    padding: 10px 12px;
  }
  .patterns {
    display: flex;
    gap: 6px;
    flex-wrap: wrap;
    margin-bottom: 8px;
  }
  .patterns code {
    font-family: var(--mono);
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-3);
  }
  .files ul {
    list-style: none;
    margin: 0;
    padding: 0;
    max-height: 220px;
    overflow: auto;
    font-family: var(--mono);
    font-size: 11px;
  }
  .files li {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    line-height: 1.6;
  }
  .files li.dirty {
    color: var(--modified);
  }
  .hint {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 14px 0 0;
    font-size: 12px;
    color: var(--modified);
  }
  h3 {
    margin: 24px 0 8px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-dim);
  }
  .pad {
    margin: 0;
  }
  .versions,
  .commits {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
  }
  .versions li,
  .commits li {
    background: var(--bg-2);
  }
  .versions li + li,
  .commits li + li {
    border-top: 1px solid var(--border);
  }
  .versions li {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 12px;
  }
  .label {
    font-family: var(--mono);
    font-weight: 700;
    font-size: 14px;
    width: 46px;
    flex: none;
  }
  .vmeta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .note-text {
    display: flex;
    align-items: center;
    gap: 6px;
    white-space: pre-wrap;
  }
  .local {
    color: var(--unpushed);
  }
  .vactions {
    display: flex;
    gap: 6px;
    flex: none;
  }
  .vactions button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    padding: 4px 9px;
  }
  .crow {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border: none;
    border-radius: 0;
    background: transparent;
    text-align: left;
  }
  .crow:hover {
    background: var(--accent-soft);
  }
  .crow .summary {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
