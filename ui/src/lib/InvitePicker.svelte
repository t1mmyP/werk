<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { entryOf, type Account, type Role } from "./api";
  import Icon from "./Icon.svelte";
  import PersonAvatar from "./PersonAvatar.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import {
    fitRole,
    inviteHandle,
    memberAvatar,
    rolesFor,
    settingsApi,
    teamPrefillSection,
    type HostUser,
    type Invitee,
    type TeamMember,
  } from "./settingsApi";

  /**
   * "Invite people" of the New project dialog: people from Settings › Team who
   * have an account on the chosen host, plus anyone typed in by username.
   */
  let {
    account,
    team,
    invitees = $bindable(),
    defaultRole = $bindable(),
    exclude = [],
    compact = false,
    disabled = false,
    autofocus = false,
  }: {
    account: Account;
    team: TeamMember[];
    invitees: Invitee[];
    defaultRole: Role;
    /** Usernames that already have access: not offered again. */
    exclude?: string[];
    /** Narrow layout for the project home page's side column. */
    compact?: boolean;
    disabled?: boolean;
    /** Focus the search field when shown (e.g. after "Add people"). */
    autofocus?: boolean;
  } = $props();
  const excluded = $derived(new Set(exclude.map((e) => e.toLowerCase())));

  type Lookup = "loading" | "missing" | "unknown" | HostUser;

  let query = $state("");
  let open = $state(false);
  let highlight = $state(0);
  let wrap = $state<HTMLDivElement | null>(null);
  let input = $state<HTMLInputElement | null>(null);
  let pos = $state<{ left: number; width: number; top?: number; bottom?: number; maxHeight: number }>({ left: 0, width: 0, maxHeight: 300 });
  /** Host lookups of typed usernames, per `host|username`. */
  let lookups = $state<Record<string, Lookup>>({});

  const roles = $derived(rolesFor(account.provider));
  const roleLabel = (r: Role) => roles.find((x) => x.id === r)?.label ?? r;
  const isEmail = (who: string) => who.includes("@");
  const key = (who: string) => `${account.host}|${who.toLowerCase()}`;

  /** Team members reachable through this account, with the handle to invite them by. */
  const reachable = $derived(
    team.flatMap((m) => {
      const h = inviteHandle(m, account);
      return h ? [{ member: m, ...h }] : [];
    }),
  );
  const unreachableCount = $derived(team.length - reachable.length);

  function memberFor(who: string) {
    return reachable.find((r) => r.who.toLowerCase() === who.toLowerCase()) ?? null;
  }
  const added = (who: string) => invitees.some((i) => i.who.toLowerCase() === who.toLowerCase());

  const q = $derived(query.trim().replace(/^@/, ""));
  const matches = $derived(
    reachable.filter((r) => {
      if (added(r.who) || excluded.has(r.who.toLowerCase())) return false;
      if (!q) return true;
      const needle = q.toLowerCase();
      return (
        r.member.name.toLowerCase().includes(needle) ||
        r.who.toLowerCase().includes(needle) ||
        r.member.emails.some((e) => e.toLowerCase().includes(needle))
      );
    }),
  );
  /** Typed text that is not a team member's handle: offer it as a username/email. */
  const custom = $derived(
    q && !added(q) && !excluded.has(q.toLowerCase()) && !memberFor(q) && (!isEmail(q) || account.provider === "gitlab") && !/\s/.test(q) ? q : null,
  );
  const options = $derived<({ type: "member"; who: string } | { type: "custom"; who: string })[]>([
    ...matches.map((m) => ({ type: "member" as const, who: m.who })),
    ...(custom ? [{ type: "custom" as const, who: custom }] : []),
  ]);

  // The provider changed (other account): keep roles valid there.
  $effect(() => {
    const p = account.provider;
    if (fitRole(defaultRole, p) !== defaultRole) defaultRole = fitRole(defaultRole, p);
    if (invitees.some((i) => fitRole(i.role, p) !== i.role)) {
      invitees = invitees.map((i) => ({ ...i, role: fitRole(i.role, p) }));
    }
  });

  // Adding someone moves the search field down: keep the list attached to it.
  $effect(() => {
    void invitees.length;
    if (untrack(() => open)) requestAnimationFrame(place);
  });

  $effect(() => {
    void options.length;
    if (highlight >= options.length) highlight = Math.max(0, options.length - 1);
  });

  // Look the typed username up on the host (debounced) for picture and name.
  $effect(() => {
    const who = custom;
    if (!who || isEmail(who) || lookups[key(who)]) return;
    const t = setTimeout(() => lookupUser(who), 350);
    return () => clearTimeout(t);
  });

  // Added people that are not in the team: look them up once, too.
  $effect(() => {
    for (const i of invitees) {
      if (!memberFor(i.who) && !isEmail(i.who) && !lookups[key(i.who)]) lookupUser(i.who);
    }
  });

  async function lookupUser(who: string) {
    const k = key(who);
    lookups = { ...lookups, [k]: "loading" };
    try {
      const r = await settingsApi.lookupHostUser(account.provider, account.host, who, account.id);
      lookups = { ...lookups, [k]: r.user ?? (r.checked ? "missing" : "unknown") };
    } catch {
      lookups = { ...lookups, [k]: "unknown" };
    }
  }

  function add(who: string) {
    const m = memberFor(who);
    const user = lookups[key(who)];
    const name = m ? m.who : typeof user === "object" ? user.username : who;
    if (!added(name)) invitees = [...invitees, { who: name, role: defaultRole }];
    query = "";
    highlight = 0;
    input?.focus();
  }

  function removeAt(i: number) {
    invitees = invitees.filter((_, j) => j !== i);
  }

  function setRole(i: number, role: Role) {
    invitees = invitees.map((x, j) => (j === i ? { ...x, role } : x));
  }

  function addToTeam(who: string) {
    settingsApi.openSettings(teamPrefillSection({ provider: account.provider, host: account.host, username: who }));
  }

  function place() {
    if (!wrap) return;
    const r = wrap.getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 12;
    const above = r.top - 12;
    if (below >= 220 || below >= above) {
      pos = { left: r.left, width: r.width, top: r.bottom + 4, maxHeight: Math.max(120, Math.min(340, below)) };
    } else {
      pos = { left: r.left, width: r.width, bottom: window.innerHeight - r.top + 4, maxHeight: Math.min(340, above) };
    }
  }

  function show() {
    open = true;
    place();
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "ArrowDown") {
      e.preventDefault();
      if (!open) show();
      else highlight = Math.min(options.length - 1, highlight + 1);
    } else if (e.key === "ArrowUp") {
      e.preventDefault();
      highlight = Math.max(0, highlight - 1);
    } else if (e.key === "Enter" || e.key === "," || e.key === "Tab") {
      const o = options[highlight];
      if (o && (open || e.key !== "Tab") && (q || e.key === "Enter")) {
        e.preventDefault();
        add(o.who);
      }
    } else if (e.key === "Backspace" && !query && invitees.length) {
      removeAt(invitees.length - 1);
    } else if (e.key === "Escape" && open) {
      // Keep the dialog open: only close the list.
      e.stopPropagation();
      open = false;
    } else if (!open) {
      show();
    }
  }

  /** Pasting "alex, sam" adds both. */
  function onPaste(e: ClipboardEvent) {
    const text = e.clipboardData?.getData("text") ?? "";
    const parts = text.split(/[\s,;]+/).map((p) => p.trim().replace(/^@/, "")).filter(Boolean);
    if (parts.length < 2) return;
    e.preventDefault();
    for (const p of parts) add(p);
  }

  onMount(() => {
    if (autofocus) requestAnimationFrame(() => input?.focus());
    const reposition = () => open && place();
    window.addEventListener("resize", reposition);
    window.addEventListener("scroll", reposition, true);
    return () => {
      window.removeEventListener("resize", reposition);
      window.removeEventListener("scroll", reposition, true);
    };
  });
</script>

<div class="picker" class:compact>
  {#if invitees.length}
    <ul class="list">
      {#each invitees as inv, i (inv.who)}
        {@const m = memberFor(inv.who)}
        {@const user = lookups[key(inv.who)]}
        <li>
          {#if m}
            <PersonAvatar url={memberAvatar(m.member)} name={m.member.name} size={30} />
            <span class="text grow">
              <span class="name">{m.member.name}</span>
              <span class="dim small handle">
                {#if m.viaEmail}{inv.who} · invitation by email{:else}<ProviderIcon name={entryOf(account).icons[0]} size={10} mono /> {inv.who}{/if}
              </span>
            </span>
          {:else}
            <PersonAvatar url={typeof user === "object" ? user.avatarUrl : null} name={typeof user === "object" ? user.name || user.username : inv.who} size={30} />
            <span class="text grow">
              <span class="name">
                {typeof user === "object" && user.name ? user.name : inv.who}
                <span class="tag">not in team</span>
              </span>
              <span class="dim small handle">
                {#if isEmail(inv.who)}invitation by email
                {:else}
                  <ProviderIcon name={entryOf(account).icons[0]} size={10} mono /> {inv.who}
                  {#if user === "missing"}<span class="bad"> · no such user on {account.host}</span>
                  {:else if user === "loading"} · checking…{/if}
                {/if}
              </span>
            </span>
            {#if !isEmail(inv.who) && user !== "missing"}
              <button class="ghost add-team" title="Add {inv.who} to Settings › Team (opens the settings window)" onclick={() => addToTeam(inv.who)}>
                <Icon name="users" size={13} />{#if !compact} Add to team{/if}
              </button>
            {/if}
          {/if}
          <select class="role" value={inv.role} title={roles.find((r) => r.id === inv.role)?.hint} onchange={(e) => setRole(i, e.currentTarget.value as Role)}>
            {#each roles as r (r.id)}<option value={r.id}>{r.label}</option>{/each}
          </select>
          <button class="ghost x" title="Remove" onclick={() => removeAt(i)}>×</button>
        </li>
      {/each}
    </ul>
  {/if}

  <div class="input-row">
    <div class="input-wrap" bind:this={wrap} class:focus={open}>
      <Icon name="search" size={14} />
      <input
        bind:this={input}
        {disabled}
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        {...{ autocorrect: "off" }}
        bind:value={query}
        placeholder={compact
          ? `Name or ${account.provider === "gitlab" ? "username / email" : "username"}…`
          : reachable.length
          ? `Add people from your team or type a ${account.provider === "gitlab" ? "username or email" : "username"}…`
          : `Type a ${account.provider === "gitlab" ? "username or email address" : "username"} on ${account.host}…`}
        onfocus={show}
        onclick={show}
        onblur={() => (open = false)}
        oninput={() => {
          highlight = 0;
          if (!open) show();
        }}
        onkeydown={onKey}
        onpaste={onPaste}
      />
    </div>
    <label class="default-role" title="Access level for people you add next">
      <span class="dim small">Access</span>
      <select bind:value={defaultRole}>
        {#each roles as r (r.id)}<option value={r.id}>{r.label}</option>{/each}
      </select>
    </label>
  </div>
  <p class="hint dim small"><b>{roleLabel(defaultRole)}:</b> {roles.find((r) => r.id === defaultRole)?.hint}.</p>
</div>

{#if open && (options.length || unreachableCount || !team.length)}
  <div
    class="dropdown"
    role="listbox"
    tabindex="-1"
    style:left="{pos.left}px"
    style:width="{pos.width}px"
    style:top={pos.top !== undefined ? `${pos.top}px` : undefined}
    style:bottom={pos.bottom !== undefined ? `${pos.bottom}px` : undefined}
    style:max-height="{pos.maxHeight}px"
    onmousedown={(e) => e.preventDefault()}
  >
    {#if matches.length}
      <div class="group">Team · on {account.host}</div>
      {#each matches as r, i (r.member.id)}
        <button
          class="option"
          class:hl={highlight === i}
          role="option"
          aria-selected={highlight === i}
          onmouseenter={() => (highlight = i)}
          onclick={() => add(r.who)}
        >
          <PersonAvatar url={memberAvatar(r.member)} name={r.member.name} size={30} />
          <span class="text grow">
            <span class="name">{r.member.name}</span>
            <span class="dim small handle">
              {#if r.viaEmail}{r.who} · by email{:else}<ProviderIcon name={entryOf(account).icons[0]} size={10} mono /> {r.who}{/if}
              {#if r.member.note} · {r.member.note}{/if}
            </span>
          </span>
          {#if r.member.identities.length > 1}
            <span class="others" title="Also on {r.member.identities.map((x) => x.host).join(', ')}">
              {#each r.member.identities.slice(0, 4) as x}<ProviderIcon name={entryOf(x).icons[0]} size={11} />{/each}
            </span>
          {/if}
        </button>
      {/each}
    {/if}

    {#if custom}
      {@const user = lookups[key(custom)]}
      <div class="group">Not in your team</div>
      <button
        class="option"
        class:hl={highlight === matches.length}
        role="option"
        aria-selected={highlight === matches.length}
        onmouseenter={() => (highlight = matches.length)}
        onclick={() => add(custom!)}
      >
        {#if typeof user === "object"}
          <PersonAvatar url={user.avatarUrl} name={user.name || user.username} size={30} />
          <span class="text grow">
            <span class="name">{user.name || user.username}</span>
            <span class="dim small handle"><ProviderIcon name={entryOf(account).icons[0]} size={10} mono /> {user.username} · found on {account.host}</span>
          </span>
        {:else}
          <span class="plus"><Icon name="plus" size={14} /></span>
          <span class="text grow">
            <span class="name">Invite “{custom}”</span>
            <span class="dim small handle">
              {#if isEmail(custom)}Invitation by email
              {:else if user === "loading" || user === undefined}Looking up on {account.host}…
              {:else if user === "missing"}<span class="bad">No user with this name on {account.host}</span>
              {:else}Username on {account.host}{/if}
            </span>
          </span>
        {/if}
        <span class="kbd dim small">↵</span>
      </button>
    {/if}

    {#if !matches.length && !custom && !q && reachable.length && reachable.every((r) => added(r.who) || excluded.has(r.who.toLowerCase()))}
      <div class="empty dim small">Everyone from your team on {account.host} already has access or is added.</div>
    {/if}

    <div class="foot dim small">
      {#if !team.length}
        No team yet – people you add under Settings › Team show up here with picture and name.
      {:else if unreachableCount}
        {unreachableCount} {unreachableCount === 1 ? "person" : "people"} in your team {unreachableCount === 1 ? "has" : "have"} no account on {account.host}.
      {:else}
        Showing people with an account on {account.host}.
      {/if}
      <button class="ghost linkish" onclick={() => settingsApi.openSettings("team")}>Manage team ↗</button>
    </div>
  </div>
{/if}

<style>
  .grow {
    flex: 1;
    min-width: 0;
  }
  .picker {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .list li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 6px 6px 8px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg);
  }
  .text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .name {
    font-weight: 600;
    display: flex;
    align-items: center;
    gap: 6px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .handle {
    display: flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .small {
    font-size: 11px;
  }
  .tag {
    font-size: 10px;
    font-weight: 500;
    color: var(--modified);
    border: 1px solid color-mix(in srgb, var(--modified) 40%, transparent);
    border-radius: 4px;
    padding: 0 5px;
  }
  .bad {
    color: var(--deleted);
  }
  .add-team {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    padding: 4px 8px;
    white-space: nowrap;
  }
  .role {
    width: 120px;
    flex: none;
    padding: 4px 6px;
    font-size: 12px;
  }
  .x {
    padding: 2px 8px;
    font-size: 15px;
    line-height: 1;
  }
  .compact .list li {
    flex-wrap: wrap;
    border-radius: 0;
    gap: 8px;
  }
  .compact .role {
    width: 96px;
  }
  .compact .input-row {
    flex-wrap: wrap;
  }
  .compact .input-wrap,
  .compact .list li,
  .compact select {
    border-radius: 0;
  }
  .compact .default-role {
    margin-left: auto;
  }
  .input-row {
    display: flex;
    gap: 10px;
    align-items: center;
  }
  .input-wrap {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg);
    color: var(--text-dim);
  }
  .input-wrap.focus {
    border-color: var(--border-hover);
  }
  .input-wrap input {
    flex: 1;
    border: none;
    background: transparent;
    padding: 8px 0;
    outline: none;
    color: var(--text);
    font-size: 13px;
  }
  .default-role {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .default-role select {
    padding: 6px 8px;
  }
  .hint {
    margin: 0;
  }
  .dropdown {
    position: fixed;
    z-index: 100;
    overflow: auto;
    background: var(--bg-2);
    border: 1px solid var(--border-hover);
    border-radius: 8px;
    box-shadow: 0 12px 40px rgba(0, 0, 0, 0.55);
    padding: 4px;
  }
  .group {
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-dim);
    padding: 8px 8px 4px;
  }
  .option {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
    background: transparent;
    border-color: transparent;
    padding: 6px 8px;
    border-radius: 6px;
  }
  .option.hl {
    background: var(--selection);
  }
  .others {
    display: inline-flex;
    gap: 3px;
    opacity: 0.8;
  }
  .plus {
    width: 30px;
    height: 30px;
    flex: none;
    border-radius: 50%;
    border: 1px dashed var(--border-hover);
    display: grid;
    place-items: center;
    color: var(--text-dim);
  }
  .kbd {
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 0 5px;
  }
  .empty {
    padding: 10px 8px;
  }
  .foot {
    display: flex;
    align-items: center;
    gap: 8px;
    justify-content: space-between;
    border-top: 1px solid var(--border);
    margin-top: 4px;
    padding: 8px 8px 4px;
  }
</style>
