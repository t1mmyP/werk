<script lang="ts">
  import "@fontsource/bitcount-single/latin-500.css";
  import { homeDir, join } from "@tauri-apps/api/path";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import AccountsView from "../AccountsView.svelte";
  import { api, errorText, type Account, type EditorInfo } from "../api";
  import EditorPicker from "../EditorPicker.svelte";
  import Icon from "../Icon.svelte";
  import { announceSettingsChanged, settingsApi, type FoundRepo } from "../settingsApi";
  import WindowControls from "../WindowControls.svelte";
  import { dragRegion, isMac } from "../window";
  import Intro from "./Intro.svelte";

  let {
    recent,
    onAdd,
    onClose,
  }: {
    /** Projects already in the list (shown as such in the scan). */
    recent: string[];
    /** Adds the chosen projects to the start screen. */
    onAdd: (paths: string[]) => void;
    /** Setup finished or skipped. */
    onClose: () => void;
  } = $props();

  const STEPS = [
    { id: "folder", label: "Projects folder" },
    { id: "editor", label: "Text editor" },
    { id: "accounts", label: "Git accounts" },
    { id: "projects", label: "Your projects" },
  ] as const;

  let stage = $state<"intro" | "setup" | "done">("intro");
  let step = $state(0);
  /** Direction of the last page change, for the slide. */
  let dir = $state(1);
  let error = $state<string | null>(null);
  let leaving = $state(false);

  // ---- settings being set up -------------------------------------------------

  let projectsDir = $state("");
  let editor = $state<string | null>(null);
  let editors = $state<EditorInfo[] | null>(null);
  let accounts = $state<Account[]>([]);
  let defaultAccountId = $state<string | null>(null);

  onMount(async () => {
    api.listEditors().then((e) => (editors = e), () => (editors = []));
    try {
      const d = await settingsApi.defaults();
      editor = d.editor;
      defaultAccountId = d.defaultAccountId;
      projectsDir = d.projectsDir ?? (await join(await homeDir(), "Projects"));
    } catch (e) {
      error = errorText(e);
    }
    loadAccounts();
  });

  async function loadAccounts() {
    try {
      const [a, d] = await Promise.all([api.listAccounts(), settingsApi.defaults()]);
      accounts = a;
      defaultAccountId = d.defaultAccountId;
      // With a single account there is nothing to choose.
      if (a.length === 1 && !d.defaultAccountId) await saveDefaults({ defaultAccountId: a[0].id });
    } catch (e) {
      error = errorText(e);
    }
  }

  /** Read-modify-write: the accounts view saves the defaults too. */
  async function saveDefaults(patch: Partial<Awaited<ReturnType<typeof settingsApi.defaults>>>) {
    const d = await settingsApi.defaults();
    const next = { ...d, ...patch };
    await settingsApi.saveDefaults(next);
    if ("defaultAccountId" in patch) defaultAccountId = next.defaultAccountId;
    await announceSettingsChanged("general");
  }

  async function browse() {
    const path = await open({ directory: true, title: "Folder for your projects", defaultPath: projectsDir || undefined });
    if (typeof path === "string") projectsDir = path;
  }

  // ---- projects found ----------------------------------------------------------

  let found = $state<FoundRepo[]>([]);
  let picked = $state<Record<string, boolean>>({});
  let scanning = $state(false);
  let scanned = $state<string | null>(null);
  let scanError = $state<string | null>(null);

  const key = (p: string) => p.replace(/[\\/]+$/, "").replace(/\//g, "\\").toLowerCase();
  const known = $derived(new Set(recent.map(key)));
  const fresh = $derived(found.filter((r) => !known.has(key(r.path))));
  const chosen = $derived(fresh.filter((r) => picked[r.path]));

  async function scan(root: string) {
    if (!root) return;
    scanning = true;
    scanError = null;
    try {
      const repos = await settingsApi.scanGitRepos(root);
      const have = new Set(found.map((r) => key(r.path)));
      const added = repos.filter((r) => !have.has(key(r.path)));
      for (const r of added) picked[r.path] = true;
      found = [...found, ...added];
      scanned = root;
    } catch (e) {
      scanError = errorText(e);
    } finally {
      scanning = false;
    }
  }

  async function scanOther() {
    const path = await open({ directory: true, title: "Look for projects in…" });
    if (typeof path === "string") await scan(path);
  }

  function setAll(on: boolean) {
    for (const r of fresh) picked[r.path] = on;
  }

  function originLabel(url: string | null): string {
    if (!url) return "local only";
    const m = url.match(/^(?:[a-z+]+:\/\/)?(?:[^@/]+@)?([^/:]+)[:/](.+?)(?:\.git)?\/?$/i);
    return m ? `${m[1]}/${m[2]}` : url;
  }

  // ---- navigation --------------------------------------------------------------

  let saving = $state(false);

  async function next() {
    error = null;
    saving = true;
    try {
      const id = STEPS[step].id;
      if (id === "folder") {
        await saveDefaults({ projectsDir: projectsDir.trim() || null });
        // The scan starts now, so the list is (nearly) ready on the last page.
        if (projectsDir.trim() && scanned !== projectsDir.trim()) scan(projectsDir.trim());
      } else if (id === "editor") {
        await saveDefaults({ editor });
      } else if (id === "projects") {
        if (chosen.length) onAdd(chosen.map((r) => r.path));
        stage = "done";
        return;
      }
      dir = 1;
      step++;
    } catch (e) {
      error = errorText(e);
    } finally {
      saving = false;
    }
  }

  function back() {
    error = null;
    dir = -1;
    step--;
  }

  function finish() {
    leaving = true;
    setTimeout(onClose, 380);
  }

  function slide(_: Element, { d }: { d: number }) {
    return {
      duration: 320,
      css: (t: number) => {
        const e = 1 - Math.pow(1 - t, 3);
        return `opacity:${e};transform:translateX(${(1 - e) * 40 * d}px)`;
      },
    };
  }
</script>

<div class="first-boot" class:leaving>
  <header use:dragRegion class:mac={isMac}>
    {#if stage !== "intro"}<span class="wordmark">werk.</span>{/if}
    <span class="spacer"></span>
    <WindowControls />
  </header>

  {#if stage === "intro"}
    <Intro onDone={() => (stage = "setup")} />
  {:else if stage === "setup"}
    <div class="setup">
      <ol class="steps">
        {#each STEPS as s, i (s.id)}
          <li class:active={i === step} class:done={i < step}>
            <span class="num">{#if i < step}<Icon name="check" size={12} />{:else}{i + 1}{/if}</span>
            {s.label}
          </li>
        {/each}
      </ol>

      <div class="page-wrap">
        {#key step}
          <section class="page" in:slide={{ d: dir }}>
            {#if STEPS[step].id === "folder"}
              <p class="kicker">Step 1 of {STEPS.length}</p>
              <h1>Where do your projects live?</h1>
              <p class="lead">
                New projects and clones go into this folder. werk. also looks here for projects you already have.
              </p>
              <div class="row">
                <input class="grow path" bind:value={projectsDir} placeholder="e.g. D:\Projects" spellcheck="false" />
                <button onclick={browse}><Icon name="folder" size={14} /> Browse…</button>
              </div>
              <p class="hint">You can change this later in Settings → General.</p>
            {:else if STEPS[step].id === "editor"}
              <p class="kicker">Step 2 of {STEPS.length}</p>
              <h1>Which text editor do you use?</h1>
              <p class="lead">
                <kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>E</kbd> opens a project in it. A project can pick its own later.
              </p>
              {#if editors === null}
                <p class="hint">Looking for editors…</p>
              {:else}
                <EditorPicker {editors} bind:value={editor} defaultLabel="Automatic" defaultEditor={editors[0] ?? null} />
                {#if !editors.length}
                  <p class="hint">
                    No editor found. werk. looks for VS Code, Cursor, Zed, Rider, Visual Studio, Sublime Text and more.
                  </p>
                {/if}
              {/if}
            {:else if STEPS[step].id === "accounts"}
              <p class="kicker">Step 3 of {STEPS.length}</p>
              <h1>Connect your git accounts</h1>
              <p class="lead">Sign in to GitHub, GitLab, Gitea or your own server to clone, push and create repositories.</p>
              <div class="accounts">
                <AccountsView onChanged={() => (announceSettingsChanged("accounts"), loadAccounts())} />
              </div>
              {#if accounts.length > 1}
                <label class="field">
                  Default account for new projects
                  <select
                    value={defaultAccountId}
                    onchange={(e) => saveDefaults({ defaultAccountId: (e.currentTarget as HTMLSelectElement).value || null }).catch((x) => (error = errorText(x)))}
                  >
                    <option value="">Local only (no hosting)</option>
                    {#each accounts as a (a.id)}
                      <option value={a.id}>{a.label} — {a.username} @ {a.host}</option>
                    {/each}
                  </select>
                </label>
              {:else if accounts.length === 1}
                <p class="hint">{accounts[0].label} is your default account for new projects.</p>
              {/if}
            {:else}
              <p class="kicker">Step 4 of {STEPS.length}</p>
              <h1>Your projects</h1>
              <p class="lead">
                {#if scanning}
                  Looking for git projects{scanned ? "" : ` in ${projectsDir}`}…
                {:else if found.length}
                  Found {found.length} git project{found.length === 1 ? "" : "s"}. Pick the ones to show on the start screen.
                {:else if scanned}
                  No git projects in {scanned} yet. Add a folder, or clone one later.
                {:else}
                  Pick a folder to look for git projects in.
                {/if}
              </p>
              <div class="row tools">
                <button onclick={scanOther} disabled={scanning}><Icon name="search" size={14} /> Look in another folder…</button>
                {#if fresh.length > 1}
                  <span class="spacer"></span>
                  <button class="ghost" onclick={() => setAll(true)}>Select all</button>
                  <button class="ghost" onclick={() => setAll(false)}>None</button>
                {/if}
              </div>
              {#if scanError}<p class="error">{scanError}</p>{/if}
              <ul class="repos">
                {#if scanning && !found.length}
                  {#each [0, 1, 2] as i (i)}<li class="skeleton" style="--i:{i}"></li>{/each}
                {/if}
                {#each found as r (r.path)}
                  {@const already = known.has(key(r.path))}
                  <li>
                    <label class:off={already}>
                      <input type="checkbox" disabled={already} checked={already || !!picked[r.path]} onchange={(e) => (picked[r.path] = e.currentTarget.checked)} />
                      <span class="repo-text">
                        <span class="repo-name">{r.name}</span>
                        <span class="repo-path">{r.path}</span>
                      </span>
                      <span class="origin">{already ? "already added" : originLabel(r.origin)}</span>
                    </label>
                  </li>
                {/each}
              </ul>
            {/if}
          </section>
        {/key}
      </div>

      {#if error}<p class="error page-error">{error}</p>{/if}

      <footer>
        <button class="ghost dim" onclick={finish}>Skip setup</button>
        <span class="spacer"></span>
        {#if step > 0}<button onclick={back} disabled={saving}>Back</button>{/if}
        <button class="primary" onclick={next} disabled={saving || (STEPS[step].id === "projects" && scanning)}>
          {#if STEPS[step].id === "projects"}
            {chosen.length ? `Add ${chosen.length} project${chosen.length === 1 ? "" : "s"}` : "Finish"}
          {:else}
            Continue
          {/if}
        </button>
      </footer>
    </div>
  {:else}
    <div class="done">
      <div class="done-mark">werk<span>.</span></div>
      <h1>Your Werkstatt is ready.</h1>
      <p class="lead">
        {chosen.length ? `${chosen.length} project${chosen.length === 1 ? " is" : "s are"} waiting for you.` : "Open, clone or create your first project."}
      </p>
      <button class="primary big" onclick={finish}>Start werking</button>
    </div>
  {/if}
</div>

<style>
  .first-boot {
    position: fixed;
    inset: 0;
    z-index: 100;
    display: flex;
    flex-direction: column;
    background: var(--bg);
    animation: fade-in 0.3s ease;
  }
  .first-boot.leaving {
    animation: fade-out 0.38s ease forwards;
  }
  @keyframes fade-in {
    from {
      opacity: 0;
    }
  }
  @keyframes fade-out {
    to {
      opacity: 0;
      transform: scale(1.02);
    }
  }
  header {
    height: 36px;
    flex: none;
    display: flex;
    align-items: center;
    padding-left: 16px;
    user-select: none;
  }
  header.mac {
    padding-left: 84px;
  }
  .wordmark {
    font-family: "Bitcount Single", var(--mono);
    font-size: 17px;
    color: #fff;
    animation: fade-in 0.4s ease;
  }
  .spacer {
    flex: 1;
  }

  /* ---- setup ---- */
  .setup {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    width: min(760px, 100%);
    margin: 0 auto;
    padding: 8px 28px 0;
    animation: fade-in 0.4s ease;
  }
  .steps {
    display: flex;
    gap: 6px;
    margin: 0 0 8px;
    padding: 0;
    list-style: none;
  }
  .steps li {
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    padding-top: 10px;
    border-top: 2px solid var(--border);
    color: var(--text-dim);
    font-size: 12px;
    transition: border-color 0.3s, color 0.3s;
  }
  .steps li.active,
  .steps li.done {
    border-top-color: #fff;
    color: var(--text);
  }
  .num {
    width: 20px;
    height: 20px;
    flex: none;
    display: grid;
    place-items: center;
    border-radius: 50%;
    border: 1px solid var(--border);
    font-size: 11px;
    font-weight: 600;
  }
  .active .num {
    border-color: #fff;
  }
  .done .num {
    background: #fff;
    border-color: #fff;
    color: var(--accent-fg);
  }
  .page-wrap {
    flex: 1;
    min-height: 0;
    display: grid;
    overflow: hidden;
  }
  .page {
    grid-area: 1 / 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: 28px 2px 12px;
    overflow: auto;
  }
  .kicker {
    margin: 0 0 6px;
    font-size: 11px;
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-dim);
  }
  h1 {
    margin: 0;
    font-size: 26px;
    font-weight: 700;
    color: #fff;
  }
  .lead {
    margin: 8px 0 22px;
    color: var(--text-dim);
    font-size: 14px;
    line-height: 1.5;
  }
  .hint {
    margin: 10px 0 0;
    color: var(--text-dim);
    font-size: 12px;
  }
  kbd {
    padding: 1px 5px;
    border: 1px solid var(--border);
    border-bottom-width: 2px;
    border-radius: 4px;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--text);
  }
  .row {
    display: flex;
    gap: 8px;
    align-items: center;
  }
  .row button {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    flex: none;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  input.path,
  select {
    font: inherit;
    color: var(--text);
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 8px 10px;
  }
  input.path {
    font-family: var(--mono);
    font-size: 13px;
  }
  input.path:focus,
  select:focus {
    outline: none;
    border-color: var(--border-hover);
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 14px;
    font-size: 12px;
    color: var(--text-dim);
  }
  .accounts {
    height: min(420px, 48vh);
    flex: none;
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
  }
  .tools {
    margin-bottom: 10px;
  }
  .repos {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: auto;
    min-height: 60px;
  }
  .repos:empty {
    display: none;
  }
  .repos li + li {
    border-top: 1px solid var(--border);
  }
  .repos label {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 9px 12px;
    cursor: pointer;
    animation: fade-in 0.25s ease;
  }
  .repos label:hover {
    background: var(--accent-soft);
  }
  .repos label.off {
    cursor: default;
    opacity: 0.55;
  }
  .repos input {
    accent-color: #fff;
  }
  .repo-text {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .repo-name {
    font-weight: 600;
  }
  .repo-path,
  .origin {
    font-size: 11px;
    color: var(--text-dim);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .repo-path {
    font-family: var(--mono);
  }
  .origin {
    max-width: 40%;
  }
  .skeleton {
    height: 49px;
    background: linear-gradient(90deg, transparent, var(--accent-soft), transparent);
    background-size: 200% 100%;
    animation: shimmer 1.2s linear infinite;
    animation-delay: calc(var(--i) * 0.15s);
  }
  @keyframes shimmer {
    from {
      background-position: 100% 0;
    }
    to {
      background-position: -100% 0;
    }
  }
  .error {
    color: #ffb4b0;
    font-size: 12px;
    white-space: pre-wrap;
  }
  .page-error {
    margin: 0 0 8px;
  }
  footer {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 14px 0 20px;
    border-top: 1px solid var(--border);
  }
  footer button {
    padding: 7px 18px;
    border-radius: 7px;
  }
  .dim {
    color: var(--text-dim);
  }

  /* ---- done ---- */
  .done {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    text-align: center;
    padding: 24px;
    animation: fade-in 0.5s ease;
  }
  .done-mark {
    font-family: "Bitcount Single", var(--mono);
    font-size: 84px;
    line-height: 1;
    color: #fff;
    margin-bottom: 24px;
    text-shadow: 0 0 40px rgba(255, 255, 255, 0.25);
  }
  .done-mark span {
    display: inline-block;
    animation: bounce 0.6s cubic-bezier(0.3, 1.6, 0.5, 1) 0.2s both;
  }
  @keyframes bounce {
    from {
      transform: translateY(-0.8em);
      opacity: 0;
    }
  }
  .big {
    margin-top: 6px;
    padding: 9px 26px;
    font-size: 14px;
    border-radius: 8px;
  }
</style>
