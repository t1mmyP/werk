<script lang="ts">
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { untrack } from "svelte";
  import {
    api,
    entryOf,
    errorText,
    relativeTime,
    type BranchInfo,
    type MergeMethod,
    type RepoInfo,
    type StateFilter,
    type TrackerContext,
    type TrackerDetail,
    type TrackerItem,
    type TrackerKind,
    type TrackerLabel,
    type TrackerUser,
  } from "./api";
  import Icon, { type IconName } from "./Icon.svelte";
  import { externalLinks, renderMarkdown } from "./markdown";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { createTracker, listTracker, noteTrackerChange, reconcile, tracker } from "./trackerStore.svelte";
  import { discardDraft, draftsFor, getDraft, newDraftId, saveDraft } from "./draftStore.svelte";

  let {
    kind,
    info,
    branches,
    open = null,
    onChanged,
    onManageAccounts,
  }: {
    kind: TrackerKind;
    /** Item to show once loaded (from the home page); -1 opens the new-item form. */
    open?: number | null;
    info: RepoInfo;
    branches: BranchInfo[];
    /** The local repository changed (checkout of a pull request branch). */
    onChanged: () => void;
    onManageAccounts: () => void;
  } = $props();

  const isPull = $derived(kind === "pull");
  const noun = $derived(isPull ? "pull request" : "issue");
  const Noun = $derived(isPull ? "Pull request" : "Issue");

  let ctx = $state<TrackerContext | null>(null);
  let ctxLoading = $state(true);
  let filter = $state<StateFilter>("open");
  let search = $state("");
  /** The host's list; `shown` adds local writes the host does not list yet. */
  let items = $state<TrackerItem[]>([]);
  /** Filter and search the current list was loaded with. */
  let loadedFilter = $state<StateFilter>("open");
  let loadedSearch = $state("");
  const shown = $derived(reconcile(info.path, kind, items, loadedFilter, loadedSearch));
  /** Items of this list still being created on the host. */
  const pending = $derived(tracker.pending.filter((p) => p.path === info.path && p.kind === kind));
  let listLoading = $state(false);
  let listError = $state<string | null>(null);

  let selected = $state<number | null>(null);
  let detail = $state<TrackerDetail | null>(null);
  let detailLoading = $state(false);
  let detailError = $state<string | null>(null);
  /** Error of the last action (comment, edit, merge, ...). */
  let actionError = $state<string | null>(null);
  let working = $state<string | null>(null);
  let linkCopied = $state(false);
  let linkCopiedTimer: ReturnType<typeof setTimeout> | undefined;

  async function copyLink(url: string) {
    try {
      await navigator.clipboard.writeText(url);
      linkCopied = true;
      clearTimeout(linkCopiedTimer);
      linkCopiedTimer = setTimeout(() => (linkCopied = false), 1500);
    } catch (e) {
      actionError = `Could not copy the link: ${e}`;
    }
  }

  // editing
  let editingTitle = $state(false);
  let titleDraft = $state("");
  let editingBody = $state(false);
  let bodyDraft = $state("");
  let commentDraft = $state("");
  let commentPreview = $state(false);

  // labels
  let repoLabels = $state<TrackerLabel[] | null>(null);
  let labelsOpen = $state(false);
  let labelDraft = $state<Set<string>>(new Set());

  // merge
  let mergeMethod = $state<MergeMethod>("merge");
  let deleteBranch = $state(true);
  let confirmMerge = $state(false);

  // new item
  let creating = $state(false);
  let newTitle = $state("");
  let newBody = $state("");
  let newHead = $state("");
  let newBase = $state("");
  let newDraft = $state(false);
  /** The WIP draft the new-item form saves to as it is typed. */
  let draftId = $state<string | null>(null);
  /** Unfinished new items of this list, pinned on top. */
  const wipDrafts = $derived(draftsFor(info.path, kind));

  // Keep what is typed so switching tabs (which unmounts this view) loses nothing.
  $effect(() => {
    if (!creating || !draftId) return;
    saveDraft(
      {
        id: draftId,
        path: info.path,
        kind,
        title: newTitle,
        body: newBody,
        ...(isPull ? { head: newHead, base: newBase, draft: newDraft } : {}),
      },
      !newTitle.trim() && !newBody.trim(),
    );
  });

  const ready = $derived(ctx?.status === "ok");

  // A different repository (or tab kind) starts from scratch.
  $effect(() => {
    void info.path;
    void kind;
    init();
  });

  async function init() {
    ctx = null;
    ctxLoading = true;
    items = [];
    selected = null;
    detail = null;
    creating = false;
    repoLabels = null;
    try {
      ctx = await api.trackerContext();
    } catch (e) {
      listError = errorText(e);
    } finally {
      ctxLoading = false;
    }
    if (ctx?.status === "ok") {
      mergeMethod = ctx.mergeMethods[0] ?? "merge";
      const want = untrack(() => open);
      if (want === -1) startCreate();
      else if (want != null) select(want);
      await loadList();
    }
  }

  let listToken = 0;
  async function loadList() {
    const token = ++listToken;
    listLoading = true;
    listError = null;
    try {
      const f = filter;
      const s = search.trim();
      const result = await listTracker(info.path, kind, f, s);
      if (token === listToken) {
        items = result;
        loadedFilter = f;
        loadedSearch = s;
      }
    } catch (e) {
      if (token === listToken) listError = errorText(e);
    } finally {
      if (token === listToken) listLoading = false;
    }
  }

  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  function onSearchInput() {
    clearTimeout(searchTimer);
    searchTimer = setTimeout(loadList, 350);
  }

  function setFilter(f: StateFilter) {
    if (filter === f) return;
    filter = f;
    loadList();
  }

  function resetEditing() {
    editingTitle = false;
    editingBody = false;
    labelsOpen = false;
    confirmMerge = false;
    actionError = null;
    commentPreview = false;
  }

  let detailToken = 0;
  async function select(number: number) {
    creating = false;
    if (selected !== number) {
      resetEditing();
      commentDraft = "";
    }
    selected = number;
    const token = ++detailToken;
    detailLoading = true;
    detailError = null;
    try {
      const d = await api.trackerDetail(kind, number);
      if (token !== detailToken) return;
      detail = d;
      // Keep the list row in sync with what the detail says.
      items = items.map((i) => (i.number === number ? d.item : i));
    } catch (e) {
      if (token === detailToken) {
        detail = null;
        detailError = errorText(e);
      }
    } finally {
      if (token === detailToken) detailLoading = false;
    }
  }

  async function act(label: string, op: () => Promise<unknown>, reloadList = true) {
    working = label;
    actionError = null;
    const before = detail?.item;
    try {
      await op();
      if (selected !== null) await select(selected);
      // Lists and the tab count follow right away, even while the host's list lags.
      if (before && detail?.item.number === before.number) noteTrackerChange(info.path, before, detail.item);
      if (reloadList) loadList();
      return true;
    } catch (e) {
      actionError = errorText(e);
      return false;
    } finally {
      working = null;
    }
  }

  // ---- actions ----

  function startEditTitle() {
    if (!detail) return;
    titleDraft = detail.item.title;
    editingTitle = true;
  }
  async function saveTitle() {
    if (!detail || !titleDraft.trim()) return;
    const n = detail.item.number;
    if (await act("title", () => api.trackerUpdate(kind, n, { title: titleDraft.trim() }))) editingTitle = false;
  }

  function startEditBody() {
    if (!detail) return;
    bodyDraft = detail.body;
    editingBody = true;
  }
  async function saveBody() {
    if (!detail) return;
    const n = detail.item.number;
    if (await act("body", () => api.trackerUpdate(kind, n, { body: bodyDraft }), false)) editingBody = false;
  }

  async function sendComment(thenState?: "open" | "closed") {
    if (!detail) return;
    const n = detail.item.number;
    const body = commentDraft.trim();
    const ok = await act(thenState ? "state" : "comment", async () => {
      if (body) await api.trackerComment(kind, n, body);
      if (thenState) await api.trackerUpdate(kind, n, { state: thenState });
    }, !!thenState);
    if (ok) {
      commentDraft = "";
      commentPreview = false;
    }
  }

  async function merge() {
    if (!detail) return;
    const n = detail.item.number;
    const ok = await act("merge", () => api.trackerMerge(n, mergeMethod, deleteBranch));
    if (ok) confirmMerge = false;
  }

  async function checkout() {
    if (!detail?.item.head) return;
    const head = detail.item.head;
    working = "checkout";
    actionError = null;
    try {
      await api.trackerCheckout(head);
      onChanged();
    } catch (e) {
      actionError = errorText(e);
    } finally {
      working = null;
    }
  }

  async function openLabels() {
    if (!detail) return;
    labelDraft = new Set(detail.item.labels.map((l) => l.name));
    labelsOpen = true;
    if (!repoLabels) {
      try {
        repoLabels = await api.trackerLabels();
      } catch (e) {
        actionError = errorText(e);
        repoLabels = [];
      }
    }
  }
  function toggleLabel(name: string) {
    const next = new Set(labelDraft);
    if (next.has(name)) next.delete(name);
    else next.add(name);
    labelDraft = next;
  }
  async function saveLabels() {
    if (!detail) return;
    const n = detail.item.number;
    if (await act("labels", () => api.trackerSetLabels(kind, n, [...labelDraft]))) labelsOpen = false;
  }

  // ---- new item ----

  const remoteBranches = $derived.by(() => {
    const names = branches
      .filter((b) => b.kind === "remote")
      .map((b) => b.name.slice(b.name.indexOf("/") + 1))
      .filter((n) => n && n !== "HEAD");
    return [...new Set(names)].sort((a, b) => a.localeCompare(b));
  });
  const currentBranch = $derived(branches.find((b) => b.isHead));
  const headPushed = $derived(!newHead || remoteBranches.includes(newHead));
  const headAhead = $derived(newHead === currentBranch?.name && (currentBranch?.ahead ?? 0) > 0);

  function startCreate() {
    creating = true;
    selected = null;
    detail = null;
    resetEditing();
    draftId = newDraftId();
    newTitle = "";
    newBody = "";
    newDraft = false;
    if (isPull) {
      newBase = ctx?.defaultBranch ?? remoteBranches.find((b) => b === "main" || b === "master") ?? "";
      const cur = currentBranch?.name ?? "";
      newHead = cur && cur !== newBase ? cur : "";
    }
  }

  /** Reopens an unfinished new item with what was typed. */
  function openDraft(id: string) {
    const d = getDraft(id);
    if (!d) return;
    creating = true;
    selected = null;
    detail = null;
    resetEditing();
    draftId = d.id;
    newTitle = d.title;
    newBody = d.body;
    newHead = d.head ?? "";
    newBase = d.base ?? "";
    newDraft = d.draft ?? false;
  }

  /** Leaves the form; whatever was typed is thrown away. */
  function cancelCreate() {
    if (draftId) discardDraft(draftId);
    draftId = null;
    creating = false;
  }

  /**
   * Shows the new item in the list at once (pending until the host answers),
   * then opens it; on failure the form comes back with what was typed.
   */
  async function create() {
    if (!newTitle.trim()) return;
    const path = info.path;
    const draft = {
      title: newTitle.trim(),
      body: newBody,
      head: isPull ? newHead.trim() : null,
      base: isPull ? newBase.trim() : null,
      draft: isPull && newDraft,
    };
    actionError = null;
    creating = false;
    const submittedDraft = draftId;
    if (submittedDraft) discardDraft(submittedDraft);
    draftId = null;
    if (filter === "closed") {
      filter = "open";
      loadList();
    }
    try {
      const it = await createTracker(path, kind, draft);
      if (path !== info.path) return;
      // Open it unless the user moved on to something else meanwhile.
      if (!creating && selected === null) await select(it.number);
      loadList();
    } catch (e) {
      if (path !== info.path) return;
      // Don't clobber another new item the user started typing meanwhile.
      if (!creating || !newTitle.trim()) {
        creating = true;
        selected = null;
        detail = null;
        draftId = submittedDraft ?? newDraftId();
        newTitle = draft.title;
        newBody = draft.body;
        newHead = draft.head ?? "";
        newBase = draft.base ?? "";
        newDraft = draft.draft;
      } else {
        // Keep it as WIP so it can be sent again later.
        saveDraft(
          { id: submittedDraft ?? newDraftId(), path, kind, title: draft.title, body: draft.body, ...(isPull ? { head: draft.head ?? "", base: draft.base ?? "", draft: draft.draft } : {}) },
          false,
        );
      }
      actionError = `Could not create the ${noun}: ${errorText(e)}`;
    }
  }

  // ---- display helpers ----

  function secs(iso: string): number {
    const t = Date.parse(iso);
    return Number.isNaN(t) ? 0 : t / 1000;
  }
  function when(iso: string): string {
    const s = secs(iso);
    return s ? relativeTime(s) : "";
  }
  function fullDate(iso: string): string {
    const t = Date.parse(iso);
    return Number.isNaN(t) ? "" : new Date(t).toLocaleString();
  }

  function stateIcon(it: TrackerItem): IconName {
    if (it.kind === "pull") return it.state === "merged" ? "merge" : "pr";
    return it.state === "open" ? "issue" : "issueClosed";
  }
  function stateClass(it: TrackerItem): string {
    if (it.draft && it.state === "open") return "draft";
    if (it.state === "open") return "open";
    if (it.state === "merged") return "merged";
    return it.kind === "pull" ? "closed-pr" : "closed-issue";
  }
  function stateLabel(it: TrackerItem): string {
    if (it.draft && it.state === "open") return "Draft";
    return it.state === "open" ? "Open" : it.state === "merged" ? "Merged" : "Closed";
  }

  /** Readable text on a label's own colour. */
  function labelStyle(l: TrackerLabel): string {
    if (!l.color) return "";
    const hex = l.color.replace("#", "");
    const n = parseInt(hex.length === 3 ? hex.replace(/./g, "$&$&") : hex, 16);
    if (Number.isNaN(n)) return "";
    const [r, g, b] = [(n >> 16) & 255, (n >> 8) & 255, n & 255];
    return `--lc: rgb(${r} ${g} ${b}); --lc-bg: rgb(${r} ${g} ${b} / 0.16); --lc-border: rgb(${r} ${g} ${b} / 0.45)`;
  }

  const methodLabel: Record<MergeMethod, string> = {
    merge: "Merge commit",
    squash: "Squash and merge",
    rebase: "Rebase and merge",
  };

  const bodyHtml = $derived(detail?.body.trim() ? renderMarkdown(detail.body) : "");
  const previewHtml = $derived(commentPreview && commentDraft.trim() ? renderMarkdown(commentDraft) : "");
  const isOpen = $derived(detail?.item.state === "open");
</script>

<div class="tracker">
  {#if ctxLoading}
    <div class="center dim">Connecting to the host…</div>
  {:else if !ctx}
    <div class="center"><p class="err">{listError ?? "Could not load."}</p></div>
  {:else if ctx.status !== "ok"}
    <div class="center">
      <div class="empty">
        <Icon name={isPull ? "pr" : "issue"} size={30} stroke={1.5} />
        {#if ctx.status === "noRemote"}
          <p>This project is not on a git host yet.</p>
          <p class="dim small">Add a remote on GitHub, GitLab or Gitea to work with {noun}s here.</p>
        {:else if ctx.status === "noAccount"}
          <p>
            {#if ctx.account}
              {ctx.account.label} has no token.
            {:else}
              No git account for <span class="mono">{ctx.host}</span> is connected.
            {/if}
          </p>
          <p class="dim small">werk. needs an account with a token to read and edit {noun}s.</p>
          <button onclick={onManageAccounts}>Manage git accounts</button>
        {:else if ctx.status === "unsupported"}
          <p>{noun[0].toUpperCase() + noun.slice(1)}s are not available for {ctx.account ? entryOf(ctx.account).label : "this host"} yet.</p>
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
        <div class="seg" role="group" aria-label="Filter">
          {#each [["open", "Open"], ["closed", "Closed"], ["all", "All"]] as [id, label] (id)}
            <button class:on={filter === id} onclick={() => setFilter(id as StateFilter)}>{label}</button>
          {/each}
        </div>
        <span class="spacer"></span>
        <button class="ghost tiny" title="Reload" aria-label="Reload" disabled={listLoading} onclick={loadList}>
          <span class:spin={listLoading}><Icon name="fetch" size={14} /></span>
        </button>
        <button class="primary new" onclick={startCreate}>
          <Icon name="plus" size={14} /> New
        </button>
      </div>
      <label class="search">
        <Icon name="search" size={14} />
        <input placeholder="Search {noun}s" bind:value={search} oninput={onSearchInput} />
      </label>

      <ul class="items">
        {#each wipDrafts as d (d.id)}
          <li class="wip">
            <button class="row" class:active={creating && draftId === d.id} onclick={() => openDraft(d.id)} title="Unfinished {noun} – click to continue">
              <span class="state-ico draft"><Icon name={isPull ? "pr" : "issue"} size={16} /></span>
              <span class="row-main">
                <span class="row-title">{d.title.trim() || "Untitled"}</span>
                <span class="row-meta dim">
                  <span class="wip-badge">WIP</span>
                  · edited {relativeTime(d.updatedAt / 1000)}
                  {#if isPull && d.head}<span class="mono branch-mini">{d.head} → {d.base}</span>{/if}
                </span>
              </span>
            </button>
            <button class="ghost tiny discard" title="Discard this draft" aria-label="Discard this draft" onclick={() => (draftId === d.id ? cancelCreate() : discardDraft(d.id))}>
              <Icon name="x" size={12} />
            </button>
          </li>
        {/each}
        {#each pending as p (p.id)}
          <li class="pending" aria-busy="true">
            <div class="row" aria-disabled="true" title="Creating on the host…">
              <span class="state-ico open"><Icon name={isPull ? "pr" : "issue"} size={16} /></span>
              <span class="row-main">
                <span class="row-title">{p.title}</span>
                <span class="row-meta dim">Creating…</span>
              </span>
            </div>
          </li>
        {/each}
        {#each shown as it (it.number)}
          <li>
            <button class="row" class:active={selected === it.number} onclick={() => select(it.number)}>
              <span class="state-ico {stateClass(it)}"><Icon name={stateIcon(it)} size={16} /></span>
              <span class="row-main">
                <span class="row-title">{it.title}</span>
                {#if it.labels.length}
                  <span class="labels">
                    {#each it.labels as l (l.name)}<span class="label" style={labelStyle(l)}>{l.name}</span>{/each}
                  </span>
                {/if}
                <span class="row-meta dim">
                  #{it.number}
                  {#if it.author}· {it.author.login}{/if}
                  · {when(it.updatedAt)}
                  {#if it.head}<span class="mono branch-mini">{it.head} → {it.base}</span>{/if}
                </span>
              </span>
              {#if it.comments}
                <span class="row-comments dim"><Icon name="comment" size={12} />{it.comments}</span>
              {/if}
            </button>
          </li>
        {:else}
          {#if !pending.length && !wipDrafts.length}
            <li class="none dim">
              {#if listLoading}Loading…{:else if listError}<span class="err">{listError}</span>{:else}No {filter === "all" ? "" : filter + " "}{noun}s.{/if}
            </li>
          {/if}
        {/each}
      </ul>

      {#if ctx.account}
        <div class="via dim">
          <ProviderIcon name={entryOf(ctx.account).icons[0]} size={12} />
          <span class="mono">{ctx.repo}</span>
          {#if ctx.webUrl}
            <button class="ghost tiny" title="Open on {ctx.host}" onclick={() => openUrl(ctx!.webUrl! + (isPull ? (ctx!.account?.provider === "gitlab" ? "/-/merge_requests" : "/pulls") : (ctx!.account?.provider === "gitlab" ? "/-/issues" : "/issues")))}>
              <Icon name="external" size={12} />
            </button>
          {/if}
        </div>
      {/if}
    </section>

    <section class="detail-pane">
      {#if creating}
        <form class="create" onsubmit={(e) => { e.preventDefault(); create(); }}>
          <h2>New {noun}</h2>
          {#if isPull}
            <div class="branches">
              <label>
                <span class="dim small">From</span>
                <input class="mono" list="tracker-branches" bind:value={newHead} placeholder="feature-branch" />
              </label>
              <span class="arrow dim">→</span>
              <label>
                <span class="dim small">Into</span>
                <input class="mono" list="tracker-branches" bind:value={newBase} placeholder="main" />
              </label>
              <datalist id="tracker-branches">
                {#each remoteBranches as b (b)}<option value={b}></option>{/each}
              </datalist>
            </div>
            {#if !headPushed}
              <p class="hint"><Icon name="alert" size={13} /> <span class="mono">{newHead}</span> is not on the remote yet – push it first.</p>
            {:else if headAhead}
              <p class="hint"><Icon name="alert" size={13} /> {currentBranch?.ahead} local commit(s) are not pushed yet and won't be part of the {noun}.</p>
            {/if}
          {/if}
          <!-- svelte-ignore a11y_autofocus -->
          <input class="title-input" placeholder="Title" bind:value={newTitle} autofocus />
          <textarea rows="12" placeholder="Description (Markdown)" bind:value={newBody}></textarea>
          <div class="actions">
            {#if isPull}
              <label class="check"><input type="checkbox" bind:checked={newDraft} /> Draft</label>
            {/if}
            <span class="spacer"></span>
            <button type="button" class="ghost" onclick={cancelCreate}>{newTitle.trim() || newBody.trim() ? "Discard" : "Cancel"}</button>
            <button type="submit" class="primary" disabled={!newTitle.trim() || (isPull && (!newHead.trim() || !newBase.trim()))}>
              Create {noun}
            </button>
          </div>
          {#if actionError}<p class="err">{actionError}</p>{/if}
        </form>
      {:else if detail && selected === detail.item.number}
        {@const it = detail.item}
        <div class="detail">
          <header class="d-head">
            {#if editingTitle}
              <form class="title-edit" onsubmit={(e) => { e.preventDefault(); saveTitle(); }}>
                <!-- svelte-ignore a11y_autofocus -->
                <input class="title-input" bind:value={titleDraft} autofocus onkeydown={(e) => e.key === "Escape" && (editingTitle = false)} />
                <button type="button" class="ghost" onclick={() => (editingTitle = false)}>Cancel</button>
                <button type="submit" class="primary" disabled={!!working || !titleDraft.trim()}>Save</button>
              </form>
            {:else}
              <h2>
                <span>{it.title}</span>
                <span class="num dim">#{it.number}</span>
                <button class="ghost tiny edit" title="Edit title" aria-label="Edit title" onclick={startEditTitle}><Icon name="edit" size={13} /></button>
                {#if it.webUrl}
                  <button class="ghost tiny" title={linkCopied ? "Link copied" : "Copy link"} aria-label="Copy link" onclick={() => copyLink(it.webUrl!)}><Icon name={linkCopied ? "check" : "link"} size={13} /></button>
                  <button class="ghost tiny" title="Open on the website" aria-label="Open on the website" onclick={() => openUrl(it.webUrl!)}><Icon name="external" size={13} /></button>
                {/if}
                {#if detailLoading}<span class="spin dim"><Icon name="fetch" size={13} /></span>{/if}
              </h2>
            {/if}
            <div class="d-meta">
              <span class="pill {stateClass(it)}"><Icon name={stateIcon(it)} size={13} />{stateLabel(it)}</span>
              {#if it.author}
                {@render avatar(it.author)}
                <b>{it.author.login}</b>
              {/if}
              <span class="dim">opened <span title={fullDate(it.createdAt)}>{when(it.createdAt)}</span></span>
              {#if it.head}
                <span class="dim">·</span>
                <span class="mono branch">{it.head}</span><span class="dim">→</span><span class="mono branch">{it.base}</span>
              {/if}
            </div>
            {#if isPull}
              <div class="d-stats dim">
                {#if detail.commits != null}<span>{detail.commits} commit{detail.commits === 1 ? "" : "s"}</span>{/if}
                {#if detail.changedFiles != null}<span>{detail.changedFiles} file{detail.changedFiles === 1 ? "" : "s"} changed</span>{/if}
                {#if detail.additions != null}<span class="add">+{detail.additions}</span>{/if}
                {#if detail.deletions != null}<span class="del">−{detail.deletions}</span>{/if}
                <span class="spacer"></span>
                {#if it.head && !it.fromFork && it.state === "open"}
                  <button disabled={!!working || info.headBranch === it.head} onclick={checkout} title="Fetch and switch to {it.head}">
                    <Icon name="branch" size={13} />
                    {working === "checkout" ? "Switching…" : info.headBranch === it.head ? "Checked out" : "Check out branch"}
                  </button>
                {/if}
              </div>
            {/if}
          </header>

          <div class="d-body">
            <div class="conversation">
              <article class="post">
                <div class="post-head">
                  {#if it.author}{@render avatar(it.author)}<b>{it.author.login}</b>{/if}
                  <span class="dim" title={fullDate(it.createdAt)}>{when(it.createdAt)}</span>
                  <span class="spacer"></span>
                  {#if !editingBody}
                    <button class="ghost tiny" title="Edit description" aria-label="Edit description" onclick={startEditBody}><Icon name="edit" size={13} /></button>
                  {/if}
                </div>
                {#if editingBody}
                  <div class="post-edit">
                    <!-- svelte-ignore a11y_autofocus -->
                    <textarea rows="10" bind:value={bodyDraft} autofocus></textarea>
                    <div class="actions">
                      <span class="spacer"></span>
                      <button class="ghost" onclick={() => (editingBody = false)}>Cancel</button>
                      <button class="primary" disabled={!!working} onclick={saveBody}>{working === "body" ? "Saving…" : "Save"}</button>
                    </div>
                  </div>
                {:else if bodyHtml}
                  <div class="markdown post-body" use:externalLinks>{@html bodyHtml}</div>
                {:else}
                  <p class="post-body dim"><i>No description.</i></p>
                {/if}
              </article>

              {#each detail.comments as c (c.id)}
                <article class="post">
                  <div class="post-head">
                    {#if c.author}{@render avatar(c.author)}<b>{c.author.login}</b>{/if}
                    <span class="dim" title={fullDate(c.createdAt)}>{when(c.createdAt)}</span>
                  </div>
                  <div class="markdown post-body" use:externalLinks>{@html renderMarkdown(c.body)}</div>
                </article>
              {/each}

              {#if isPull && isOpen}
                <div class="merge-box" class:ok={detail.mergeable === true} class:bad={detail.mergeable === false}>
                  <div class="merge-status">
                    <Icon name={detail.mergeable === false ? "alert" : "merge"} size={16} />
                    <span>
                      {#if it.draft}
                        This is a draft and cannot be merged yet.
                      {:else if detail.mergeable === true}
                        No conflicts with <span class="mono">{it.base}</span>.
                      {:else if detail.mergeable === false}
                        Can't be merged automatically – resolve the conflicts first.
                      {:else}
                        The host is still checking whether this can be merged.
                      {/if}
                    </span>
                  </div>
                  {#if !it.draft}
                    <div class="merge-actions">
                      <select bind:value={mergeMethod} disabled={!!working}>
                        {#each ctx.mergeMethods as m (m)}<option value={m}>{methodLabel[m]}</option>{/each}
                      </select>
                      {#if !it.fromFork}
                        <label class="check"><input type="checkbox" bind:checked={deleteBranch} /> Delete <span class="mono">{it.head}</span> afterwards</label>
                      {/if}
                      <span class="spacer"></span>
                      {#if confirmMerge}
                        <button class="ghost" onclick={() => (confirmMerge = false)}>Cancel</button>
                        <button class="primary" disabled={!!working} onclick={merge}>{working === "merge" ? "Merging…" : "Confirm merge"}</button>
                      {:else}
                        <button class="primary" disabled={!!working || detail.mergeable === false} onclick={() => (confirmMerge = true)}>
                          <Icon name="merge" size={13} /> Merge
                        </button>
                      {/if}
                    </div>
                  {/if}
                </div>
              {/if}

              <div class="composer">
                <div class="composer-tabs">
                  <button class:on={!commentPreview} onclick={() => (commentPreview = false)}>Write</button>
                  <button class:on={commentPreview} onclick={() => (commentPreview = true)}>Preview</button>
                </div>
                {#if commentPreview}
                  <div class="preview">
                    {#if previewHtml}
                      <div class="markdown" use:externalLinks>{@html previewHtml}</div>
                    {:else}
                      <p class="dim">Nothing to preview.</p>
                    {/if}
                  </div>
                {:else}
                  <textarea
                    rows="5"
                    placeholder="Leave a comment (Markdown)"
                    bind:value={commentDraft}
                    onkeydown={(e) => e.key === "Enter" && (e.ctrlKey || e.metaKey) && commentDraft.trim() && sendComment()}
                  ></textarea>
                {/if}
                <div class="actions">
                  <span class="dim small">Ctrl+Enter to send</span>
                  <span class="spacer"></span>
                  {#if it.state !== "merged"}
                    {#if isOpen}
                      <button disabled={!!working} onclick={() => sendComment("closed")}>
                        <Icon name={isPull ? "x" : "issueClosed"} size={13} />
                        {working === "state" ? "Closing…" : commentDraft.trim() ? `Close with comment` : `Close ${noun}`}
                      </button>
                    {:else}
                      <button disabled={!!working} onclick={() => sendComment("open")}>
                        {working === "state" ? "Reopening…" : commentDraft.trim() ? "Reopen with comment" : `Reopen ${noun}`}
                      </button>
                    {/if}
                  {/if}
                  <button class="primary" disabled={!!working || !commentDraft.trim()} onclick={() => sendComment()}>
                    {working === "comment" ? "Sending…" : "Comment"}
                  </button>
                </div>
                {#if actionError}<p class="err">{actionError}</p>{/if}
              </div>
            </div>

            <aside class="d-side">
              <div class="side-block">
                <div class="side-title">
                  <span>Labels</span>
                  <span class="spacer"></span>
                  {#if !labelsOpen}
                    <button class="ghost tiny" title="Edit labels" aria-label="Edit labels" onclick={openLabels}><Icon name="edit" size={12} /></button>
                  {/if}
                </div>
                {#if labelsOpen}
                  <div class="label-picker">
                    {#if !repoLabels}
                      <p class="dim small">Loading…</p>
                    {:else if !repoLabels.length}
                      <p class="dim small">This repository has no labels.</p>
                    {:else}
                      {#each repoLabels as l (l.name)}
                        <label class="pick">
                          <input type="checkbox" checked={labelDraft.has(l.name)} onchange={() => toggleLabel(l.name)} />
                          <span class="label" style={labelStyle(l)}>{l.name}</span>
                        </label>
                      {/each}
                    {/if}
                    <div class="actions">
                      <span class="spacer"></span>
                      <button class="ghost tiny-btn" onclick={() => (labelsOpen = false)}>Cancel</button>
                      <button class="primary tiny-btn" disabled={!!working || !repoLabels} onclick={saveLabels}>Apply</button>
                    </div>
                  </div>
                {:else if it.labels.length}
                  <div class="labels">
                    {#each it.labels as l (l.name)}<span class="label" style={labelStyle(l)}>{l.name}</span>{/each}
                  </div>
                {:else}
                  <p class="dim small">None</p>
                {/if}
              </div>
              <div class="side-block">
                <div class="side-title"><span>Assignees</span></div>
                {#each it.assignees as a (a.login)}
                  <div class="person">{@render avatar(a)}<span>{a.login}</span></div>
                {:else}
                  <p class="dim small">Nobody</p>
                {/each}
              </div>
              <div class="side-block">
                <div class="side-title"><span>Activity</span></div>
                <p class="small dim">Updated <span title={fullDate(it.updatedAt)}>{when(it.updatedAt)}</span></p>
                <p class="small dim">{detail.comments.length} comment{detail.comments.length === 1 ? "" : "s"}</p>
              </div>
            </aside>
          </div>
        </div>
      {:else if detailLoading}
        <div class="center dim">Loading…</div>
      {:else if pending.length && selected === null}
        <div class="center dim">
          <span class="creating-note"><span class="spin"><Icon name="fetch" size={14} /></span> Creating {noun}…</span>
        </div>
      {:else if detailError}
        <div class="center"><p class="err">{detailError}</p></div>
      {:else}
        <div class="center">
          <div class="empty">
            <Icon name={isPull ? "pr" : "issue"} size={30} stroke={1.5} />
            <p>Select a {noun}</p>
            <p class="dim small">or create a new one to start a conversation with your team.</p>
            <button onclick={startCreate}><Icon name="plus" size={13} /> New {noun}</button>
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
  .tracker {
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
    width: 380px;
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
    padding: 10px 10px 8px;
  }
  .seg {
    display: flex;
    border: 1px solid var(--border);
    border-radius: 6px;
    overflow: hidden;
  }
  .seg button {
    border: none;
    border-radius: 0;
    background: transparent;
    padding: 4px 10px;
    color: var(--text-dim);
    font-weight: 500;
  }
  .seg button + button {
    border-left: 1px solid var(--border);
  }
  .seg button.on {
    background: var(--bg-3);
    color: var(--text);
  }
  .new {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .search {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0 10px 8px;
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
    border: none;
    background: transparent;
    padding: 6px 0;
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

  /* An unfinished new item kept from an earlier visit. */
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
  .wip-badge {
    display: inline-block;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 10.5px;
    line-height: 16px;
    font-weight: 600;
    color: var(--modified);
    border: 1px solid color-mix(in srgb, var(--modified) 55%, transparent);
  }

  /* An item on its way to the host: slides in, then shimmers until it exists. */
  .pending {
    position: relative;
    overflow: hidden;
    animation: arrive 0.25s ease-out;
  }
  .pending .row {
    cursor: default;
    opacity: 0.7;
  }
  .pending .row:hover {
    background: transparent;
  }
  .pending::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, transparent, rgba(255, 255, 255, 0.07), transparent);
    transform: translateX(-100%);
    animation: sweep 1.4s ease-in-out infinite;
    pointer-events: none;
  }
  @keyframes sweep {
    to {
      transform: translateX(100%);
    }
  }
  @keyframes arrive {
    from {
      opacity: 0;
      transform: translateY(-8px);
    }
  }
  .creating-note {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  @media (prefers-reduced-motion: reduce) {
    .pending {
      animation: none;
    }
    .pending::after {
      animation: none;
      transform: none;
      background: rgba(255, 255, 255, 0.04);
    }
    .creating-note .spin {
      animation: none;
    }
  }
  .row-main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .row-title {
    font-weight: 600;
    line-height: 1.35;
    overflow-wrap: anywhere;
  }
  .row-meta {
    font-size: 11px;
    display: flex;
    flex-wrap: wrap;
    gap: 0 4px;
  }
  .branch-mini {
    font-size: 10.5px;
    opacity: 0.85;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    max-width: 100%;
  }
  .row-comments {
    display: flex;
    align-items: center;
    gap: 3px;
    font-size: 11px;
    padding-top: 2px;
  }
  .via {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 12px;
    border-top: 1px solid var(--border);
    font-size: 11px;
  }

  /* ---- state colours ---- */
  .state-ico {
    padding-top: 1px;
  }
  .open {
    color: var(--added);
  }
  .merged,
  .closed-issue {
    color: var(--renamed);
  }
  .closed-pr {
    color: var(--deleted);
  }
  .draft {
    color: var(--text-dim);
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 10px 2px 8px;
    border-radius: 12px;
    font-weight: 600;
    font-size: 12px;
    border: 1px solid currentColor;
    background: color-mix(in srgb, currentColor 14%, transparent);
  }

  .labels {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .label {
    display: inline-block;
    padding: 0 7px;
    border-radius: 10px;
    font-size: 11px;
    line-height: 18px;
    font-weight: 500;
    color: var(--lc, var(--text));
    background: var(--lc-bg, var(--bg-3));
    border: 1px solid var(--lc-border, var(--border));
    white-space: nowrap;
  }

  /* ---- detail ---- */
  .detail-pane {
    flex: 1;
    min-width: 0;
    overflow: auto;
    display: flex;
    flex-direction: column;
  }
  .detail {
    padding: 18px 22px 32px;
    max-width: 1180px;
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
    gap: 6px;
  }
  h2 .num {
    font-weight: 400;
  }
  .title-edit {
    display: flex;
    gap: 6px;
    margin-bottom: 10px;
  }
  .title-input {
    flex: 1;
    font-size: 15px;
    padding: 7px 10px;
  }
  .d-meta {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 6px;
  }
  .branch {
    font-size: 11.5px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-3);
    border: 1px solid var(--border);
  }
  .d-stats {
    display: flex;
    align-items: center;
    gap: 12px;
    margin-top: 10px;
    font-size: 12px;
  }
  .d-stats button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .add {
    color: var(--added);
  }
  .del {
    color: var(--deleted);
  }
  .d-body {
    display: flex;
    gap: 22px;
    align-items: flex-start;
  }
  .conversation {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .post {
    border: 1px solid var(--border);
    background: var(--bg-2);
  }
  .post-head {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 7px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-3);
    font-size: 12px;
  }
  .post-body {
    padding: 12px 14px;
    margin: 0;
  }
  .post-edit {
    padding: 10px;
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
  textarea {
    width: 100%;
    resize: vertical;
    font-family: inherit;
    line-height: 1.5;
  }
  .actions {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 8px;
  }
  .actions button {
    display: inline-flex;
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

  .merge-box {
    border: 1px solid var(--border);
    background: var(--bg-2);
    padding: 12px 14px;
  }
  .merge-box.ok {
    border-color: color-mix(in srgb, var(--added) 45%, var(--border));
  }
  .merge-box.bad {
    border-color: color-mix(in srgb, var(--deleted) 45%, var(--border));
  }
  .merge-status {
    display: flex;
    align-items: center;
    gap: 8px;
    font-weight: 500;
  }
  .merge-box.ok .merge-status :global(svg) {
    color: var(--added);
  }
  .merge-box.bad .merge-status :global(svg) {
    color: var(--deleted);
  }
  .merge-actions {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-top: 10px;
    flex-wrap: wrap;
  }
  .merge-actions button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  select {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 4px 6px;
  }

  .composer {
    border: 1px solid var(--border);
    background: var(--bg-2);
    padding: 0 10px 10px;
  }
  .composer-tabs {
    display: flex;
    gap: 2px;
    margin: 0 -10px 10px;
    border-bottom: 1px solid var(--border);
    padding: 0 6px;
  }
  .composer-tabs button {
    border: none;
    border-radius: 0;
    background: none;
    padding: 7px 10px;
    color: var(--text-dim);
    font-weight: 600;
    border-bottom: 2px solid transparent;
    margin-bottom: -1px;
  }
  .composer-tabs button.on {
    color: var(--text);
    border-bottom-color: var(--accent);
  }
  .preview {
    min-height: 110px;
    padding: 6px 4px;
  }

  .d-side {
    width: 230px;
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 4px;
    position: sticky;
    top: 0;
  }
  .side-block {
    padding: 4px 0 12px;
    border-bottom: 1px solid var(--border);
  }
  .side-block p {
    margin: 4px 0 0;
  }
  .side-title {
    display: flex;
    align-items: center;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-dim);
    margin-bottom: 6px;
    min-height: 22px;
  }
  .label-picker {
    display: flex;
    flex-direction: column;
    gap: 4px;
    max-height: 320px;
    overflow: auto;
  }
  .pick {
    display: flex;
    align-items: center;
    gap: 6px;
    cursor: pointer;
  }
  .tiny-btn {
    padding: 2px 8px;
    font-size: 12px;
  }
  .person {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 2px 0;
  }

  /* ---- create ---- */
  .create {
    padding: 18px 22px 32px;
    max-width: 860px;
    width: 100%;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .create h2 {
    margin-bottom: 4px;
  }
  .branches {
    display: flex;
    align-items: flex-end;
    gap: 10px;
  }
  .branches label {
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .arrow {
    padding-bottom: 7px;
  }
  .hint {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 0;
    font-size: 12px;
    color: var(--modified);
  }
</style>
