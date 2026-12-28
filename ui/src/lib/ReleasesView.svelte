<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { untrack } from "svelte";
  import {
    api,
    entryOf,
    errorText,
    NEW_RELEASE,
    relativeTime,
    type BranchInfo,
    type Release,
    type RepoInfo,
    type TrackerContext,
    type TrackerUser,
  } from "./api";
  import Icon from "./Icon.svelte";
  import { externalLinks, renderMarkdown } from "./markdown";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { discardDraft, draftsFor, getDraft, newDraftId, saveDraft } from "./draftStore.svelte";

  let {
    info,
    branches,
    open = null,
    onManageAccounts,
  }: {
    info: RepoInfo;
    branches: BranchInfo[];
    /** Release id to show once loaded, or NEW_RELEASE. */
    open?: string | null;
    onManageAccounts: () => void;
  } = $props();

  let ctx = $state<TrackerContext | null>(null);
  let ctxLoading = $state(true);
  let releases = $state<Release[]>([]);
  let listLoading = $state(false);
  let listError = $state<string | null>(null);
  let search = $state("");
  let selected = $state<string | null>(null);
  let working = $state<string | null>(null);
  let actionError = $state<string | null>(null);

  // form (new release or editing the selected one)
  let form = $state<"new" | "edit" | null>(null);
  let fTag = $state("");
  let fTarget = $state("");
  let fName = $state("");
  let fBody = $state("");
  let fPrerelease = $state(false);
  let fDraft = $state(false);
  let fPreview = $state(false);
  let localTags = $state<string[]>([]);
  /** The WIP draft a new release's form saves to as it is typed. */
  let draftId = $state<string | null>(null);
  /** Unfinished new releases, pinned on top of the list. */
  const wipDrafts = $derived(draftsFor(info.path, "release"));

  // Keep what is typed so switching tabs (which unmounts this view) loses nothing.
  $effect(() => {
    if (form !== "new" || !draftId) return;
    saveDraft(
      { id: draftId, path: info.path, kind: "release", title: fName, body: fBody, tag: fTag, target: fTarget, prerelease: fPrerelease },
      // The tag is filled in by itself, so only a title or notes make it worth keeping.
      !fName.trim() && !fBody.trim(),
    );
  });

  $effect(() => {
    void info.path;
    init();
  });

  async function init() {
    ctx = null;
    ctxLoading = true;
    releases = [];
    selected = null;
    form = null;
    listError = null;
    try {
      ctx = await api.trackerContext();
    } catch (e) {
      listError = errorText(e);
    } finally {
      ctxLoading = false;
    }
    if (ctx?.status !== "ok") return;
    await loadList();
    const want = untrack(() => open);
    if (want === NEW_RELEASE) startNew();
    else if (want) selected = want;
    else selected = releases[0]?.id ?? null;
  }

  async function loadList() {
    listLoading = true;
    listError = null;
    try {
      releases = await api.releaseList();
    } catch (e) {
      listError = errorText(e);
    } finally {
      listLoading = false;
    }
  }

  const shown = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return q ? releases.filter((r) => r.name.toLowerCase().includes(q) || r.tag.toLowerCase().includes(q)) : releases;
  });
  const release = $derived(releases.find((r) => r.id === selected) ?? null);

  function pick(id: string) {
    selected = id;
    form = null;
    actionError = null;
  }

  // ---- form ----

  const remoteBranches = $derived.by(() => {
    const names = branches
      .filter((b) => b.kind === "remote")
      .map((b) => b.name.slice(b.name.indexOf("/") + 1))
      .filter((n) => n && n !== "HEAD");
    return [...new Set(names)].sort((a, b) => a.localeCompare(b));
  });
  /** Tags the host already knows: those of existing releases plus local ones. */
  const knownTags = $derived([...new Set([...releases.map((r) => r.tag), ...localTags])]);
  const tagIsNew = $derived(!!fTag.trim() && !knownTags.includes(fTag.trim()));

  /** v1.2.3 → v1.2.4, for the newest semver-looking tag. */
  function nextTag(): string {
    for (const t of [...releases.map((r) => r.tag), ...localTags]) {
      const m = t.match(/^(v?)(\d+)\.(\d+)\.(\d+)$/);
      if (m) return `${m[1]}${m[2]}.${m[3]}.${Number(m[4]) + 1}`;
    }
    return "v1.0.0";
  }

  async function loadTags() {
    try {
      localTags = await api.localTags();
    } catch {
      localTags = [];
    }
  }

  async function startNew() {
    actionError = null;
    selected = null;
    form = "new";
    fPreview = false;
    fName = "";
    fBody = "";
    fPrerelease = false;
    fDraft = false;
    const id = (draftId = newDraftId());
    await loadTags();
    // Another draft was opened meanwhile.
    if (draftId !== id || form !== "new") return;
    fTag = nextTag();
    fTarget = ctx?.defaultBranch ?? remoteBranches.find((b) => b === "main" || b === "master") ?? "";
  }

  /** Reopens an unfinished new release with what was typed. */
  function openDraft(id: string) {
    const d = getDraft(id);
    if (!d) return;
    actionError = null;
    selected = null;
    form = "new";
    fPreview = false;
    draftId = d.id;
    fTag = d.tag ?? "";
    fTarget = d.target ?? "";
    fName = d.title;
    fBody = d.body;
    fPrerelease = d.prerelease ?? false;
    fDraft = false;
    loadTags();
  }

  /** Leaves the form; a new release's text is thrown away. */
  function cancelForm() {
    if (form === "new" && draftId) discardDraft(draftId);
    draftId = null;
    form = null;
    selected ??= releases[0]?.id ?? null;
  }

  function startEdit() {
    if (!release) return;
    actionError = null;
    draftId = null;
    form = "edit";
    fPreview = false;
    fTag = release.tag;
    fTarget = release.target ?? "";
    fName = release.name === release.tag ? "" : release.name;
    fBody = release.body;
    fPrerelease = release.prerelease;
    fDraft = release.draft;
    loadTags();
  }

  function input(draft: boolean) {
    return {
      tag: fTag.trim(),
      target: tagIsNew ? fTarget.trim() || null : null,
      name: fName.trim(),
      body: fBody,
      draft,
      prerelease: fPrerelease,
    };
  }

  async function save(draft: boolean) {
    if (!fTag.trim()) return;
    working = "save";
    actionError = null;
    try {
      const r = form === "edit" && release ? await api.releaseUpdate(release.id, input(draft)) : await api.releaseCreate(input(draft));
      if (form === "new" && draftId) discardDraft(draftId);
      draftId = null;
      await loadList();
      selected = r.id;
      form = null;
    } catch (e) {
      actionError = errorText(e);
    } finally {
      working = null;
    }
  }

  async function generate() {
    if (!fTag.trim()) return;
    working = "notes";
    actionError = null;
    try {
      // The release before this one, so the notes cover exactly what changed.
      const others = releases.filter((r) => !r.draft && r.tag !== fTag.trim());
      const previous = others[0]?.tag ?? null;
      const notes = await api.releaseGenerateNotes(fTag.trim(), tagIsNew ? fTarget.trim() || null : null, previous);
      if (!fName.trim()) fName = notes.name;
      fBody = fBody.trim() ? `${fBody.trimEnd()}\n\n${notes.body}` : notes.body;
    } catch (e) {
      actionError = errorText(e);
    } finally {
      working = null;
    }
  }

  // ---- actions on the selected release ----

  async function publish() {
    if (!release) return;
    const r = release;
    working = "publish";
    actionError = null;
    try {
      const updated = await api.releaseUpdate(r.id, {
        tag: r.tag,
        target: null,
        name: r.name === r.tag ? "" : r.name,
        body: r.body,
        draft: false,
        prerelease: r.prerelease,
      });
      await loadList();
      selected = updated.id;
    } catch (e) {
      actionError = errorText(e);
    } finally {
      working = null;
    }
  }

  async function remove() {
    if (!release) return;
    const r = release;
    const ok = await ask(`Delete the release "${r.name}"?\nThe tag ${r.tag} stays in the repository. This cannot be undone.`, {
      title: "Delete release",
      kind: "warning",
    });
    if (!ok) return;
    working = "delete";
    actionError = null;
    try {
      await api.releaseDelete(r.id);
      await loadList();
      selected = releases[0]?.id ?? null;
    } catch (e) {
      actionError = errorText(e);
    } finally {
      working = null;
    }
  }

  // ---- display ----

  function when(iso: string | null): string {
    const t = iso ? Date.parse(iso) : NaN;
    return Number.isNaN(t) ? "" : relativeTime(t / 1000);
  }
  function fullDate(iso: string | null): string {
    const t = iso ? Date.parse(iso) : NaN;
    return Number.isNaN(t) ? "" : new Date(t).toLocaleString();
  }
  function size(n: number | null): string {
    if (n == null) return "";
    const units = ["B", "KB", "MB", "GB"];
    let i = 0;
    while (n >= 1024 && i < units.length - 1) {
      n /= 1024;
      i++;
    }
    return `${n < 10 && i ? n.toFixed(1) : Math.round(n)} ${units[i]}`;
  }

  const bodyHtml = $derived(release?.body.trim() ? renderMarkdown(release.body) : "");
  const previewHtml = $derived(fPreview && fBody.trim() ? renderMarkdown(fBody) : "");
  const files = $derived(release?.assets.filter((a) => !a.source) ?? []);
  const sources = $derived(release?.assets.filter((a) => a.source) ?? []);
  const releasesUrl = $derived(
    ctx?.webUrl ? `${ctx.webUrl}${ctx.account?.provider === "gitlab" ? "/-/releases" : "/releases"}` : null,
  );
</script>

<div class="releases">
  {#if ctxLoading}
    <div class="center dim">Connecting to the host…</div>
  {:else if !ctx}
    <div class="center"><p class="err">{listError ?? "Could not load."}</p></div>
  {:else if ctx.status !== "ok"}
    <div class="center">
      <div class="empty">
        <Icon name="release" size={30} stroke={1.5} />
        {#if ctx.status === "noRemote"}
          <p>This project is not on a git host yet.</p>
          <p class="dim small">Add a remote on GitHub, GitLab or Gitea to publish releases here.</p>
        {:else if ctx.status === "noAccount"}
          <p>
            {#if ctx.account}{ctx.account.label} has no token.{:else}No git account for <span class="mono">{ctx.host}</span> is connected.{/if}
          </p>
          <p class="dim small">werk. needs an account with a token to read and publish releases.</p>
          <button onclick={onManageAccounts}>Manage git accounts</button>
        {:else if ctx.status === "unsupported"}
          <p>Releases are not available for {ctx.account ? entryOf(ctx.account).label : "this host"} yet.</p>
          <p class="dim small">werk. supports GitHub, GitLab and Gitea.</p>
          {#if ctx.webUrl}<button onclick={() => openUrl(ctx!.webUrl!)}>Open on the website</button>{/if}
        {:else}
          <p>The host refused the request.</p>
          <p class="err small">{ctx.error}</p>
          <button onclick={init}>Try again</button>
        {/if}
      </div>
    </div>
  {:else}
    <section class="list-pane">
      <div class="toolbar">
        <label class="search">
          <Icon name="search" size={14} />
          <input placeholder="Filter releases" bind:value={search} />
        </label>
        <button class="ghost tiny" title="Reload" aria-label="Reload" disabled={listLoading} onclick={loadList}>
          <span class:spin={listLoading}><Icon name="fetch" size={14} /></span>
        </button>
        <button class="primary new" onclick={startNew}><Icon name="plus" size={14} /> New</button>
      </div>
      <ul class="items">
        {#each wipDrafts as d (d.id)}
          <li class="wip">
            <button class="row" class:active={form === "new" && draftId === d.id} onclick={() => openDraft(d.id)} title="Unfinished release – click to continue">
              <span class="ico"><Icon name="release" size={16} /></span>
              <span class="row-main">
                <span class="row-title">{d.title.trim() || d.tag?.trim() || "Untitled"}</span>
                <span class="row-meta dim">
                  <span class="badge wip-badge">WIP</span>
                  {#if d.tag?.trim()}<span class="mono">{d.tag.trim()}</span>{/if}
                  · edited {relativeTime(d.updatedAt / 1000)}
                </span>
              </span>
            </button>
            <button class="ghost tiny discard" title="Discard this draft" aria-label="Discard this draft" onclick={() => (form === "new" && draftId === d.id ? cancelForm() : discardDraft(d.id))}>
              <Icon name="x" size={12} />
            </button>
          </li>
        {/each}
        {#each shown as r (r.id)}
          <li>
            <button class="row" class:active={selected === r.id && form !== "new"} onclick={() => pick(r.id)}>
              <span class="ico" class:latest={r.latest} class:pre={r.prerelease} class:draft={r.draft}>
                <Icon name="release" size={16} />
              </span>
              <span class="row-main">
                <span class="row-title">{r.name}</span>
                <span class="row-meta dim">
                  <span class="mono">{r.tag}</span>
                  · {r.draft ? "draft" : when(r.publishedAt ?? r.createdAt)}
                  {#if r.latest}<span class="badge latest">Latest</span>{/if}
                  {#if r.prerelease}<span class="badge pre">Pre-release</span>{/if}
                  {#if r.draft}<span class="badge">Draft</span>{/if}
                </span>
              </span>
            </button>
          </li>
        {:else}
          {#if !wipDrafts.length}
          <li class="none dim">
            {#if listLoading}Loading…{:else if listError}<span class="err">{listError}</span>{:else if search}No matching releases.{:else}No releases yet.{/if}
          </li>
          {/if}
        {/each}
      </ul>
      {#if ctx.account}
        <div class="via dim">
          <ProviderIcon name={entryOf(ctx.account).icons[0]} size={12} />
          <span class="mono">{ctx.repo}</span>
          {#if releasesUrl}
            <button class="ghost tiny" title="Open on {ctx.host}" onclick={() => openUrl(releasesUrl!)}><Icon name="external" size={12} /></button>
          {/if}
        </div>
      {/if}
    </section>

    <section class="detail-pane">
      {#if form}
        <form class="form" onsubmit={(e) => { e.preventDefault(); save(false); }}>
          <h2>{form === "new" ? "New release" : `Edit ${release?.name ?? "release"}`}</h2>
          <div class="pair">
            <label>
              <span class="dim small">Tag</span>
              <input class="mono" list="release-tags" bind:value={fTag} placeholder="v1.0.0" disabled={form === "edit" && !ctx.releaseDrafts} />
              <datalist id="release-tags">{#each knownTags as t (t)}<option value={t}></option>{/each}</datalist>
            </label>
            {#if tagIsNew}
              <label>
                <span class="dim small">Create the tag from</span>
                <input class="mono" list="release-branches" bind:value={fTarget} placeholder="main" />
                <datalist id="release-branches">{#each remoteBranches as b (b)}<option value={b}></option>{/each}</datalist>
              </label>
            {/if}
          </div>
          {#if tagIsNew}
            <p class="hint"><Icon name="tag" size={13} /> <span class="mono">{fTag.trim()}</span> is a new tag; the host creates it from <span class="mono">{fTarget.trim() || "the default branch"}</span>.</p>
          {/if}
          <input class="title-input" placeholder="Release title (optional, defaults to the tag)" bind:value={fName} />
          <div class="editor">
            <div class="editor-tabs">
              <button type="button" class:on={!fPreview} onclick={() => (fPreview = false)}>Write</button>
              <button type="button" class:on={fPreview} onclick={() => (fPreview = true)}>Preview</button>
              <span class="spacer"></span>
              {#if ctx.generateNotes}
                <button type="button" class="gen" disabled={!!working || !fTag.trim()} onclick={generate} title="Write notes from the pull requests merged since the last release">
                  {working === "notes" ? "Generating…" : "Generate notes"}
                </button>
              {/if}
            </div>
            {#if fPreview}
              <div class="preview">
                {#if previewHtml}<div class="markdown" use:externalLinks>{@html previewHtml}</div>{:else}<p class="dim">Nothing to preview.</p>{/if}
              </div>
            {:else}
              <textarea rows="14" placeholder="What changed? (Markdown)" bind:value={fBody}></textarea>
            {/if}
          </div>
          <div class="actions">
            {#if ctx.releaseDrafts}
              <label class="check"><input type="checkbox" bind:checked={fPrerelease} /> Pre-release</label>
            {/if}
            <span class="spacer"></span>
            <button type="button" class="ghost" onclick={cancelForm}>{form === "new" && (fName.trim() || fBody.trim()) ? "Discard" : "Cancel"}</button>
            {#if ctx.releaseDrafts && (form === "new" || fDraft)}
              <button type="button" disabled={!!working || !fTag.trim()} onclick={() => save(true)}>Save draft</button>
            {/if}
            <button type="submit" class="primary" disabled={!!working || !fTag.trim()}>
              {working === "save" ? "Saving…" : form === "edit" && !fDraft ? "Save" : "Publish release"}
            </button>
          </div>
          {#if actionError}<p class="err">{actionError}</p>{/if}
        </form>
      {:else if release}
        <div class="detail">
          <header class="d-head">
            <h2>
              <span>{release.name}</span>
              {#if release.latest}<span class="badge latest">Latest</span>{/if}
              {#if release.prerelease}<span class="badge pre">Pre-release</span>{/if}
              {#if release.draft}<span class="badge">Draft</span>{/if}
            </h2>
            <div class="d-meta">
              <span class="tagpill mono"><Icon name="tag" size={12} />{release.tag}</span>
              {#if release.author}
                {@render avatar(release.author)}<b>{release.author.login}</b>
              {/if}
              <span class="dim">
                {#if release.draft}drafted{:else}released{/if}
                <span title={fullDate(release.publishedAt ?? release.createdAt)}>{when(release.publishedAt ?? release.createdAt)}</span>
              </span>
              {#if release.target && !/^[0-9a-f]{7,40}$/.test(release.target)}
                <span class="dim">· from <span class="mono">{release.target}</span></span>
              {/if}
            </div>
            <div class="d-actions">
              {#if release.draft}
                <button class="primary" disabled={!!working} onclick={publish}>{working === "publish" ? "Publishing…" : "Publish"}</button>
              {/if}
              <button disabled={!!working} onclick={startEdit}><Icon name="edit" size={13} /> Edit</button>
              {#if release.webUrl}
                <button onclick={() => openUrl(release!.webUrl!)}><Icon name="external" size={13} /> Open on {ctx.host}</button>
              {/if}
              <span class="spacer"></span>
              <button class="ghost danger" disabled={!!working} onclick={remove}><Icon name="trash" size={13} /> {working === "delete" ? "Deleting…" : "Delete"}</button>
            </div>
            {#if actionError}<p class="err">{actionError}</p>{/if}
          </header>

          {#if bodyHtml}
            <div class="markdown notes" use:externalLinks>{@html bodyHtml}</div>
          {:else}
            <p class="dim"><i>No release notes.</i></p>
          {/if}

          <div class="assets">
            <div class="side-title">Assets <span class="dim">{release.assets.length}</span></div>
            <ul>
              {#each [...files, ...sources] as a (a.url + a.name)}
                <li>
                  <button class="asset" onclick={() => openUrl(a.url)} title="Download in the browser">
                    <Icon name={a.source ? "file" : "download"} size={14} />
                    <span class="aname">{a.name}</span>
                    <span class="spacer"></span>
                    {#if a.downloads != null}<span class="dim small">{a.downloads.toLocaleString()} downloads</span>{/if}
                    {#if a.size != null}<span class="dim small">{size(a.size)}</span>{/if}
                  </button>
                </li>
              {:else}
                <li class="dim small">No files.</li>
              {/each}
            </ul>
          </div>
        </div>
      {:else if listLoading}
        <div class="center dim">Loading…</div>
      {:else}
        <div class="center">
          <div class="empty">
            <Icon name="release" size={30} stroke={1.5} />
            <p>{releases.length ? "Select a release" : "No releases yet"}</p>
            <p class="dim small">Publish a version of the project with a tag, notes and downloads.</p>
            <button onclick={startNew}><Icon name="plus" size={13} /> New release</button>
          </div>
        </div>
      {/if}
    </section>
  {/if}
</div>

{#snippet avatar(u: TrackerUser)}
  {#if u.avatarUrl}
    <img class="avatar" src={u.avatarUrl} alt="" loading="lazy" />
  {:else}
    <span class="avatar initials">{u.login.slice(0, 1).toUpperCase()}</span>
  {/if}
{/snippet}

<style>
  .releases {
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
    max-width: 380px;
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
  .small {
    font-size: 11px;
  }
  .err {
    color: #ffb4b0;
    white-space: pre-wrap;
    margin: 8px 0 0;
  }
  .spacer {
    flex: 1;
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
    border-color: var(--border);
  }

  /* ---- list ---- */
  .list-pane {
    width: 340px;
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
  .search:focus-within {
    border-color: var(--border-hover);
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
    padding: 16px 14px;
  }
  .row {
    width: 100%;
    display: flex;
    align-items: flex-start;
    gap: 10px;
    padding: 9px 12px;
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
  .ico {
    color: var(--text-dim);
    padding-top: 1px;
  }
  .ico.latest {
    color: var(--added);
  }
  .ico.pre {
    color: var(--modified);
  }
  .row-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .row-title {
    font-weight: 600;
    overflow-wrap: anywhere;
  }
  .row-meta {
    font-size: 11px;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 0 4px;
  }
  .via {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border-top: 1px solid var(--border);
    font-size: 11px;
  }
  .badge {
    display: inline-block;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 10.5px;
    line-height: 16px;
    font-weight: 600;
    border: 1px solid var(--border-hover);
    color: var(--text-dim);
  }
  .badge.wip-badge {
    color: var(--modified);
    border-color: color-mix(in srgb, var(--modified) 55%, transparent);
  }
  /* An unfinished new release kept from an earlier visit. */
  .wip {
    position: relative;
  }
  .wip .row {
    padding-right: 34px;
  }
  .wip .discard {
    position: absolute;
    top: 7px;
    right: 8px;
    opacity: 0;
  }
  .wip:hover .discard,
  .wip .discard:focus-visible {
    opacity: 1;
  }
  .badge.latest {
    color: var(--added);
    border-color: color-mix(in srgb, var(--added) 55%, transparent);
  }
  .badge.pre {
    color: var(--modified);
    border-color: color-mix(in srgb, var(--modified) 55%, transparent);
  }
  h2 .badge {
    font-size: 11px;
    line-height: 18px;
  }

  /* ---- detail ---- */
  .detail-pane {
    flex: 1;
    min-width: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
  }
  .detail,
  .form {
    padding: 18px 22px 32px;
    max-width: 900px;
    width: 100%;
    margin: 0 auto;
  }
  .d-head {
    padding-bottom: 14px;
    border-bottom: 1px solid var(--border);
    margin-bottom: 18px;
  }
  h2 {
    margin: 0 0 10px;
    font-size: 20px;
    line-height: 1.3;
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  .d-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }
  .tagpill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    padding: 1px 8px;
    border-radius: 4px;
    background: var(--bg-3);
    border: 1px solid var(--border);
  }
  .d-actions {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 12px;
  }
  .d-actions button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .danger:hover:not(:disabled) {
    color: #ffb4b0;
    border-color: var(--deleted);
  }
  .avatar {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    flex: none;
    object-fit: cover;
  }
  .avatar.initials {
    display: inline-grid;
    place-items: center;
    font-size: 10px;
    font-weight: 700;
    background: var(--bg-3);
    border: 1px solid var(--border);
  }
  .notes {
    margin-bottom: 22px;
  }
  .side-title {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-dim);
    margin-bottom: 6px;
  }
  .assets ul {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    background: var(--bg-2);
  }
  .assets li + li {
    border-top: 1px solid var(--border);
  }
  .assets li.dim {
    padding: 8px 12px;
  }
  .asset {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 7px 12px;
    border: none;
    border-radius: 0;
    background: transparent;
    text-align: left;
  }
  .asset:hover {
    background: var(--accent-soft);
  }
  .aname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  /* ---- form ---- */
  .form {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .form h2 {
    margin-bottom: 4px;
  }
  .pair {
    display: flex;
    gap: 10px;
  }
  .pair label {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .hint {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-size: 12px;
    color: var(--text-dim);
  }
  .title-input {
    font-size: 15px;
    padding: 7px 10px;
  }
  .editor {
    border: 1px solid var(--border);
    background: var(--bg-2);
    padding: 0 10px 10px;
  }
  .editor-tabs {
    display: flex;
    align-items: center;
    gap: 2px;
    margin: 0 -10px 10px;
    border-bottom: 1px solid var(--border);
    padding: 0 6px;
  }
  .editor-tabs button:not(.gen) {
    border: none;
    border-radius: 0;
    background: none;
    padding: 7px 10px;
    color: var(--text-dim);
    font-weight: 600;
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
  }
  .editor-tabs button.on {
    color: var(--text);
    border-bottom-color: var(--accent);
  }
  .gen {
    font-size: 12px;
    padding: 2px 8px;
  }
  textarea {
    width: 100%;
    resize: vertical;
    font-family: inherit;
    line-height: 1.5;
  }
  .preview {
    min-height: 200px;
    padding: 6px 4px;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .check {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    font-size: 12px;
    color: var(--text-dim);
  }
</style>
