<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import DOMPurify from "dompurify";
  import { marked } from "marked";
  import { onMount } from "svelte";
  import {
    api,
    entryOf,
    errorText,
    relativeTime,
    type AccessView,
    type InviteResult,
    type Readme,
    type RepoInfo,
    type RepoStats,
    type Role,
    type TrackerKind,
  } from "./api";
  import Icon from "./Icon.svelte";
  import InvitePicker from "./InvitePicker.svelte";
  import PersonAvatar from "./PersonAvatar.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import {
    identityOn,
    memberAvatar,
    onSettingsChanged,
    settingsApi,
    teamPrefillSection,
    type Invitee,
    type TeamMember,
  } from "./settingsApi";
  import TrackerWidget from "./TrackerWidget.svelte";
  import UpdateBanner from "./UpdateBanner.svelte";

  let {
    info,
    onManageAccounts,
    onOpenTracker,
    onOpenRelease,
  }: {
    info: RepoInfo;
    onManageAccounts: () => void;
    /** Opens the Pull requests / Issues tab; number: item to show, -1 for a new one. */
    onOpenTracker: (kind: TrackerKind, number: number | null) => void;
    /** Opens the Releases tab; id: release to show, NEW_RELEASE for a new one. */
    onOpenRelease: (id: string | null) => void;
  } = $props();

  let readme = $state<Readme | null | undefined>(undefined);
  let stats = $state<RepoStats | null>(null);
  let access = $state<AccessView | null>(null);
  let accessLoading = $state(false);
  let loadError = $state<string | null>(null);

  let inviting = $state(false);
  let invitees = $state<Invitee[]>([]);
  let role = $state<Role>("write");
  let team = $state<TeamMember[]>([]);
  let sending = $state(false);
  let results = $state<InviteResult[]>([]);
  let inviteError = $state<string | null>(null);

  // Reload whenever another repository is opened.
  $effect(() => {
    void info.path;
    load();
  });

  async function load() {
    loadError = null;
    readme = undefined;
    stats = null;
    api.projectReadme().then((r) => (readme = r), (e) => ((readme = null), (loadError = errorText(e))));
    api.repoStats().then((s) => (stats = s), (e) => (loadError = errorText(e)));
    loadAccess();
  }

  function loadTeam() {
    settingsApi.team().then((t) => (team = t), () => {});
  }

  // Settings › Team changed (e.g. "Add to team" from here): pictures and names follow.
  onMount(() => {
    loadTeam();
    const un = onSettingsChanged((what) => what === "team" && loadTeam());
    return () => {
      un.then((f) => f());
    };
  });

  /** The team member behind a login on this project's host. */
  function memberOf(login: string): TeamMember | null {
    const a = access?.account;
    if (!a) return null;
    return team.find((m) => identityOn(m, a)?.username.toLowerCase() === login.toLowerCase()) ?? null;
  }

  /** Login whose removal is running. */
  let removing = $state<string | null>(null);

  async function removePerson(p: AccessView["people"][number]) {
    const who = memberOf(p.login)?.name ?? p.name ?? p.login;
    const ok = await ask(
      p.pending
        ? `Withdraw the invitation for ${who}?`
        : `Remove ${who} from ${access?.repo}? They lose access to the repository on ${access?.host}. You can invite them again later.`,
      { title: p.pending ? "Withdraw invitation" : "Remove from project", kind: "warning", okLabel: p.pending ? "Withdraw" : "Remove", cancelLabel: "Cancel" },
    );
    if (!ok) return;
    removing = p.login;
    inviteError = null;
    try {
      await api.removePerson(p);
      await loadAccess();
    } catch (e) {
      inviteError = `Could not remove ${who}: ${errorText(e)}`;
    } finally {
      removing = null;
    }
  }

  function addToTeam(login: string) {
    const a = access?.account;
    if (a) settingsApi.openSettings(teamPrefillSection({ provider: a.provider, host: a.host, username: login }));
  }

  async function loadAccess() {
    accessLoading = true;
    try {
      access = await api.repoAccess();
    } catch (e) {
      access = null;
      loadError = errorText(e);
    } finally {
      accessLoading = false;
    }
  }

  const html = $derived.by(() => {
    if (!readme) return "";
    if (!readme.markdown) return "";
    const raw = marked.parse(readme.content, { async: false, gfm: true }) as string;
    return DOMPurify.sanitize(raw);
  });

  /** Links in the README open in the system browser, never inside the app. */
  function onReadmeClick(e: MouseEvent) {
    const a = (e.target as HTMLElement).closest("a");
    if (!a) return;
    const href = a.getAttribute("href") ?? "";
    e.preventDefault();
    if (href.startsWith("#")) {
      const id = decodeURIComponent(href.slice(1));
      const el = document.getElementById(id) ?? document.querySelector(`[name="${CSS.escape(id)}"]`);
      el?.scrollIntoView({ behavior: "smooth", block: "start" });
    } else if (/^(https?|mailto):/i.test(href)) {
      openUrl(href).catch(() => {});
    } else if (access?.webUrl && href && !href.includes(":")) {
      // Relative link to a file in the repository: show it on the host.
      const branch = info.headBranch ?? "HEAD";
      const file = href.replace(/^\.?\//, "");
      const prefix = ({ gitlab: "-/blob", gitea: "src/branch", bitbucket: "src" } as Record<string, string>)[access.account?.provider ?? ""] ?? "blob";
      openUrl(`${access.webUrl}/${prefix}/${branch}/${file}`).catch(() => {});
    }
  }

  // GitHub-style heading anchors so in-page links (#installation) work.
  function slug(text: string): string {
    return text.trim().toLowerCase().replace(/[^\p{L}\p{N}\s-]/gu, "").replace(/\s+/g, "-");
  }
  function anchors(node: HTMLElement) {
    const apply = () => {
      for (const h of node.querySelectorAll<HTMLElement>("h1,h2,h3,h4,h5,h6")) {
        if (!h.id) h.id = slug(h.textContent ?? "");
      }
      // Relative images point into the repository, which the page cannot load directly:
      // fetch them from the backend as data URLs (hidden until loaded, and if they can't be).
      for (const img of node.querySelectorAll<HTMLImageElement>("img")) {
        if (img.dataset.repoSrc !== undefined) continue;
        const src = img.getAttribute("src") ?? "";
        if (/^(https?:|data:)/i.test(src)) continue;
        img.dataset.repoSrc = src;
        img.style.visibility = "hidden";
        img.removeAttribute("src");
        // Relative <picture> sources would win over the img and fail to load.
        img.closest("picture")?.querySelectorAll("source").forEach((s) => {
          if (!/^https?:/i.test(s.getAttribute("srcset") ?? "")) s.remove();
        });
        const path = src.split(/[?#]/)[0];
        let decoded = path;
        try {
          decoded = decodeURIComponent(path);
        } catch {}
        if (!path || /^[a-z][a-z0-9+.-]*:/i.test(path) || path.startsWith("//")) {
          img.style.display = "none";
          continue;
        }
        api.readmeImage(decoded.replace(/^\.\//, "")).then(
          (url) => {
            if (url) {
              img.src = url;
              img.style.visibility = "";
            } else img.style.display = "none";
          },
          () => (img.style.display = "none"),
        );
      }
    };
    apply();
    const obs = new MutationObserver(apply);
    obs.observe(node, { childList: true, subtree: true });
    return { destroy: () => obs.disconnect() };
  }

  function formatBytes(n: number): string {
    const units = ["B", "KB", "MB", "GB", "TB"];
    let i = 0;
    while (n >= 1024 && i < units.length - 1) {
      n /= 1024;
      i++;
    }
    return `${n < 10 && i ? n.toFixed(1) : Math.round(n)} ${units[i]}`;
  }
  const fmt = (n: number) => n.toLocaleString();
  function formatDate(seconds: number): string {
    return new Date(seconds * 1000).toLocaleDateString(undefined, { year: "numeric", month: "short", day: "numeric" });
  }

  const members = $derived(access?.people.filter((p) => !p.pending) ?? []);
  const pending = $derived(access?.people.filter((p) => p.pending) ?? []);
  async function invite() {
    if (!invitees.length) return;
    sending = true;
    inviteError = null;
    results = [];
    try {
      results = await api.invitePeople(invitees.map(({ who, role }) => ({ who, role })));
      // Keep the people that failed so they can be corrected.
      const failed = new Set(results.filter((r) => !r.ok).map((r) => r.who.toLowerCase()));
      invitees = invitees.filter((i) => failed.has(i.who.trim().replace(/^@/, "").toLowerCase()));
      if (results.every((r) => r.ok)) inviting = false;
      await loadAccess();
    } catch (e) {
      inviteError = errorText(e);
    } finally {
      sending = false;
    }
  }

</script>

<div class="home">
  <UpdateBanner style="max-width: 1280px; margin: 0 auto 16px" />
  <div class="columns">
    <section class="readme">
      {#if readme === undefined}
        <p class="dim pad">Loading…</p>
      {:else if readme === null}
        <div class="empty">
          <Icon name="book" size={28} stroke={1.5} />
          <p>This project has no README yet.</p>
          <p class="dim small">Add a <span class="mono">README.md</span> to the project folder to describe it for your team.</p>
        </div>
      {:else if readme.markdown}
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <article class="markdown" onclick={onReadmeClick} use:anchors>
          {@html html}
        </article>
      {:else}
        <pre class="plain">{readme.content}</pre>
      {/if}
      {#if readme?.truncated}
        <p class="dim small pad">The README is very long and was cut off.</p>
      {/if}
    </section>

    <aside class="side">
      <TrackerWidget {info} {access} onOpen={onOpenTracker} {onOpenRelease} {onManageAccounts} />

      <section class="card">
        <div class="card-title">
          <Icon name="chart" size={15} />
          <span>Repository</span>
        </div>
        {#if stats}
          <div class="stats">
            <div class="stat"><span class="num">{fmt(stats.commits)}</span><span class="lbl">Commits</span></div>
            <div class="stat"><span class="num">{fmt(stats.contributors)}</span><span class="lbl">Contributors</span></div>
            <div class="stat">
              <span class="num">{fmt(stats.localBranches)}</span>
              <span class="lbl">Branches{#if stats.remoteBranches}<span class="dim"> · {stats.remoteBranches} remote</span>{/if}</span>
            </div>
            <div class="stat"><span class="num">{fmt(stats.tags)}</span><span class="lbl">Tags</span></div>
            <div class="stat"><span class="num">{fmt(stats.files)}</span><span class="lbl">Files</span></div>
            <div class="stat"><span class="num">{formatBytes(stats.sizeBytes)}</span><span class="lbl">Tracked size</span></div>
          </div>
          {#if stats.lastCommit}
            <dl class="facts">
              <dt>Last commit</dt>
              <dd title={formatDate(stats.lastCommit)}>{relativeTime(stats.lastCommit)}</dd>
              {#if stats.firstCommit}
                <dt>Started</dt>
                <dd>{formatDate(stats.firstCommit)}</dd>
              {/if}
            </dl>
          {/if}
          {#if stats.topContributors.length}
            <div class="sub">Top contributors</div>
            <ul class="contributors">
              {#each stats.topContributors as c (c.email + c.name)}
                {@const share = stats.commits ? c.commits / stats.commits : 0}
                <li title={c.email}>
                  <span class="cname">{c.name || c.email}</span>
                  <span class="bar"><span style:width="{Math.max(share * 100, 2)}%"></span></span>
                  <span class="dim count">{fmt(c.commits)}</span>
                </li>
              {/each}
            </ul>
          {/if}
        {:else}
          <p class="dim pad">Counting…</p>
        {/if}
      </section>

      <section class="card">
        <div class="card-title">
          <Icon name="users" size={15} />
          <span>People with access</span>
          <span class="spacer"></span>
          {#if access?.webUrl}
            <button class="ghost tiny" title="Open on {access.host}" onclick={() => openUrl(access!.webUrl!)}>
              <Icon name="external" size={13} />
            </button>
          {/if}
          <button class="ghost tiny" title="Reload" disabled={accessLoading} onclick={loadAccess}>
            <span class:spin={accessLoading}><Icon name="fetch" size={13} /></span>
          </button>
        </div>

        {#if !access}
          <p class="dim pad">{accessLoading ? "Asking the host…" : "Could not load."}</p>
        {:else if access.status === "noRemote"}
          <p class="dim pad">This project is not on a git host yet. Add a remote to share it with others.</p>
        {:else if access.status === "noAccount"}
          <div class="pad">
            <p class="dim">
              {#if access.account}
                {access.account.label} has no token, so werk. cannot ask {access.host} who has access.
              {:else}
                No git account for <span class="mono">{access.host}</span> is connected.
              {/if}
            </p>
            <button onclick={onManageAccounts}>Manage git accounts</button>
          </div>
        {:else if access.status === "unsupported"}
          <p class="dim pad">werk. cannot list members on generic git servers.</p>
        {:else}
          {#if access.account}
            <div class="via dim small">
              <ProviderIcon name={entryOf(access.account).icons[0]} size={12} />
              <span class="mono">{access.repo}</span>
              <span>· via {access.account.label}</span>
            </div>
          {/if}

          {#if access.status === "error"}
            <p class="err pad">{access.error}</p>
          {:else}
            <ul class="people">
              {#each members as p (p.login)}
                {@render person(p)}
              {:else}
                <li class="dim">Nobody listed.</li>
              {/each}
            </ul>
            {#if pending.length}
              <div class="sub">Invited</div>
              <ul class="people">
                {#each pending as p (p.login)}
                  {@render person(p)}
                {/each}
              </ul>
            {/if}
          {/if}

          {#if access.canInvite}
            {#if inviting && access.account}
              <div class="invite">
                <InvitePicker
                  account={access.account}
                  {team}
                  bind:invitees
                  bind:defaultRole={role}
                  exclude={access.people.map((p) => p.login)}
                  compact
                  autofocus
                  disabled={sending}
                />
                <div class="row">
                  <span class="spacer"></span>
                  <button class="ghost" onclick={() => ((inviting = false), (results = []), (invitees = []))}>Cancel</button>
                  <button class="primary" disabled={sending || !invitees.length} onclick={invite}>
                    {sending ? "Inviting…" : invitees.length > 1 ? `Invite ${invitees.length}` : "Invite"}
                  </button>
                </div>
              </div>
            {:else}
              <button class="add" onclick={() => ((inviting = true), (inviteError = null))}>
                <Icon name="plus" size={14} /> Add people
              </button>
            {/if}
          {:else if access.account}
            <p class="dim small pad">Invite people on the {entryOf(access.account).label} website.</p>
          {/if}
          {#if inviteError}<p class="err pad">{inviteError}</p>{/if}
          {#if results.length}
            <ul class="results">
              {#each results as r (r.who)}
                <li class:ok={r.ok} class:bad={!r.ok}>
                  <Icon name={r.ok ? "check" : "alert"} size={13} />
                  <span><b>{r.who}</b> – {r.message}</span>
                </li>
              {/each}
            </ul>
          {/if}
        {/if}
      </section>

      {#if loadError}<p class="err">{loadError}</p>{/if}
    </aside>
  </div>
</div>

{#snippet person(p: AccessView["people"][number])}
  {@const m = memberOf(p.login)}
  {@const label = m?.name ?? p.name ?? p.login}
  <li class:pending={p.pending}>
    <PersonAvatar url={(m && memberAvatar(m)) || p.avatarUrl} name={label} size={28} />
    <span class="who">
      {#if p.webUrl}
        <button class="link" onclick={() => openUrl(p.webUrl!)}>{label}</button>
      {:else}
        <span>{label}</span>
      {/if}
      {#if label !== p.login}<span class="dim small">{p.login}</span>{/if}
    </span>
    {#if !m && !p.login.includes("@")}
      <button class="ghost tiny add-team" title="Add {p.login} to Settings › Team" onclick={() => addToTeam(p.login)}>
        <Icon name="users" size={12} />
      </button>
    {/if}
    {#if p.role}<span class="role">{p.role}</span>{/if}
    {#if p.removable && access?.account && p.login.toLowerCase() !== access.account.username.toLowerCase()}
      <button
        class="ghost tiny remove"
        class:busy={removing === p.login}
        title={p.pending ? `Withdraw the invitation for ${p.login}` : `Remove ${p.login} from this project`}
        disabled={!!removing}
        onclick={() => removePerson(p)}
      >
        {#if removing === p.login}<span class="spin"><Icon name="fetch" size={12} /></span>{:else}<Icon name="x" size={12} />{/if}
      </button>
    {:else if access?.canInvite}
      <!-- Same width as the remove button, so the role badges line up. -->
      <span class="remove-slot"></span>
    {/if}
  </li>
{/snippet}

<style>
  .home {
    height: 100%;
    /* Lets .side size itself to the visible height (100cqh). */
    container-type: size;
    overflow-x: hidden;
    overflow-y: auto;
    padding: 18px 22px 32px;
  }
  .columns {
    display: flex;
    gap: 16px;
    align-items: flex-start;
    max-width: 1280px;
    margin: 0 auto;
  }
  .card {
    border: 1px solid var(--border);
    border-radius: 0;
    background: var(--bg-2);
    min-width: 0;
  }
  .card-title {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
    font-weight: 600;
    color: var(--text);
  }
  .card-title :global(svg) {
    color: var(--text-dim);
  }
  .spacer {
    flex: 1;
  }
  .pad {
    padding: 10px 14px;
    margin: 0;
  }
  .small {
    font-size: 11px;
  }
  .readme {
    flex: 1;
    /* Without this the flex item grows to its widest line (code blocks, long links)
       and pushes the page sideways. */
    min-width: 0;
  }
  .side {
    width: 330px;
    flex: none;
    display: flex;
    flex-direction: column;
    gap: 16px;
    position: sticky;
    top: 0;
    /* Sticky alone lets the column run past the window bottom, out of reach:
       cap it at the visible height of .home (minus its padding) and scroll it. */
    max-height: calc(100cqh - 50px);
    overflow-y: auto;
    overscroll-behavior: contain;
    scrollbar-width: thin;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 4px;
    padding: 48px 20px;
    color: var(--text-dim);
    text-align: center;
  }
  .empty p {
    margin: 4px 0 0;
  }
  .empty p:first-of-type {
    color: var(--text);
  }
  .plain {
    margin: 0;
    padding: 16px 20px;
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    font-family: var(--mono);
    font-size: 12px;
    line-height: 1.6;
  }

  /* Shared markdown styles live in app.css. */
  .markdown {
    padding: 0 8px 24px 0;
    overflow-wrap: anywhere;
  }
  /* Wrap code blocks instead of scrolling sideways. */
  .markdown :global(pre),
  .markdown :global(pre code) {
    white-space: pre-wrap;
    overflow-wrap: anywhere;
  }
  .markdown :global(table) {
    max-width: 100%;
  }

  /* ---- stats ---- */
  .stats {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 1px;
    background: var(--border);
    border-bottom: 1px solid var(--border);
  }
  .stat {
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 10px 14px;
    background: var(--bg-2);
  }
  .num {
    font-size: 18px;
    font-weight: 700;
    font-variant-numeric: tabular-nums;
  }
  .lbl {
    font-size: 11px;
    color: var(--text-dim);
  }
  .facts {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 4px 12px;
    margin: 0;
    padding: 10px 14px;
    font-size: 12px;
  }
  .facts dt {
    color: var(--text-dim);
  }
  .facts dd {
    margin: 0;
    text-align: right;
  }
  .sub {
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-dim);
    padding: 8px 14px 4px;
  }
  .contributors {
    list-style: none;
    margin: 0;
    padding: 0 14px 12px;
  }
  .contributors li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 70px 36px;
    align-items: center;
    gap: 8px;
    padding: 3px 0;
    font-size: 12px;
  }
  .cname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bar {
    height: 5px;
    border-radius: 0;
    background: var(--bg-3);
    overflow: hidden;
  }
  .bar span {
    display: block;
    height: 100%;
    background: var(--text-dim);
    border-radius: 0;
  }
  .count {
    text-align: right;
    font-variant-numeric: tabular-nums;
  }

  /* ---- people ---- */
  .tiny {
    padding: 3px 5px;
    display: grid;
    place-items: center;
    color: var(--text-dim);
  }
  .tiny:hover:not(:disabled) {
    color: var(--text);
  }
  .via {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 8px 14px 2px;
    overflow: hidden;
    white-space: nowrap;
  }
  .via .mono {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .people {
    list-style: none;
    margin: 0;
    padding: 6px 8px;
  }
  .people li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 5px 6px;
    border-radius: 0;
  }
  .people li:hover {
    background: var(--bg-3);
  }
  .people li.pending {
    opacity: 0.7;
  }
  .add-team,
  .remove {
    opacity: 0;
  }
  .people li:hover .add-team,
  .people li:hover .remove,
  .add-team:focus-visible,
  .remove:focus-visible,
  .remove.busy {
    opacity: 1;
  }
  .remove,
  .remove-slot {
    width: 22px;
    flex: none;
  }
  .remove:hover:not(:disabled) {
    color: var(--deleted);
  }
  .who {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    line-height: 1.3;
  }
  .who > * {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .link {
    padding: 0;
    border: none;
    background: none;
    text-align: left;
    font-weight: 500;
  }
  .link:hover {
    text-decoration: underline;
  }
  .role {
    font-size: 10px;
    padding: 1px 7px;
    border-radius: 0;
    border: 1px solid var(--border);
    color: var(--text-dim);
    text-transform: capitalize;
    white-space: nowrap;
  }
  .add {
    border-radius: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    width: calc(100% - 28px);
    margin: 4px 14px 14px;
    padding: 6px 10px;
    border-style: dashed;
    background: transparent;
    color: var(--text-dim);
  }
  .add:hover:not(:disabled) {
    color: var(--text);
    background: var(--accent-soft);
  }
  .invite {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 4px 14px 14px;
  }
  .invite .row {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .results {
    list-style: none;
    margin: 0;
    padding: 0 14px 12px;
    font-size: 12px;
  }
  .results li {
    display: flex;
    gap: 6px;
    align-items: flex-start;
    padding: 2px 0;
  }
  .results li :global(svg) {
    margin-top: 2px;
  }
  .ok {
    color: var(--added);
  }
  .bad {
    color: var(--deleted);
  }
  .err {
    color: #ffb4b0;
    font-size: 12px;
    white-space: pre-wrap;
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

  @media (max-width: 900px) {
    .columns {
      flex-direction: column-reverse;
      align-items: stretch;
    }
    .side {
      width: auto;
      position: static;
    }
  }
</style>
