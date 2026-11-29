<script lang="ts">
  // "Sign in with GitHub" via OAuth device flow, including the one-time setup
  // of the OAuth App's Client ID when none is configured yet.
  import { openUrl } from "@tauri-apps/plugin-opener";
  import { onDestroy, onMount } from "svelte";
  import { api, errorText, type Account, type DeviceCode } from "./api";

  let {
    host = "github.com",
    accountId,
    onDone,
  }: { host?: string; accountId?: string; onDone: (a: Account) => void } = $props();

  let available = $state<boolean | null>(null);
  let clientId = $state("");
  let showSetup = $state(false);
  let code = $state<DeviceCode | null>(null);
  let copied = $state(false);
  let error = $state<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | null = null;
  let cancelled = false;

  onMount(async () => {
    try {
      const s = await api.appSettings();
      available = s.githubLoginAvailable;
      clientId = s.settings.githubClientId ?? "";
    } catch (e) {
      error = errorText(e);
    }
  });
  onDestroy(stop);

  function stop() {
    cancelled = true;
    if (timer) clearTimeout(timer);
    timer = null;
    code = null;
  }

  async function saveClientId() {
    error = null;
    try {
      await api.saveAppSettings({ githubClientId: clientId.trim() || null });
      available = !!clientId.trim();
      showSetup = false;
    } catch (e) {
      error = errorText(e);
    }
  }

  async function start() {
    error = null;
    cancelled = false;
    try {
      code = await api.githubLoginStart(host);
      await copyAndOpen();
      schedule(code.interval);
    } catch (e) {
      code = null;
      error = errorText(e);
    }
  }

  async function copyAndOpen() {
    if (!code) return;
    try {
      await navigator.clipboard.writeText(code.userCode);
      copied = true;
    } catch {
      copied = false;
    }
    await openUrl(code.verificationUri);
  }

  function schedule(seconds: number) {
    timer = setTimeout(() => poll(seconds), seconds * 1000);
  }

  async function poll(interval: number) {
    if (!code || cancelled) return;
    try {
      const r = await api.githubLoginPoll(host, code.deviceCode, accountId);
      if (cancelled) return;
      if (r.status === "done" && r.account) {
        stop();
        onDone(r.account);
      } else {
        schedule(r.status === "slow_down" ? interval + 5 : interval);
      }
    } catch (e) {
      stop();
      error = errorText(e);
    }
  }

  const registerUrl = $derived(
    `https://${host === "github.com" || !host ? "github.com" : host}/settings/applications/new`,
  );
</script>

{#if code}
  <div class="device">
    <div class="dim">Enter this code on GitHub{copied ? " (copied to clipboard)" : ""}:</div>
    <div class="code mono">{code.userCode}</div>
    <div class="row">
      <button onclick={copyAndOpen}>Copy code &amp; open GitHub ↗</button>
      <span class="spacer"></span>
      <span class="dim waiting">Waiting for confirmation…</span>
      <button class="ghost" onclick={stop}>Cancel</button>
    </div>
  </div>
{:else if available}
  <button class="primary big" onclick={start}>Sign in with GitHub</button>
  <button class="ghost tiny-link" onclick={() => (showSetup = !showSetup)}>OAuth app settings</button>
{:else if available === false}
  <button class="primary big" onclick={() => (showSetup = true)}>Sign in with GitHub</button>
{/if}

{#if showSetup}
  <div class="setup">
    <strong>One-time setup for browser sign-in</strong>
    <p class="dim">
      GitHub only allows browser sign-in for registered apps. Register werk. once in your GitHub account; the
      Client ID is not a secret.
    </p>
    <ol>
      <li><button class="ghost linkish" onclick={() => openUrl(registerUrl)}>Open "New OAuth App" on GitHub ↗</button></li>
      <li>Application name <code>werk.</code>, Homepage URL and Callback URL e.g. <code>http://127.0.0.1</code> (not used)</li>
      <li>Tick <b>Enable Device Flow</b>, click <i>Register application</i></li>
      <li>Copy the <b>Client ID</b> and paste it here:</li>
    </ol>
    <div class="row">
      <input class="grow mono" bind:value={clientId} placeholder="Ov23li…" />
      <button class="primary" onclick={saveClientId} disabled={!clientId.trim()}>Save</button>
    </div>
  </div>
{/if}

{#if error}<div class="msg">{error}</div>{/if}

<style>
  .big {
    width: 100%;
    padding: 9px;
    font-weight: 600;
  }
  .tiny-link {
    font-size: 11px;
    color: var(--text-dim);
    padding: 2px 0;
  }
  .device {
    border: 1px solid var(--accent);
    border-radius: 8px;
    padding: 12px;
    background: var(--accent-soft);
  }
  .code {
    font-size: 28px;
    letter-spacing: 0.15em;
    font-weight: 700;
    margin: 8px 0 12px;
    user-select: all;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .spacer,
  .grow {
    flex: 1;
  }
  .waiting {
    font-size: 12px;
  }
  .setup {
    margin-top: 10px;
    border: 1px solid var(--border);
    border-radius: 8px;
    padding: 12px;
    background: var(--bg);
  }
  .setup p {
    margin: 6px 0;
  }
  ol {
    margin: 6px 0 10px;
    padding-left: 20px;
    line-height: 1.7;
  }
  code {
    font-family: var(--mono);
    background: var(--bg-3);
    padding: 0 4px;
    border-radius: 3px;
  }
  .linkish {
    color: var(--accent);
    padding: 0;
  }
  .msg {
    margin-top: 10px;
    padding: 8px 10px;
    border-radius: 5px;
    background: rgba(229, 96, 90, 0.15);
    color: #ffb4b0;
  }
</style>
