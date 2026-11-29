<script lang="ts">
  import { ask, open as openFile } from "@tauri-apps/plugin-dialog";
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onMount } from "svelte";
  import {
    api,
    ENTRIES,
    entryOf,
    errorText,
    tokenUrl,
    type Account,
    type Provider,
    type ProviderEntry,
  } from "./api";
  import GitHubLogin from "./GitHubLogin.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { settingsApi } from "./settingsApi";

  // Without `onClose` the view is embedded (settings window) and shows no back header.
  let { onClose, onChanged }: { onClose?: () => void; onChanged?: () => void } = $props();

  type Mode = { kind: "pick" } | { kind: "new"; entry: ProviderEntry } | { kind: "edit"; account: Account };

  let accounts = $state<Account[]>([]);
  // The account preselected for new projects (defaults.defaultAccountId).
  let defaultAccountId = $state<string | null>(null);
  let mode = $state<Mode | null>(null);
  // Connection form (new account or reconnect).
  let host = $state("");
  let username = $state("");
  let token = $state("");
  let showReconnect = $state(false);
  // Editable fields of an existing account.
  let edit = $state<Account | null>(null);
  let busy = $state(false);
  let message = $state<{ ok: boolean; text: string } | null>(null);

  onMount(load);

  async function load() {
    try {
      [accounts, defaultAccountId] = await Promise.all([
        api.listAccounts(),
        settingsApi.defaults().then((d) => d.defaultAccountId),
      ]);
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    }
  }

  /** Star in the list: make this account the default for new projects (click again to clear). */
  async function toggleDefault(a: Account) {
    const next = defaultAccountId === a.id ? null : a.id;
    try {
      const d = await settingsApi.defaults();
      await settingsApi.saveDefaults({ ...d, defaultAccountId: next });
      defaultAccountId = next;
      onChanged?.();
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    }
  }

  function resetForm(entry?: ProviderEntry) {
    host = entry?.host ?? "";
    username = "";
    token = "";
    showReconnect = false;
    message = null;
  }

  function pick() {
    mode = { kind: "pick" };
    edit = null;
    resetForm();
  }

  function startNew(entry: ProviderEntry) {
    mode = { kind: "new", entry };
    edit = null;
    resetForm(entry);
  }

  function openAccount(a: Account) {
    mode = { kind: "edit", account: a };
    edit = { ...a };
    resetForm(entryOf(a));
    host = a.host;
    username = a.username;
  }

  async function connected(a: Account, verb = "Connected") {
    await load();
    openAccount(a);
    message = { ok: true, text: `${verb} as ${a.username} @ ${a.host}` };
    onChanged?.();
  }

  /** Verify token with the provider and save the account in one step. */
  async function connectToken(provider: Provider, accountId?: string) {
    busy = true;
    message = null;
    try {
      const a = await api.connectWithToken({ provider, host, username, token, accountId });
      await connected(a, accountId ? "Reconnected" : "Connected");
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      busy = false;
    }
  }

  /** Generic servers cannot be verified: save directly. */
  async function saveGeneric() {
    busy = true;
    message = null;
    try {
      const draft: Account = edit ?? {
        id: "",
        label: "",
        provider: "generic",
        host,
        username,
        authorName: "",
        authorEmail: "",
        sshKeyPath: null,
        hasToken: false,
      };
      draft.host = host;
      draft.username = username;
      const a = await api.saveAccount($state.snapshot(draft), token || undefined);
      await connected(a, "Saved");
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      busy = false;
    }
  }

  async function saveDetails() {
    if (!edit) return;
    busy = true;
    message = null;
    try {
      const a = await api.saveAccount($state.snapshot(edit));
      await load();
      openAccount(a);
      message = { ok: true, text: "Saved" };
      onChanged?.();
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!edit) return;
    const ok = await ask(
      `Delete account "${edit.label}"?\nIts token is removed from the keychain and projects using it fall back to your system git settings.`,
      { title: "Delete account", kind: "warning" },
    );
    if (!ok) return;
    try {
      await api.deleteAccount(edit.id);
      if (defaultAccountId === edit.id) {
        const d = await settingsApi.defaults();
        await settingsApi.saveDefaults({ ...d, defaultAccountId: null });
        defaultAccountId = null;
      }
      mode = null;
      edit = null;
      await load();
      onChanged?.();
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    }
  }

  async function pickKey() {
    const path = await openFile({ title: "Select SSH private key", multiple: false, directory: false });
    if (typeof path === "string" && edit) edit.sshKeyPath = path;
  }

  const currentEntry = $derived(
    mode?.kind === "new" ? mode.entry : mode?.kind === "edit" ? entryOf(mode.account) : null,
  );
  const link = $derived(currentEntry && host.trim() ? tokenUrl(currentEntry.provider, host) : null);
  // GitLab defaults to gitlab.com but is often self-hosted, so its server stays editable.
  const needsHost = $derived(!!currentEntry && (currentEntry.host === null || currentEntry.id === "gitlab"));
  const needsUser = $derived(currentEntry?.provider === "bitbucket" || currentEntry?.provider === "generic");
</script>

{#snippet serverField(entry: ProviderEntry)}
  <label>Server
    <input bind:value={host} placeholder={entry.id === "gitlab" ? "gitlab.com or gitlab.yourcompany.com"
      : entry.id === "github-enterprise" ? "github.yourcompany.com" : "git.example.com"} />
  </label>
{/snippet}

{#snippet tokenForm(entry: ProviderEntry, accountId?: string, showServer = true)}
  {@const provider = entry.provider}
  {#if needsHost && !accountId && showServer}
    {@render serverField(entry)}
  {/if}
  {#if needsUser}
    <label>Username <input bind:value={username} placeholder="your login name" /></label>
  {/if}
  <label>{entry.tokenName}
    <input type="password" bind:value={token} autocomplete="off" placeholder="paste here" />
  </label>
  <div class="row">
    {#if link}
      <button class="ghost linkish" onclick={() => openUrl(link!)}>Create one on {host || "the website"} ↗</button>
    {/if}
    <span class="spacer"></span>
    {#if provider === "generic"}
      <button class="primary" disabled={busy || !host.trim()} onclick={saveGeneric}>Save</button>
    {:else}
      <button class="primary" disabled={busy || !token.trim() || !host.trim() || (needsUser && !username.trim())}
        onclick={() => connectToken(provider, accountId)}>{busy ? "Checking…" : "Connect"}</button>
    {/if}
  </div>
{/snippet}

<div class="page">
  {#if onClose}
    <header>
      <button class="ghost" onclick={onClose}>← Back</button>
      <h2>Git accounts</h2>
    </header>
  {/if}

  <div class="content">
    <div class="list">
      {#each accounts as a (a.id)}
        <div class="item-row" class:active={mode?.kind === "edit" && mode.account.id === a.id}>
          <button class="star" class:on={defaultAccountId === a.id} onclick={() => toggleDefault(a)}
            title={defaultAccountId === a.id ? "Default account for new projects — click to clear" : "Make default for new projects"}
            aria-pressed={defaultAccountId === a.id}>{defaultAccountId === a.id ? "★" : "☆"}</button>
          <button class="item" onclick={() => openAccount(a)}>
            <ProviderIcon name={entryOf(a).icons[0]} size={20} />
            <span class="item-text">
              <span class="label">{a.label}</span>
              <span class="dim small">{a.username || "—"} @ {a.host}</span>
              {#if !a.hasToken && !a.sshKeyPath}<span class="warn small">not connected</span>{/if}
            </span>
          </button>
        </div>
      {:else}
        <p class="dim empty">No accounts yet. Add one per login you use, e.g. a private GitHub and a work GitLab.</p>
      {/each}
      <button class="primary add" onclick={pick}>+ Add account</button>
    </div>

    <div class="form">
      {#if mode?.kind === "pick"}
        <h3>Add an account</h3>
        <div class="cards">
          {#each ENTRIES as e (e.id)}
            <button class="card" onclick={() => startNew(e)}>
              <span class="card-icons">{#each e.icons as i}<ProviderIcon name={i} size={28} />{/each}</span>
              <span class="card-text">
                <span class="label">{e.label}</span>
                <span class="dim small">{e.desc}</span>
              </span>
            </button>
          {/each}
        </div>

      {:else if mode?.kind === "new"}
        <button class="ghost back" onclick={pick}>← Choose another provider</button>
        <h3 class="with-icon">
          {#each mode.entry.icons as i}<ProviderIcon name={i} size={22} />{/each}
          Connect {mode.entry.label}
        </h3>

        {#if mode.entry.provider === "github"}
          {#if mode.entry.host === null}
            {@render serverField(mode.entry)}
          {/if}
          {#if host.trim()}
            {#key host}
              <GitHubLogin {host} onDone={(a) => connected(a)} />
            {/key}
            <div class="divider"><span>or use a personal access token</span></div>
            {@render tokenForm(mode.entry, undefined, false)}
          {:else}
            <p class="dim small">Enter the address of your GitHub Enterprise Server to continue.</p>
          {/if}
        {:else}
          {@render tokenForm(mode.entry)}
        {/if}

      {:else if mode?.kind === "edit" && edit}
        <div class="title-row">
          <ProviderIcon name={entryOf(edit).icons[0]} size={24} />
          <input class="title-input" bind:value={edit.label} />
        </div>
        <div class="status">
          {#if edit.hasToken}
            <span class="ok-dot">●</span> Connected as <b>{edit.username}</b> @ {edit.host}
          {:else if edit.sshKeyPath}
            <span class="ok-dot">●</span> SSH key configured for {edit.host}
          {:else}
            <span class="warn">●</span> Not connected — no token stored for {edit.host}
          {/if}
          <span class="spacer"></span>
          <button onclick={() => (showReconnect = !showReconnect)}>
            {edit.hasToken ? "Reconnect…" : "Connect…"}
          </button>
        </div>

        {#if showReconnect}
          <div class="box">
            {#if edit.provider === "github"}
              <GitHubLogin host={edit.host} accountId={edit.id} onDone={(a) => connected(a, "Reconnected")} />
              <div class="divider"><span>or paste a new token</span></div>
            {/if}
            {@render tokenForm(entryOf(edit), edit.id)}
          </div>
        {/if}

        <fieldset>
          <legend>Commit identity</legend>
          <label>Author name <input bind:value={edit.authorName} placeholder="Your Name" /></label>
          <label>Author email <input bind:value={edit.authorEmail} placeholder="you@example.com" /></label>
        </fieldset>

        <details open={!!edit.sshKeyPath}>
          <summary class="dim">SSH key (only for git@… remotes)</summary>
          <div class="row ssh">
            <input class="grow" bind:value={edit.sshKeyPath} placeholder="Default SSH config (~/.ssh)" />
            <button onclick={pickKey}>Browse…</button>
          </div>
        </details>

        <div class="row actions">
          <button class="ghost danger" onclick={remove}>Delete account</button>
          <span class="spacer"></span>
          <button class="primary" disabled={busy} onclick={saveDetails}>Save</button>
        </div>
      {:else}
        <p class="dim empty">Select an account or add a new one.</p>
      {/if}

      {#if message}<div class="msg" class:ok={message.ok}>{message.text}</div>{/if}
      {#if mode}
        <p class="dim small foot">Tokens are stored in your operating system's keychain, never in Werk's settings files.</p>
      {/if}
    </div>
  </div>
</div>

<style>
  .page {
    height: 100%;
    display: flex;
    flex-direction: column;
  }
  header {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    background: var(--bg-2);
  }
  h2 {
    margin: 0;
    font-size: 15px;
  }
  h3 {
    margin: 0 0 14px;
  }
  .content {
    flex: 1;
    min-height: 0;
    display: flex;
  }
  .list {
    width: 280px;
    flex: none;
    border-right: 1px solid var(--border);
    background: var(--bg-2);
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    overflow: auto;
  }
  .item-row {
    display: flex;
    align-items: center;
    border: 1px solid transparent;
    border-radius: 6px;
  }
  .item-row:hover,
  .item-row.active {
    background: var(--bg-3);
  }
  .item-row.active {
    border-color: var(--accent);
  }
  .item {
    flex: 1;
    min-width: 0;
    text-align: left;
    display: flex;
    align-items: center;
    gap: 10px;
    background: transparent;
    border-color: transparent;
    padding: 8px 10px;
  }
  .star {
    flex: none;
    background: transparent;
    border-color: transparent;
    color: var(--text-dim);
    font-size: 15px;
    line-height: 1;
    padding: 6px 4px 6px 8px;
  }
  .star:hover:not(:disabled) {
    color: var(--text);
    border-color: transparent;
  }
  .star.on {
    color: var(--modified);
  }
  .label {
    font-weight: 600;
  }
  .item-text,
  .card-text {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .card-icons {
    display: flex;
    gap: 6px;
  }
  .with-icon,
  .title-row {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .add {
    margin-top: 8px;
  }
  .form {
    flex: 1;
    overflow: auto;
    padding: 18px 26px;
    max-width: 640px;
  }
  .cards {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  .card {
    text-align: left;
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 14px;
  }
  .back {
    padding-left: 0;
    color: var(--text-dim);
    margin-bottom: 6px;
  }
  .divider {
    display: flex;
    align-items: center;
    gap: 10px;
    color: var(--text-dim);
    font-size: 11px;
    margin: 18px 0 12px;
  }
  .divider::before,
  .divider::after {
    content: "";
    flex: 1;
    border-top: 1px solid var(--border);
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 10px;
    color: var(--text-dim);
    font-size: 12px;
  }
  label input {
    color: var(--text);
    font-size: 13px;
  }
  .title-input {
    font-size: 17px;
    font-weight: 700;
    flex: 1;
    background: transparent;
    border-color: transparent;
    padding-left: 0;
    margin-bottom: 8px;
  }
  .title-input:hover,
  .title-input:focus {
    border-color: var(--border);
    padding-left: 8px;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 12px;
    border: 1px solid var(--border);
    border-radius: 8px;
    background: var(--bg-2);
    margin-bottom: 12px;
  }
  .ok-dot {
    color: var(--added);
  }
  .box {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px;
    margin-bottom: 12px;
  }
  fieldset {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 10px 12px 4px;
    margin: 0 0 12px;
  }
  legend {
    padding: 0 6px;
    color: var(--text-dim);
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
  details {
    margin: 10px 0 12px;
  }
  summary {
    cursor: pointer;
    margin-bottom: 8px;
    font-size: 12px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 8px;
  }
  .grow,
  .spacer {
    flex: 1;
  }
  .linkish {
    color: var(--accent);
    padding-left: 0;
  }
  .danger {
    color: var(--deleted);
  }
  .msg {
    padding: 8px 10px;
    border-radius: 5px;
    background: rgba(229, 96, 90, 0.15);
    color: #ffb4b0;
    margin: 10px 0;
    white-space: pre-wrap;
  }
  .msg.ok {
    background: rgba(79, 191, 106, 0.15);
    color: var(--added);
  }
  .small {
    font-size: 11px;
  }
  .warn {
    color: var(--modified);
  }
  .empty {
    padding: 16px 8px;
  }
  .actions {
    margin-top: 14px;
  }
  .foot {
    margin-top: 18px;
  }
</style>
