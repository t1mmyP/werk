<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import { api, errorText, type Account, type AppSettings, type EditorInfo, type Environment, type TerminalInfo } from "../lib/api";
  import EditorPicker from "../lib/EditorPicker.svelte";
  import { announceSettingsChanged, onSettingsChanged, settingsApi, showFirstBoot, type Defaults, type TerminalKind } from "../lib/settingsApi";

  let defaults = $state<Defaults | null>(null);
  let accounts = $state<Account[]>([]);
  let app = $state<AppSettings>({ githubClientId: null });
  let env = $state<Environment | null>(null);
  let editors = $state<EditorInfo[] | null>(null);
  /** Installed terminal apps (macOS); Terminal.app is the "system" entry. */
  let terminals = $state<TerminalInfo[]>([]);
  let message = $state<{ ok: boolean; text: string } | null>(null);
  let busy = $state(false);

  // Kept in localStorage (shared with the main window); see ChangesView's discard.
  const SKIP_DISCARD_CONFIRM_KEY = "werk.discard.skipConfirm";
  let askDiscard = $state(localStorage.getItem(SKIP_DISCARD_CONFIRM_KEY) !== "1");

  const isWindows = navigator.userAgent.includes("Windows");
  const isMac = navigator.userAgent.includes("Mac");
  const terminalOptions: { kind: TerminalKind; label: string }[] = isWindows
    ? [
        { kind: "system", label: "Windows Terminal (default profile)" },
        { kind: "powerShell", label: "PowerShell" },
        { kind: "cmd", label: "Command Prompt" },
        { kind: "gitBash", label: "Git Bash" },
        { kind: "wsl", label: "WSL" },
        { kind: "custom", label: "Custom command…" },
      ]
    : [
        { kind: "system", label: isMac ? "Terminal" : "System terminal" },
        { kind: "custom", label: "Custom command…" },
      ];
  // The select's value: a kind, or "app:<id>" for an installed terminal app.
  const terminalChoice = $derived(
    defaults ? (defaults.terminal.kind === "app" ? `app:${defaults.terminal.app ?? ""}` : defaults.terminal.kind) : "system",
  );
  const missingTerminal = $derived(
    defaults?.terminal.kind === "app" && !terminals.some((t) => t.id === defaults?.terminal.app)
      ? (defaults.terminal.app ?? "")
      : null,
  );
  function chooseTerminal(value: string) {
    if (!defaults) return;
    if (value.startsWith("app:")) {
      defaults.terminal.kind = "app";
      defaults.terminal.app = value.slice(4);
    } else {
      defaults.terminal.kind = value as TerminalKind;
    }
  }
  const customPlaceholder = isWindows
    ? 'e.g. wt -p "Ubuntu" -d {path}'
    : isMac
      ? "e.g. open -a iTerm {path}"
      : "e.g. alacritty --working-directory {path}";

  onMount(() => {
    load();
    api.environment().then((e) => (env = e));
    api.listEditors().then((e) => (editors = e), () => (editors = []));
    api.listTerminals().then((t) => (terminals = t.filter((x) => x.id !== "terminal")), () => (terminals = []));
    // "Don't ask again" ticked in the main window while this pane is open.
    const onStorage = (e: StorageEvent) => {
      if (e.key === SKIP_DISCARD_CONFIRM_KEY) askDiscard = e.newValue !== "1";
    };
    window.addEventListener("storage", onStorage);
    const un = onSettingsChanged((w) => w === "accounts" && api.listAccounts().then((a) => (accounts = a)));
    return () => {
      window.removeEventListener("storage", onStorage);
      un.then((f) => f());
    };
  });

  async function load() {
    try {
      const [d, a, s] = await Promise.all([settingsApi.defaults(), api.listAccounts(), api.appSettings()]);
      defaults = d;
      accounts = a;
      app = s.settings;
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    }
  }

  async function browse() {
    const path = await open({ directory: true, title: "Folder for new projects" });
    if (typeof path === "string" && defaults) defaults.projectsDir = path;
  }

  async function save() {
    if (!defaults) return;
    busy = true;
    message = null;
    try {
      await settingsApi.saveDefaults($state.snapshot(defaults));
      await api.saveAppSettings({ githubClientId: app.githubClientId?.trim() || null });
      if (askDiscard) localStorage.removeItem(SKIP_DISCARD_CONFIRM_KEY);
      else localStorage.setItem(SKIP_DISCARD_CONFIRM_KEY, "1");
      await announceSettingsChanged("general");
      message = { ok: true, text: "Saved" };
      await load();
    } catch (e) {
      message = { ok: false, text: errorText(e) };
    } finally {
      busy = false;
    }
  }
</script>

<div class="pane-body">
  <div class="inner">
    <h2>General</h2>
    <p class="lead dim">Defaults for new projects and how werk. opens a project's folder.</p>

    {#if defaults}
      <div class="section">
        <h3>New projects</h3>
        <p class="hint dim">werk. preselects these values. It also remembers your last choices.</p>
        <label class="field">Projects folder
          <div class="row">
            <input class="grow" bind:value={defaults.projectsDir} placeholder="e.g. D:\Projects" />
            <button onclick={browse}>Browse…</button>
          </div>
        </label>
        <div class="cols">
          <label class="field">Default branch
            <input bind:value={defaults.defaultBranch} placeholder="main" />
          </label>
          <label class="field">Hosting account
            <select bind:value={defaults.defaultAccountId}>
              <option value={null}>Local only (no hosting)</option>
              {#each accounts as a (a.id)}
                <option value={a.id}>{a.label} — {a.username} @ {a.host}</option>
              {/each}
            </select>
          </label>
        </div>
        <label class="check">
          <input type="checkbox" bind:checked={defaults.privateRepos} /> Create hosted repositories as private
        </label>
      </div>

      <div class="section">
        <h3>Terminal</h3>
        <p class="hint dim">Ctrl+Alt+T opens this terminal in the open project's folder.</p>
        <label class="field">Open with
          <select value={terminalChoice} onchange={(e) => chooseTerminal(e.currentTarget.value)}>
            {#each terminalOptions.filter((o) => o.kind !== "custom") as o (o.kind)}
              <option value={o.kind}>{o.label}</option>
            {/each}
            {#each terminals as t (t.id)}
              <option value={`app:${t.id}`} title={t.path}>{t.name}</option>
            {/each}
            {#if missingTerminal !== null}
              <option value={`app:${missingTerminal}`}>{missingTerminal} (not installed)</option>
            {/if}
            <option value="custom">Custom command…</option>
          </select>
        </label>
        {#if defaults.terminal.kind === "custom"}
          <label class="field">Command
            <input bind:value={defaults.terminal.command} placeholder={customPlaceholder} />
          </label>
          <p class="hint dim">Runs in the project folder. <code>{"{path}"}</code> is replaced by the quoted folder path.</p>
        {/if}
      </div>

      <div class="section">
        <h3>Text editor</h3>
        <p class="hint dim">
          Ctrl+Alt+E opens the project folder in this editor. A project can pick its own in Project settings.
        </p>
        {#if editors}
          <EditorPicker {editors} bind:value={defaults.editor} defaultLabel="Automatic" defaultEditor={editors[0] ?? null} />
        {/if}
        {#if editors && !editors.length}
          <p class="hint dim">No editor found. werk. looks for VS Code, Cursor, Zed, Rider, Visual Studio, Sublime Text and more.</p>
        {/if}
      </div>

      <div class="section">
        <h3>Confirmations</h3>
        <label class="check">
          <input type="checkbox" bind:checked={askDiscard} /> Ask before discarding changes
        </label>
        <p class="hint dim">Turned off by "Don't ask again" in the discard dialog.</p>
      </div>

      <div class="section">
        <h3>GitHub sign-in</h3>
        <p class="hint dim">
          "Sign in with browser" needs the Client ID of a GitHub OAuth App with Device Flow enabled. Leave it empty
          to use the one built into werk. (if any).
        </p>
        <label class="field">OAuth Client ID
          <input bind:value={app.githubClientId} placeholder="Ov23li…" />
        </label>
      </div>

      <div class="actions">
        <span class="grow"></span>
        <button class="primary" disabled={busy} onclick={save}>Save</button>
      </div>
    {/if}
    {#if message}<div class="msg" class:ok={message.ok}>{message.text}</div>{/if}

    {#if env?.channel === "dev"}
      <div class="section">
        <h3>Developer</h3>
        <p class="hint dim">Only in DEV builds. Shows the first-boot setup in the main window again.</p>
        <button onclick={() => showFirstBoot()}>Show first-boot screen</button>
      </div>
    {/if}

    <div class="section env">
      <h3>Environment</h3>
      {#if env}
        <div class="dim">{env.gitVersion ?? "git not found on PATH. Install git to commit and sync."}</div>
        <div class="dim">{env.lfsVersion ?? "Git LFS not installed. It is required for Unity/Unreal binary assets."}</div>
      {/if}
    </div>
  </div>
</div>

<style>
  .env {
    margin-top: 24px;
    display: flex;
    flex-direction: column;
    gap: 4px;
    font-size: 12px;
  }
</style>
