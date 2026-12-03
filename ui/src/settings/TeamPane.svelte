<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount, untrack } from "svelte";
  import { api, entryOf, errorText, PROVIDERS, type Account, type Provider } from "../lib/api";
  import Icon from "../lib/Icon.svelte";
  import PersonAvatar from "../lib/PersonAvatar.svelte";
  import ProviderIcon from "../lib/ProviderIcon.svelte";
  import {
    announceSettingsChanged,
    knownProjectPaths,
    memberAvatar,
    sameHost,
    settingsApi,
    type Candidate,
    type ScanResult,
    type TeamIdentity,
    type TeamMember,
    type TeamPrefill,
  } from "../lib/settingsApi";

  /** Set when the "New project" dialog asks to add someone it does not know yet. */
  let { prefill = null }: { prefill?: TeamPrefill | null } = $props();

  let team = $state<TeamMember[]>([]);
  let accounts = $state<Account[]>([]);
  let selectedId = $state<string | null>(null);
  let draft = $state<TeamMember | null>(null);
  let emailsText = $state("");
  let busy = $state(false);
  let message = $state<{ ok: boolean; text: string } | null>(null);
  /** After saving a prefilled person: offer to close the window. */
  let addedFromPrefill = $state(false);

  // Prefill: a new person, or the account added to someone already in the team.
  let active = $state<TeamPrefill | null>(null);
  let prefillMode = $state<"new" | "existing">("new");
  let existingId = $state<string | null>(null);
  let prefillIdentity = $state<TeamIdentity | null>(null);

  // "Add git account" row.
  let newProvider = $state<Provider>("github");
  let newHost = $state("");
  let newUsername = $state("");
  let adding = $state(false);

  let fileInput = $state<HTMLInputElement | null>(null);

  // "Scan projects": people with access to the known projects.
  let view = $state<"edit" | "scan">("edit");
  let scanning = $state(false);
  let scan = $state<ScanResult | null>(null);
  let scanError = $state<string | null>(null);
  let picked = $state<Record<string, boolean>>({});
  /** Per candidate: "new" or the id of the team member to add the account to. */
  let targets = $state<Record<string, string>>({});
  let showKnown = $state(false);
  const ckey = (c: Candidate) => `${c.provider}|${c.host}|${c.username.toLowerCase()}`;
  const shownCandidates = $derived(scan?.candidates.filter((c) => showKnown || !c.memberId) ?? []);
  const knownCount = $derived(scan?.candidates.filter((c) => c.memberId).length ?? 0);
  const pickedList = $derived(shownCandidates.filter((c) => !c.memberId && picked[ckey(c)]));

  const sameIdentity = (x: TeamIdentity, i: TeamIdentity) =>
    x.provider === i.provider && sameHost(x.host, i.host) && x.username.toLowerCase() === i.username.toLowerCase();
  /** Someone else in the team who has this account already. */
  const owner = (i: TeamIdentity) => team.find((m) => m.id !== draft?.id && m.identities.some((x) => sameIdentity(x, i)));
  const hostsFor = (p: Provider) => [...new Set(accounts.filter((a) => a.provider === p).map((a) => a.host))];
  const defaultHost = (p: Provider) => hostsFor(p)[0] ?? PROVIDERS.find((x) => x.id === p)?.host ?? "";
  const identityPictures = $derived(draft?.identities.filter((i) => i.avatarUrl) ?? []);

  onMount(() => {
    load();
  });

  // A (new) prefill request, also while the window is already open.
  $effect(() => {
    const p = prefill;
    if (p) untrack(() => startPrefill(p));
  });

  async function load(select?: string) {
    try {
      [team, accounts] = await Promise.all([settingsApi.team(), api.listAccounts()]);
      if (untrack(() => active)) return;
      const id = select ?? selectedId;
      const m = team.find((x) => x.id === id) ?? team[0];
      if (m) edit(m);
      else if (!draft) create();
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    }
  }

  function edit(m: TeamMember) {
    view = "edit";
    active = null;
    addedFromPrefill = false;
    selectedId = m.id;
    draft = structuredClone($state.snapshot(m));
    emailsText = m.emails.join(", ");
    message = null;
    resetAddRow();
  }

  function create(identity?: TeamIdentity) {
    view = "edit";
    selectedId = null;
    draft = { id: "", name: identity?.displayName ?? "", emails: [], avatar: null, identities: identity ? [identity] : [], note: "" };
    emailsText = "";
    message = null;
    resetAddRow();
  }

  function resetAddRow() {
    const p = draft?.identities[0]?.provider ?? accounts[0]?.provider ?? "github";
    newProvider = p === "generic" ? "github" : p;
    newHost = defaultHost(newProvider);
    newUsername = "";
  }

  async function lookup(i: TeamIdentity): Promise<TeamIdentity & { missing?: boolean }> {
    try {
      const r = await settingsApi.lookupHostUser(i.provider, i.host, i.username);
      if (r.user) return { ...i, username: r.user.username, avatarUrl: r.user.avatarUrl, displayName: r.user.name };
      return { ...i, missing: r.checked };
    } catch {
      return i;
    }
  }

  async function startPrefill(p: TeamPrefill) {
    if (!team.length && !accounts.length) await load();
    addedFromPrefill = false;
    message = null;
    active = p;
    const base: TeamIdentity = { provider: p.provider, host: p.host || defaultHost(p.provider), username: p.username };
    const known = team.find((m) => m.identities.some((x) => sameIdentity(x, base)));
    if (known) {
      edit(known);
      message = { ok: true, text: `@${p.username} is already in the team as ${known.name}.` };
      return;
    }
    prefillIdentity = base;
    prefillMode = "new";
    existingId = null;
    create(base);
    const found = await lookup(base);
    if (active !== p) return;
    const { missing, ...identity } = found;
    prefillIdentity = identity;
    if (draft && !draft.id) {
      draft.identities = [identity];
      if (!draft.name.trim()) draft.name = identity.displayName ?? "";
    }
    if (missing) message = { ok: false, text: `There is no user @${p.username} on ${base.host}. Check the spelling before inviting them.` };
  }

  async function addIdentity() {
    if (!draft || !newUsername.trim()) return;
    adding = true;
    message = null;
    const base: TeamIdentity = {
      provider: newProvider,
      host: newHost.trim() || defaultHost(newProvider),
      username: newUsername.trim().replace(/^@/, ""),
    };
    const { missing, ...identity } = await lookup(base);
    adding = false;
    if (draft.identities.some((x) => sameIdentity(x, identity))) {
      message = { ok: false, text: `@${identity.username} is already listed.` };
      return;
    }
    draft.identities = [...draft.identities, identity];
    if (!draft.name.trim() && identity.displayName) draft.name = identity.displayName;
    newUsername = "";
    if (missing) message = { ok: false, text: `There is no user @${identity.username} on ${identity.host}. Added anyway.` };
  }

  function removeIdentity(i: TeamIdentity) {
    if (draft) draft.identities = draft.identities.filter((x) => x !== i);
  }

  async function save() {
    if (!draft) return;
    busy = true;
    message = null;
    try {
      const emails = emailsText.split(/[,;\s]+/).map((e) => e.trim()).filter(Boolean);
      const saved = await settingsApi.saveTeamMember({ ...$state.snapshot(draft), emails });
      const fromPrefill = !!active;
      active = null;
      await load(saved.id);
      await announceSettingsChanged("team");
      addedFromPrefill = fromPrefill;
      message = { ok: true, text: fromPrefill ? `${saved.name} is now in the team.` : "Saved" };
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      busy = false;
    }
  }

  async function addToExisting() {
    const m = team.find((x) => x.id === existingId);
    if (!m || !prefillIdentity) return;
    busy = true;
    message = null;
    try {
      const copy = structuredClone($state.snapshot(m));
      copy.identities.push($state.snapshot(prefillIdentity));
      const saved = await settingsApi.saveTeamMember(copy);
      active = null;
      await load(saved.id);
      await announceSettingsChanged("team");
      addedFromPrefill = true;
      message = { ok: true, text: `@${prefillIdentity.username} was added to ${saved.name}.` };
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!draft?.id) return;
    const ok = await ask(`Remove ${draft.name} from the team? Nobody loses access to repositories.`, {
      title: "Remove team member",
      kind: "warning",
    });
    if (!ok) return;
    try {
      await settingsApi.deleteTeamMember(draft.id);
      selectedId = null;
      draft = null;
      await load();
      await announceSettingsChanged("team");
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    }
  }

  /** Square crop, scaled down, stored inline so it needs no network. */
  async function pickPicture(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    (e.currentTarget as HTMLInputElement).value = "";
    if (!file || !draft) return;
    try {
      const bitmap = await createImageBitmap(file);
      const side = Math.min(bitmap.width, bitmap.height);
      const size = Math.min(192, side);
      const canvas = document.createElement("canvas");
      canvas.width = canvas.height = size;
      canvas.getContext("2d")!.drawImage(bitmap, (bitmap.width - side) / 2, (bitmap.height - side) / 2, side, side, 0, 0, size, size);
      draft.avatar = canvas.toDataURL("image/png");
    } catch (err) {
      message = { ok: false, text: `Could not read the picture: ${errorText(err)}` };
    }
  }

  function pickProvider(p: Provider) {
    newProvider = p;
    newHost = defaultHost(p);
  }

  async function runScan() {
    view = "scan";
    active = null;
    selectedId = null;
    message = null;
    scanError = null;
    scanning = true;
    try {
      const r = await settingsApi.scanTeamCandidates(knownProjectPaths());
      const byName = (n: string | null) => (n ? team.find((m) => m.name.trim().toLowerCase() === n.trim().toLowerCase()) : undefined);
      const p: Record<string, boolean> = {};
      const t: Record<string, string> = {};
      for (const c of r.candidates) {
        p[ckey(c)] = !c.memberId;
        t[ckey(c)] = byName(c.name)?.id ?? "new";
      }
      picked = p;
      targets = t;
      scan = r;
    } catch (e) {
      scanError = errorText(e);
    } finally {
      scanning = false;
    }
  }

  /**
   * Adds the picked people. Accounts with the same name that go to "New person"
   * become one person (e.g. the same artist on GitHub and GitLab).
   */
  async function addPicked() {
    if (!scan) return;
    busy = true;
    scanError = null;
    try {
      const identity = (c: Candidate): TeamIdentity => ({
        provider: c.provider,
        host: c.host,
        username: c.username,
        avatarUrl: c.avatarUrl,
        displayName: c.name,
      });
      const toMember = new Map<string, Candidate[]>();
      const fresh = new Map<string, Candidate[]>();
      for (const c of pickedList) {
        const target = targets[ckey(c)] ?? "new";
        const map = target === "new" ? fresh : toMember;
        const k = target === "new" ? (c.name?.trim().toLowerCase() || ckey(c)) : target;
        map.set(k, [...(map.get(k) ?? []), c]);
      }
      const done = new Map<string, string>();
      for (const [memberId, cs] of toMember) {
        const m = team.find((x) => x.id === memberId);
        if (!m) continue;
        const copy = structuredClone($state.snapshot(m));
        copy.identities.push(...cs.map(identity));
        const saved = await settingsApi.saveTeamMember(copy);
        cs.forEach((c) => done.set(ckey(c), saved.id));
      }
      for (const cs of fresh.values()) {
        const saved = await settingsApi.saveTeamMember({
          id: "",
          name: cs.find((c) => c.name)?.name ?? cs[0].username,
          emails: [],
          avatar: null,
          identities: cs.map(identity),
          note: "",
        });
        cs.forEach((c) => done.set(ckey(c), saved.id));
      }
      scan = { ...scan, candidates: scan.candidates.map((c) => ({ ...c, memberId: done.get(ckey(c)) ?? c.memberId })) };
      team = await settingsApi.team();
      await announceSettingsChanged("team");
      message = { ok: true, text: `${done.size} ${done.size === 1 ? "account" : "accounts"} added to the team.` };
    } catch (e) {
      scanError = errorText(e);
    } finally {
      busy = false;
    }
  }

  const prefillLabel = $derived(
    active ? `@${active.username} on ${active.host || defaultHost(active.provider)}` : "",
  );
</script>

<div class="pane">
  <div class="pane-list">
    <button class="primary add" onclick={() => create()}>+ Add person</button>
    <button class="scan" class:active={view === "scan"} onclick={runScan} disabled={scanning}>
      <Icon name="search" size={13} /> {scanning ? "Scanning projects…" : "Scan projects for people"}
    </button>
    {#each team as m (m.id)}
      <button class="list-item" class:active={selectedId === m.id && !active && view === "edit"} onclick={() => edit(m)}>
        <PersonAvatar url={memberAvatar(m)} name={m.name} size={28} />
        <span class="list-text">
          <span class="label">{m.name}</span>
          <span class="dim small ids">
            {#each m.identities.slice(0, 3) as i}
              <span class="id"><ProviderIcon name={entryOf(i).icons[0]} size={10} mono />{i.username}</span>
            {:else}
              {m.emails[0] ?? "no git account"}
            {/each}
          </span>
        </span>
      </button>
    {/each}
    {#if !team.length}
      <p class="dim small empty">Nobody here yet. People you add show up with picture and name when you invite them to new projects.</p>
    {/if}
  </div>

  <div class="pane-body">
    <div class="inner">
      {#if view === "scan"}
        <h2>People in your projects</h2>
        {#if scanning}
          <p class="lead dim">Asking GitHub, GitLab, … who has access to your projects…</p>
        {:else if scan}
          <p class="lead dim">
            {scan.candidates.length} {scan.candidates.length === 1 ? "person" : "people"} in {scan.scanned} hosted
            {scan.scanned === 1 ? "project" : "projects"}. Pick who to add to the team.
          </p>
        {/if}
        {#if scanError}<div class="msg">{scanError}</div>{/if}
        {#if message}<div class="msg" class:ok={message.ok}>{message.text}</div>{/if}
        {#if scan && !scanning}
          {#if scan.problems.length}
            <details class="problems">
              <summary class="dim small">{scan.problems.length} {scan.problems.length === 1 ? "project" : "projects"} could not be checked</summary>
              {#each scan.problems as p}<div class="small"><b>{p.project}</b> <span class="dim">{p.message}</span></div>{/each}
            </details>
          {/if}
          {#if !scan.scanned}
            <p class="dim">No project with a remote on a connected account found. Open projects in werk. or connect their accounts under Git accounts first.</p>
          {:else}
            <div class="scan-bar">
              <button class="ghost linkish" onclick={() => shownCandidates.forEach((c) => !c.memberId && (picked[ckey(c)] = true))}>Select all</button>
              <button class="ghost linkish" onclick={() => (picked = {})}>Select none</button>
              <span class="grow"></span>
              {#if knownCount}
                <label class="check small-check"><input type="checkbox" bind:checked={showKnown} /> Show {knownCount} already in the team</label>
              {/if}
            </div>
            <ul class="candidates">
              {#each shownCandidates as c (ckey(c))}
                {@const k = ckey(c)}
                {@const known = team.find((m) => m.id === c.memberId)}
                <li class:known={!!known}>
                  <input type="checkbox" disabled={!!known} checked={!known && !!picked[k]} onchange={(e) => (picked[k] = e.currentTarget.checked)} />
                  <PersonAvatar url={c.avatarUrl} name={c.name || c.username} size={30} />
                  <span class="list-text grow">
                    <span class="label">{c.name || c.username}</span>
                    <span class="dim small cand-meta">
                      <ProviderIcon name={entryOf(c).icons[0]} size={10} mono /> {c.username} · {c.host}
                      · {c.projects.slice(0, 2).join(", ")}{c.projects.length > 2 ? ` +${c.projects.length - 2}` : ""}
                    </span>
                  </span>
                  {#if known}
                    <span class="dim small">in team as <b>{known.name}</b></span>
                  {:else}
                    <select class="target" bind:value={targets[k]} disabled={!picked[k]}>
                      <option value="new">New person</option>
                      {#if team.length}
                        <optgroup label="Add to">
                          {#each team as m (m.id)}<option value={m.id}>{m.name}</option>{/each}
                        </optgroup>
                      {/if}
                    </select>
                  {/if}
                </li>
              {:else}
                <li class="dim">Everyone found is already in the team.</li>
              {/each}
            </ul>
            <div class="actions">
              <button class="ghost" onclick={runScan}>Scan again</button>
              <span class="grow"></span>
              <button class="primary" disabled={busy || !pickedList.length} onclick={addPicked}>
                Add {pickedList.length || ""} to team
              </button>
            </div>
          {/if}
        {/if}
      {:else}
      {#if active && prefillIdentity}
        <div class="section prefill">
          <div class="prefill-head">
            <PersonAvatar url={prefillIdentity.avatarUrl} name={prefillIdentity.displayName || prefillIdentity.username} size={40} />
            <div class="grow">
              <h3>Add {prefillIdentity.displayName || prefillIdentity.username} to the team</h3>
              <div class="dim small"><ProviderIcon name={entryOf(prefillIdentity).icons[0]} size={11} /> {prefillLabel}</div>
            </div>
          </div>
          <div class="seg" role="tablist">
            <button role="tab" class:on={prefillMode === "new"} aria-selected={prefillMode === "new"} onclick={() => (prefillMode = "new")}>New person</button>
            <button role="tab" class:on={prefillMode === "existing"} aria-selected={prefillMode === "existing"} disabled={!team.length} onclick={() => (prefillMode = "existing")}>
              Add to someone in the team
            </button>
          </div>
          {#if prefillMode === "existing"}
            <p class="hint dim">Pick the person this account belongs to, e.g. their second GitLab or work GitHub account.</p>
            <div class="people">
              {#each team as m (m.id)}
                <button class="person" class:on={existingId === m.id} onclick={() => (existingId = m.id)}>
                  <PersonAvatar url={memberAvatar(m)} name={m.name} size={28} />
                  <span class="list-text">
                    <span class="label">{m.name}</span>
                    <span class="dim small">{m.identities.map((i) => i.username).join(", ") || m.emails[0] || "–"}</span>
                  </span>
                </button>
              {/each}
            </div>
            <div class="actions">
              <span class="grow"></span>
              <button class="primary" disabled={busy || !existingId} onclick={addToExisting}>
                Add @{prefillIdentity.username}{existingId ? ` to ${team.find((m) => m.id === existingId)?.name}` : ""}
              </button>
            </div>
          {/if}
        </div>
      {/if}

      {#if message}
        <div class="msg" class:ok={message.ok}>
          {message.text}
          {#if addedFromPrefill}
            <button class="ghost linkish" onclick={() => getCurrentWindow().close()}>Close window and continue</button>
          {/if}
        </div>
      {/if}

      {#if draft && !(active && prefillMode === "existing")}
        {#if !active}
          <h2>{draft.id ? draft.name || "Team member" : "New person"}</h2>
          <p class="lead dim">Pictures and names are only stored on this computer.</p>
        {/if}

        <div class="section">
          <div class="who">
            <button class="pic" title="Choose a picture" onclick={() => fileInput?.click()}>
              <PersonAvatar url={memberAvatar(draft)} name={draft.name || "?"} size={72} />
              <span class="pic-edit">Change</span>
            </button>
            <input bind:this={fileInput} type="file" accept="image/*" hidden onchange={pickPicture} />
            <div class="grow">
              <label class="field">Name
                <input bind:value={draft.name} placeholder="e.g. Alex Kim" />
              </label>
              <div class="pic-actions">
                <button class="ghost linkish" onclick={() => fileInput?.click()}>Upload picture…</button>
                {#if draft.avatar}
                  <button class="ghost linkish" onclick={() => draft && (draft.avatar = null)}>Use picture from git account</button>
                {/if}
                {#if identityPictures.length > 1}
                  <span class="dim small">or</span>
                  {#each identityPictures as i}
                    <button class="mini" title="Picture from {i.username} @ {i.host}" class:on={draft.avatar === i.avatarUrl} onclick={() => draft && (draft.avatar = i.avatarUrl)}>
                      <PersonAvatar url={i.avatarUrl} name={i.username} size={22} />
                    </button>
                  {/each}
                {/if}
              </div>
            </div>
          </div>
          <div class="cols">
            <label class="field">Email addresses
              <input bind:value={emailsText} placeholder="alex@studio.com, alex@gmail.com" />
            </label>
            <label class="field">Note
              <input bind:value={draft.note} placeholder="e.g. Lighting, freelance" />
            </label>
          </div>
          <p class="hint dim small">GitLab can invite people by email address even without a GitLab username.</p>
        </div>

        <div class="section">
          <h3>Git accounts</h3>
          <p class="hint dim">Accounts on GitHub, GitLab, … this person can be invited with. A person can have several.</p>
          {#if draft.identities.length}
            <ul class="identities">
              {#each draft.identities as i}
                {@const other = owner(i)}
                <li>
                  <PersonAvatar url={i.avatarUrl} name={i.displayName || i.username} size={28} />
                  <span class="list-text grow">
                    <span class="label"><ProviderIcon name={entryOf(i).icons[0]} size={12} /> {i.username}</span>
                    <span class="dim small">
                      {i.host}{i.displayName ? ` · ${i.displayName}` : ""}
                      {#if other}<span class="warn"> · belongs to {other.name} – saving moves it here</span>{/if}
                    </span>
                  </span>
                  <button class="ghost icon-btn" title="Remove" onclick={() => removeIdentity(i)}>×</button>
                </li>
              {/each}
            </ul>
          {/if}
          <div class="add-row">
            <select value={newProvider} onchange={(e) => pickProvider(e.currentTarget.value as Provider)}>
              {#each PROVIDERS.filter((p) => p.id !== "generic") as p (p.id)}<option value={p.id}>{p.label}</option>{/each}
            </select>
            <input class="host" list="team-hosts" bind:value={newHost} placeholder={defaultHost(newProvider) || "host"} />
            <datalist id="team-hosts">
              {#each hostsFor(newProvider) as h}<option value={h}></option>{/each}
            </datalist>
            <input
              class="grow"
              bind:value={newUsername}
              placeholder="Username"
              onkeydown={(e) => e.key === "Enter" && addIdentity()}
            />
            <button disabled={adding || !newUsername.trim()} onclick={addIdentity}>{adding ? "Looking up…" : "Add"}</button>
          </div>
        </div>

        <div class="actions">
          {#if draft.id}<button class="ghost danger" onclick={remove}>Remove from team</button>{/if}
          <span class="grow"></span>
          <button class="primary" disabled={busy || (!draft.name.trim() && !draft.identities.length)} onclick={save}>
            {active ? "Add to team" : draft.id ? "Save" : "Add person"}
          </button>
        </div>
      {/if}
      {/if}
    </div>
  </div>
</div>

<style>
  .add {
    margin-bottom: 4px;
  }
  .scan {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 6px;
    margin-bottom: 8px;
    font-size: 12px;
  }
  .scan.active {
    border-color: var(--border-hover);
    background: var(--selection);
  }
  .problems {
    margin-bottom: 12px;
  }
  .problems summary {
    cursor: pointer;
    margin-bottom: 4px;
  }
  .scan-bar {
    display: flex;
    align-items: center;
    gap: 10px;
    margin-bottom: 6px;
  }
  .small-check {
    margin: 0;
    font-size: 12px;
  }
  .candidates {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .candidates li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 10px;
    border-radius: 6px;
    background: var(--bg-2);
    border: 1px solid var(--border);
  }
  .candidates li.known {
    opacity: 0.6;
  }
  .cand-meta {
    display: flex;
    align-items: center;
    gap: 4px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .target {
    width: 170px;
    flex: none;
    padding: 4px 6px;
    font-size: 12px;
  }
  .ids {
    display: flex;
    gap: 8px;
    overflow: hidden;
    white-space: nowrap;
  }
  .id {
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .who {
    display: flex;
    gap: 16px;
    align-items: flex-start;
  }
  .pic {
    position: relative;
    padding: 0;
    border: none;
    background: transparent;
    border-radius: 50%;
    flex: none;
  }
  .pic-edit {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    border-radius: 50%;
    background: rgba(0, 0, 0, 0.55);
    font-size: 11px;
    opacity: 0;
    transition: opacity 0.12s;
  }
  .pic:hover .pic-edit {
    opacity: 1;
  }
  .pic-actions {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    margin: -4px 0 8px;
  }
  .mini {
    padding: 1px;
    border-radius: 50%;
    border: 2px solid transparent;
    background: transparent;
    display: inline-flex;
  }
  .mini.on {
    border-color: var(--accent);
  }
  .identities {
    list-style: none;
    margin: 0 0 10px;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .identities li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 8px;
    border-radius: 6px;
    background: var(--bg);
  }
  .identities .label {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .warn {
    color: var(--modified);
  }
  .icon-btn {
    padding: 2px 8px;
    font-size: 15px;
    line-height: 1;
  }
  .add-row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .add-row .host {
    width: 150px;
  }
  .prefill {
    border-color: var(--border-hover);
  }
  .prefill-head {
    display: flex;
    gap: 12px;
    align-items: center;
    margin-bottom: 12px;
  }
  .prefill-head h3 {
    margin: 0 0 2px;
    font-size: 14px;
  }
  .seg {
    display: inline-flex;
    border: 1px solid var(--border);
    border-radius: 6px;
    overflow: hidden;
    margin-bottom: 4px;
  }
  .seg button {
    border: none;
    border-radius: 0;
    background: transparent;
    padding: 6px 12px;
  }
  .seg button.on {
    background: var(--selection);
    font-weight: 600;
  }
  .prefill .hint {
    margin: 10px 0;
    font-size: 12px;
  }
  .people {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(200px, 1fr));
    gap: 6px;
    max-height: 260px;
    overflow: auto;
  }
  .person {
    display: flex;
    align-items: center;
    gap: 10px;
    text-align: left;
    background: var(--bg);
    padding: 8px 10px;
  }
  .person.on {
    border-color: var(--accent);
    background: var(--selection);
  }
  .msg .linkish {
    margin-left: 8px;
  }
</style>
