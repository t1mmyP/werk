<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import {
    api,
    ENGINE_LABEL,
    engineLabel,
    entryOf,
    errorText,
    type Account,
    type EditorInfo,
    type EngineKind,
    type LfsStatus,
    type ProjectMeta,
    type ProjectMetaView,
    type ProjectSettings,
    type ProjectSettingsView,
    type RepoInfo,
  } from "./api";
  import EditorPicker from "./EditorPicker.svelte";
  import ProviderIcon from "./ProviderIcon.svelte";
  import { settingsApi } from "./settingsApi";

  let {
    info,
    onSaved,
    onManageAccounts,
  }: { info: RepoInfo; onSaved: () => void; onManageAccounts: () => void } = $props();

  let view = $state<ProjectSettingsView | null>(null);
  let accounts = $state<Account[]>([]);
  let form = $state<ProjectSettings>({
    accountId: null,
    authorName: null,
    authorEmail: null,
    displayName: null,
    editor: null,
  });
  let metaView = $state<ProjectMetaView | null>(null);
  let editors = $state<EditorInfo[]>([]);
  let defaultEditor = $state<string | null>(null);
  let editorsLoaded = $state(false);
  let meta = $state<ProjectMeta | null>(null);
  let busy = $state(false);
  let lfs = $state<LfsStatus | null>(null);
  let lfsBusy = $state(false);
  let lfsMessage = $state<{ ok: boolean; text: string } | null>(null);
  let message = $state<{ ok: boolean; text: string } | null>(null);

  onMount(load);

  async function load() {
    try {
      // Editors load on their own so a slow lookup never holds up the form.
      loadEditors();
      api.lfsStatus().then((s) => (lfs = s)).catch(() => (lfs = null));
      [view, accounts, metaView] = await Promise.all([
        api.projectSettings(),
        api.listAccounts(),
        api.projectMeta(),
      ]);
      form = { editor: null, ...view.settings };
      meta = metaView.meta ? structuredClone($state.snapshot(metaView.meta)) : null;
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    }
  }

  async function loadEditors() {
    const [list, defaults] = await Promise.all([
      api.listEditors().catch(() => [] as EditorInfo[]),
      settingsApi.defaults().catch(() => null),
    ]);
    editors = list;
    defaultEditor = defaults?.editor ?? null;
    editorsLoaded = true;
  }

  const selected = $derived(accounts.find((a) => a.id === form.accountId) ?? null);
  const suggested = $derived(new Set(view?.suggestedAccountIds ?? []));
  // Suggested accounts first, then the rest.
  const sorted = $derived(
    [...accounts].sort((a, b) => Number(suggested.has(b.id)) - Number(suggested.has(a.id))),
  );
  const mismatch = $derived(
    !!selected && !!view && view.remotes.some((r) => r.host) && !suggested.has(selected.id),
  );

  async function save() {
    busy = true;
    message = null;
    try {
      await api.saveProjectSettings($state.snapshot(form));
      if (meta) await api.saveProjectMeta($state.snapshot(meta));
      await load();
      message = { ok: true, text: "Project settings saved" };
      onSaved();
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      busy = false;
    }
  }

  const providerLabel = (a: Account) => entryOf(a).label;

  /** What "Use default" resolves to: the global choice if installed, else the first editor. */
  const defaultEditorInfo = $derived(editors.find((e) => e.id === defaultEditor) ?? editors[0] ?? null);

  const kinds = Object.keys(ENGINE_LABEL) as EngineKind[];
  const detected = $derived(metaView?.detected ?? null);
  const versionDrift = $derived(
    !!meta?.engine &&
      !!detected?.version &&
      detected.kind === meta.engine.kind &&
      detected.version !== meta.engine.version,
  );

  async function toggleLfs(enabled: boolean) {
    lfsBusy = true;
    lfsMessage = null;
    const hadPatterns = !!lfs?.patterns.length;
    try {
      lfs = await api.setLfsEnabled(enabled);
      if (!enabled) {
        lfsMessage = { ok: true, text: "Git LFS hooks removed from this repository" };
      } else if (lfs.pullError) {
        lfsMessage = { ok: false, text: `Git LFS is set up, but downloading the LFS files failed: ${lfs.pullError}` };
      } else {
        const parts = ["Git LFS is set up"];
        if (lfs.pulled) parts.push("LFS files downloaded");
        if (!hadPatterns) parts.push("commit .gitattributes so your team uses the same patterns");
        lfsMessage = { ok: true, text: parts.join(" — ") };
      }
      onSaved();
    } catch (e) {
      lfsMessage = { ok: false, text: errorText(e) };
      lfs = await api.lfsStatus().catch(() => lfs);
    } finally {
      lfsBusy = false;
    }
  }

  async function setUp() {
    busy = true;
    message = null;
    try {
      await api.setupProject(info.path);
      await load();
      message = { ok: true, text: "Created .werk/project.toml — commit it to share it with your team" };
      onSaved();
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      busy = false;
    }
  }

  function setKind(kind: EngineKind | "") {
    if (!meta) return;
    if (!kind) meta.engine = null;
    else if (detected?.kind === kind) meta.engine = { ...detected };
    else meta.engine = { kind, version: meta.engine?.version ?? null, projectFile: meta.engine?.projectFile ?? null };
  }

  async function pickIcon() {
    const file = await open({
      title: "Choose project icon",
      defaultPath: info.path,
      filters: [{ name: "Images", extensions: ["png", "svg", "jpg", "jpeg", "webp", "ico"] }],
    });
    if (typeof file === "string" && meta) meta.icon = file;
  }
</script>

<div class="settings">
  <h2>Project settings <span class="dim">· {info.name}</span></h2>

  {#if view}
    <section>
      <h3>Remotes</h3>
      {#each view.remotes as r}
        <div class="remote"><span class="rname">{r.name}</span><span class="mono dim">{r.url}</span></div>
      {:else}
        <p class="dim">This repository has no remotes yet.</p>
      {/each}
    </section>

    <section>
      <h3>Git account</h3>
      <p class="dim small">Used for fetch, pull and push in this project, and as default commit identity.</p>
      <div class="accounts">
        <label class="acc" class:checked={form.accountId === null}>
          <input type="radio" name="account" checked={form.accountId === null} onchange={() => (form.accountId = null)} />
          <ProviderIcon name="git" size={22} />
          <div>
            <div class="label">System default</div>
            <div class="dim small">Use your global git configuration and credential manager</div>
          </div>
        </label>
        {#each sorted as a (a.id)}
          <label class="acc" class:checked={form.accountId === a.id}>
            <input type="radio" name="account" checked={form.accountId === a.id} onchange={() => (form.accountId = a.id)} />
            <ProviderIcon name={entryOf(a).icons[0]} size={22} />
            <div>
              <div class="label">
                {a.label}
                {#if suggested.has(a.id)}<span class="badge">matches remote</span>{/if}
              </div>
              <div class="dim small">
                {providerLabel(a)} · {a.username || "—"} @ {a.host}
                {#if !a.hasToken && !a.sshKeyPath}· <span class="warn">no token / SSH key</span>{/if}
              </div>
            </div>
          </label>
        {/each}
      </div>
      {#if mismatch}
        <div class="msg">"{selected?.label}" is for {selected?.host}, but no remote of this project points there.</div>
      {/if}
      <button class="ghost linkish" onclick={onManageAccounts}>Manage accounts…</button>
    </section>

    <section>
      <h3>Commit identity</h3>
      <p class="dim small">
        Leave empty to use the account's identity. Saved into this repository's local git config, so commits from
        the terminal or engine plugins match.
      </p>
      <div class="grid">
        <label>Author name
          <input bind:value={form.authorName} placeholder={selected?.authorName || view.effectiveName || "Your Name"} />
        </label>
        <label>Author email
          <input bind:value={form.authorEmail} placeholder={selected?.authorEmail || view.effectiveEmail || "you@example.com"} />
        </label>
      </div>
      <p class="dim small">
        Currently resolved by git: {view.effectiveName ?? "—"} &lt;{view.effectiveEmail ?? "—"}&gt;
      </p>
    </section>

    <section>
      <h3>Text editor</h3>
      <p class="dim small">
        Used by "Open in text editor" (Ctrl+Alt+E, or click the project name in the sidebar). Only saved on this
        computer.
      </p>
      <EditorPicker {editors} bind:value={form.editor} defaultLabel="Use default" defaultEditor={defaultEditorInfo} />
      {#if !editorsLoaded}
        <p class="dim small">Looking for installed editors…</p>
      {:else if !editors.length}
        <p class="dim small">No editor found on this computer.</p>
      {/if}
    </section>

    <section>
      <div class="row">
        <div>
          <h3>Git LFS</h3>
          <p class="dim small">
            Stores large binary files (textures, models, .uasset, .toe, …) outside the git history. Sets up the LFS
            hooks of this repository on this computer.
          </p>
        </div>
        <label class="switch" title={lfs?.version ? "" : "Git LFS is not installed"}>
          <input
            type="checkbox"
            checked={lfs?.enabled ?? false}
            disabled={lfsBusy || !lfs?.version}
            onchange={(e) => toggleLfs((e.currentTarget as HTMLInputElement).checked)}
          />
          <span class="slider"></span>
        </label>
      </div>
      {#if lfs && !lfs.version}
        <p class="warn small">
          Git LFS is not installed on this computer. Install it from <span class="mono">git-lfs.com</span>, then reopen
          this page.
        </p>
      {:else if lfs?.patterns.length}
        <p class="dim small">Tracked in <code>.gitattributes</code>:</p>
        <div class="patterns">
          {#each lfs.patterns as p}<span class="mono pattern">{p}</span>{/each}
        </div>
      {:else if lfs && !lfs.enabled && lfs.suggested.length}
        <p class="dim small">
          Turning it on adds these patterns to <code>.gitattributes</code>:
        </p>
        <div class="patterns">
          {#each lfs.suggested as p}<span class="mono pattern">{p}</span>{/each}
        </div>
      {:else if lfs?.enabled}
        <p class="dim small">No patterns tracked in <code>.gitattributes</code> yet.</p>
      {/if}
      {#if lfsBusy}<p class="dim small">Setting up Git LFS and downloading files…</p>{/if}
      {#if lfsMessage}<div class="msg" class:ok={lfsMessage.ok}>{lfsMessage.text}</div>{/if}
    </section>

    <section>
      <h3>Project</h3>
      {#if !meta}
        <p class="dim small">
          This repository has no <code>.werk/project.toml</code> yet. It stores the project's name, icon and engine
          for everyone working on it.
          {#if engineLabel(detected)}Detected: <b>{engineLabel(detected)}</b>.{/if}
        </p>
        <button class="primary" disabled={busy} onclick={setUp}>Set up werk. project</button>
      {:else}
        <p class="dim small">Saved in <code>.werk/project.toml</code> — commit it so your team sees the same.</p>
        <div class="project">
          <div class="icon-pick">
            {#if metaView?.iconPreview}
              <img src={metaView.iconPreview} alt="" />
            {:else}
              <div class="noicon dim">No icon</div>
            {/if}
            <button onclick={pickIcon}>Choose…</button>
            {#if meta.icon}<button class="ghost" onclick={() => meta && (meta.icon = null)}>Clear</button>{/if}
          </div>
          <div class="fields">
            <label>Display name <input bind:value={meta.name} placeholder={form.displayName || info.name} /></label>
            {#if meta.icon}<div class="dim small mono">Icon: {meta.icon}</div>{/if}
            <div class="grid">
              <label>Engine
                <select
                  value={meta.engine?.kind ?? ""}
                  onchange={(e) => setKind((e.currentTarget as HTMLSelectElement).value as EngineKind | "")}
                >
                  <option value="">None</option>
                  {#each kinds as k}<option value={k}>{ENGINE_LABEL[k]}</option>{/each}
                </select>
              </label>
              {#if meta.engine}
                <label>Version
                  <input bind:value={meta.engine.version} placeholder={detected?.version ?? "e.g. 5.4"} />
                </label>
              {/if}
            </div>
            {#if meta.engine}
              <label>Engine project (relative to the repository)
                <input class="mono" bind:value={meta.engine.projectFile} placeholder={detected?.projectFile ?? ""} />
              </label>
            {/if}
            {#if versionDrift && meta.engine && detected}
              <div class="msg">
                The project files report version {detected.version}.
                <button class="ghost linkish" onclick={() => meta?.engine && (meta.engine.version = detected.version)}>Use {detected.version}</button>
              </div>
            {/if}
          </div>
        </div>
      {/if}
    </section>

    {#if message}<div class="msg" class:ok={message.ok}>{message.text}</div>{/if}
    <div class="actions">
      <button class="primary" disabled={busy} onclick={save}>Save</button>
    </div>
  {:else if message}
    <div class="msg">{message.text}</div>
  {:else}
    <p class="dim">Loading…</p>
  {/if}
</div>

<style>
  .settings {
    height: 100%;
    overflow: auto;
    padding: 16px 24px 32px;
    max-width: 760px;
  }
  h2 {
    margin: 0 0 16px;
    font-size: 17px;
  }
  h3 {
    margin: 0 0 6px;
    font-size: 13px;
  }
  section {
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px 14px;
    margin-bottom: 14px;
    background: var(--bg-2);
  }
  p {
    margin: 0 0 10px;
  }
  .small {
    font-size: 11px;
  }
  .remote {
    display: flex;
    gap: 10px;
    padding: 2px 0;
    font-size: 12px;
  }
  .rname {
    font-weight: 600;
    min-width: 60px;
  }
  .accounts {
    display: flex;
    flex-direction: column;
    gap: 4px;
    margin-bottom: 8px;
  }
  .acc {
    display: flex;
    gap: 10px;
    align-items: center;
    padding: 8px 10px;
    border: 1px solid var(--border);
    border-radius: 6px;
    cursor: pointer;
  }
  .acc.checked {
    border-color: var(--accent);
    background: var(--accent-soft);
  }
  .label {
    font-weight: 600;
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .badge {
    font-size: 10px;
    font-weight: 500;
    padding: 0 6px;
    border-radius: 6px;
    background: rgba(79, 191, 106, 0.2);
    color: var(--added);
  }
  .warn {
    color: var(--modified);
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
  }
  label:not(.acc) {
    display: flex;
    flex-direction: column;
    gap: 4px;
    color: var(--text-dim);
    font-size: 12px;
    margin-bottom: 8px;
  }
  label input {
    color: var(--text);
    font-size: 13px;
  }
  .linkish {
    color: var(--accent);
    padding-left: 0;
  }
  .msg {
    padding: 8px 10px;
    border-radius: 5px;
    background: rgba(227, 179, 65, 0.15);
    color: var(--modified);
    margin-bottom: 10px;
  }
  .msg.ok {
    background: rgba(79, 191, 106, 0.15);
    color: var(--added);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
  }
  .project {
    display: flex;
    gap: 16px;
    align-items: flex-start;
  }
  .icon-pick {
    display: flex;
    flex-direction: column;
    gap: 6px;
    align-items: stretch;
    width: 96px;
  }
  .icon-pick img,
  .noicon {
    width: 96px;
    height: 96px;
    border-radius: 18px;
    object-fit: contain;
    background: var(--bg-3);
  }
  .noicon {
    display: grid;
    place-items: center;
    font-size: 11px;
    border: 1px dashed var(--border);
  }
  .fields {
    flex: 1;
    min-width: 0;
  }
  .row {
    display: flex;
    gap: 16px;
    align-items: flex-start;
    justify-content: space-between;
  }
  .patterns {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    margin-bottom: 10px;
  }
  .pattern {
    font-size: 11px;
    padding: 1px 6px;
    border-radius: 4px;
    background: var(--bg-3);
    border: 1px solid var(--border);
  }
  label.switch {
    position: relative;
    display: inline-block;
    flex: none;
    width: 34px;
    height: 20px;
    margin: 2px 0 0;
    cursor: pointer;
  }
  .switch input {
    position: absolute;
    opacity: 0;
    width: 0;
    height: 0;
  }
  .slider {
    position: absolute;
    inset: 0;
    border-radius: 10px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    transition: background 0.15s;
  }
  .slider::before {
    content: "";
    position: absolute;
    width: 14px;
    height: 14px;
    left: 2px;
    top: 2px;
    border-radius: 50%;
    background: var(--text-dim);
    transition: transform 0.15s, background 0.15s;
  }
  .switch input:checked + .slider {
    background: var(--accent);
    border-color: var(--accent);
  }
  .switch input:checked + .slider::before {
    transform: translateX(14px);
    background: #fff;
  }
  .switch input:disabled + .slider {
    opacity: 0.5;
    cursor: default;
  }
  .switch input:focus-visible + .slider {
    outline: 2px solid var(--accent);
    outline-offset: 2px;
  }
  select {
    font: inherit;
    color: var(--text);
    background: var(--bg);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 4px 6px;
  }
</style>
