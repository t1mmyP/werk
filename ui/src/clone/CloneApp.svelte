<script lang="ts">
  import { getCurrentWindow, LogicalSize, PhysicalPosition, Window } from "@tauri-apps/api/window";
  import { open } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import { api, entryOf, errorText, type Account } from "../lib/api";
  import { cloneApi, hostOfUrl, onClonePrefill, onCloneProgress, type ClonePrefill } from "../lib/cloneApi";
  import ProviderIcon from "../lib/ProviderIcon.svelte";
  import { onSettingsChanged, settingsApi } from "../lib/settingsApi";

  type Stage = "form" | "running" | "done";

  let stage = $state<Stage>("form");
  let accounts = $state<Account[]>([]);
  let url = $state("");
  let accountId = $state<string | null>(null);
  let accountTouched = $state(false);
  let parentDir = $state("");
  let folderName = $state("");
  let folderTouched = $state(false);
  let targetProblem = $state<string | null>(null);
  let log = $state<string[]>([]);
  let error = $state<string | null>(null);
  let clonedPath = $state<string | null>(null);
  let defaultAccountId: string | null = null;
  let logEl = $state<HTMLDivElement | null>(null);
  let winEl = $state<HTMLDivElement | null>(null);

  const WIDTH = 520;
  const RUN_HEIGHT = 320;
  let lastHeight = 0;
  let shown = false;

  /** The window has no frame and no resize handles: it is exactly as tall as its content. */
  async function fit() {
    if (!winEl) return;
    const height = stage === "form" ? Math.ceil(winEl.getBoundingClientRect().height) : RUN_HEIGHT;
    const win = getCurrentWindow();
    if (height !== lastHeight) {
      lastHeight = height;
      await win.setSize(new LogicalSize(WIDTH, height));
    }
    if (!shown) {
      shown = true;
      await centerOnMain(win).catch(() => {});
      await win.show();
    }
  }

  /** Puts the window in the middle of the main window (Tauri would use the screen's top left). */
  async function centerOnMain(win: Window) {
    const main = await Window.getByLabel("main");
    if (!main) return;
    const [pos, size, own] = await Promise.all([main.outerPosition(), main.outerSize(), win.outerSize()]);
    const x = Math.round(pos.x + (size.width - own.width) / 2);
    const y = Math.round(pos.y + (size.height - own.height) / 2);
    await win.setPosition(new PhysicalPosition(x, y));
  }

  $effect(() => {
    const el = winEl;
    if (!el) return;
    const ro = new ResizeObserver(() => fit());
    ro.observe(el);
    return () => ro.disconnect();
  });

  $effect(() => {
    stage;
    requestAnimationFrame(() => fit());
  });

  const account = $derived(accounts.find((a) => a.id === accountId) ?? null);
  const sep = $derived(parentDir.includes("/") && !parentDir.includes("\\") ? "/" : "\\");
  const path = $derived(parentDir && folderName ? `${parentDir.replace(/[\\/]+$/, "")}${sep}${folderName}` : "");
  const canClone = $derived(!!url.trim() && !!folderName.trim() && !targetProblem);

  function readHash(): ClonePrefill {
    try {
      return JSON.parse(decodeURIComponent(location.hash.slice(1)) || "{}");
    } catch {
      return {};
    }
  }

  function applyPrefill(p: ClonePrefill) {
    if (stage === "running") return;
    stage = "form";
    error = null;
    log = [];
    if (p.url && !(p.fromClipboard && url.trim())) {
      url = p.url;
      folderTouched = false;
    }
    if (p.accountId) {
      accountId = p.accountId;
      accountTouched = true;
    }
  }

  onMount(() => {
    load();
    applyPrefill(readHash());
    const unPrefill = onClonePrefill(applyPrefill);
    const unProgress = onCloneProgress((line) => {
      // git rewrites "Receiving objects: 42%" in place – do the same.
      const key = line.replace(/:.*$/, "");
      const last = log[log.length - 1];
      if (last && /\d+%/.test(line) && last.replace(/:.*$/, "") === key) log[log.length - 1] = line;
      else log = [...log, line].slice(-200);
      requestAnimationFrame(() => logEl?.scrollTo({ top: logEl.scrollHeight }));
    });
    const unSettings = onSettingsChanged(() => loadAccounts());
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && stage !== "running" && cloneApi.finish(null);
    window.addEventListener("keydown", onKey);
    return () => {
      unPrefill.then((f) => f());
      unProgress.then((f) => f());
      unSettings.then((f) => f());
      window.removeEventListener("keydown", onKey);
    };
  });

  async function load() {
    try {
      const d = await settingsApi.defaults();
      parentDir ||= d.projectsDir ?? "";
      defaultAccountId = d.defaultAccountId;
      await loadAccounts();
    } catch (e) {
      error = errorText(e);
    }
  }

  async function loadAccounts() {
    accounts = await api.listAccounts();
    if (accountId && !accounts.some((a) => a.id === accountId)) accountId = null;
    suggestAccount();
  }

  /** Until picked by hand: the account for the URL's host, else the default account. */
  function suggestAccount() {
    if (accountTouched) return;
    const host = hostOfUrl(url);
    const byHost = host ? accounts.filter((a) => a.host.toLowerCase() === host) : [];
    const pick =
      byHost.find((a) => a.id === defaultAccountId) ??
      byHost[0] ??
      (host ? null : accounts.find((a) => a.id === defaultAccountId)) ??
      null;
    accountId = pick?.id ?? null;
  }

  $effect(() => {
    const u = url;
    suggestAccount();
    if (folderTouched) return;
    cloneApi.folderName(u).then((f) => {
      if (!folderTouched && u === url) folderName = f;
    });
  });

  $effect(() => {
    const [p, f] = [parentDir, folderName];
    cloneApi.checkTarget(p, f).then((r) => {
      if (p === parentDir && f === folderName) targetProblem = r;
    });
  });

  async function browse() {
    const p = await open({ directory: true, title: "Clone into…", defaultPath: parentDir || undefined });
    if (typeof p === "string") parentDir = p;
  }

  async function clone() {
    if (!canClone) return;
    stage = "running";
    error = null;
    log = [];
    try {
      clonedPath = await cloneApi.clone({ url: url.trim(), parentDir, folderName: folderName.trim(), accountId });
      stage = "done";
    } catch (e) {
      error = errorText(e);
      stage = "form";
    }
  }

  function focus(el: HTMLInputElement) {
    requestAnimationFrame(() => el.focus());
  }
</script>

<div class="win" class:auto={stage === "form"} bind:this={winEl}>
  <div class="titlebar" data-tauri-drag-region>
    <span class="title" data-tauri-drag-region>Clone project</span>
    <button class="ghost close" title="Close" disabled={stage === "running"} onclick={() => cloneApi.finish(null)}>×</button>
  </div>
  <main>
    {#if stage === "form"}
      <div class="form">
        <label for="url">URL</label>
        <input
          id="url"
          bind:value={url}
          placeholder="https://… or git@host:owner/repo.git"
          spellcheck="false"
          use:focus
          onkeydown={(e) => e.key === "Enter" && clone()}
        />

        <label for="account">Account</label>
        <div class="row">
          <span class="icon">{#if account}<ProviderIcon name={entryOf(account).icons[0]} size={14} />{/if}</span>
          <select id="account" class="grow" bind:value={accountId} onchange={() => (accountTouched = true)}>
            <option value={null}>System git credentials</option>
            {#each accounts as a (a.id)}
              <option value={a.id}>{a.label} · {a.username}@{a.host}{a.hasToken || a.sshKeyPath ? "" : " (not connected)"}</option>
            {/each}
          </select>
          <button class="ghost square" title="Add account" onclick={() => settingsApi.openSettings("accounts")}>+</button>
        </div>

        <label for="parent">Clone to</label>
        <div class="row">
          <input id="parent" class="grow" bind:value={parentDir} placeholder="Folder" title={path} />
          <span class="dim">{sep}</span>
          <input class="folder" bind:value={folderName} oninput={() => (folderTouched = true)} spellcheck="false" placeholder="name" />
          <button class="ghost square" title="Browse…" onclick={browse}>…</button>
        </div>
      </div>
      {#if error}
        <div class="msg">{error}</div>
      {:else if targetProblem && url.trim()}
        <div class="msg">{targetProblem}</div>
      {/if}
    {:else}
      <div class="status">
        {#if stage === "running"}<span class="spin"></span>Cloning {folderName}…{:else}<span class="ok">✓</span><span class="mono path">{clonedPath}</span>{/if}
      </div>
      <div class="log mono" bind:this={logEl}>
        {#each log as line}<div>{line}</div>{/each}
      </div>
    {/if}
  </main>

  <footer>
    {#if stage === "form" && account}
      <span class="dim small ident" title="Commit identity">{account.authorName || "?"} &lt;{account.authorEmail || "?"}&gt;</span>
    {/if}
    <span class="grow"></span>
    {#if stage === "done"}
      <button class="ghost" onclick={() => cloneApi.finish(null)}>Close</button>
      <button class="primary" onclick={() => cloneApi.finish(clonedPath)}>Open project</button>
    {:else}
      <button class="ghost" disabled={stage === "running"} onclick={() => cloneApi.finish(null)}>Cancel</button>
      <button class="primary" disabled={!canClone || stage === "running"} onclick={clone}>
        {stage === "running" ? "Cloning…" : "Clone"}
      </button>
    {/if}
  </footer>
</div>

<style>
  :global(html),
  :global(body) {
    overflow: hidden;
  }
  .win {
    height: 100vh;
    display: flex;
    flex-direction: column;
    background: var(--bg);
    border: 1px solid var(--border);
  }
  .win.auto {
    height: auto;
  }
  .titlebar {
    display: flex;
    align-items: center;
    height: 30px;
    padding-left: 12px;
    user-select: none;
  }
  .title {
    flex: 1;
    font-size: 12px;
    font-weight: 600;
    color: var(--text-dim);
  }
  .close {
    width: 40px;
    height: 30px;
    padding: 0;
    border-radius: 0;
    font-size: 16px;
  }
  .close:hover:not(:disabled) {
    background: #c42b1c;
    color: #fff;
  }
  main {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    padding: 4px 12px 10px;
  }
  .form {
    display: grid;
    grid-template-columns: 64px minmax(0, 1fr);
    align-items: center;
    gap: 8px 10px;
  }
  .form label {
    font-size: 12px;
    color: var(--text-dim);
  }
  input,
  select {
    min-width: 0;
    font-size: 13px;
    color: var(--text);
  }
  select {
    font: inherit;
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: 5px;
    padding: 5px 6px;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .icon {
    display: inline-flex;
    width: 14px;
    flex: none;
  }
  .folder {
    width: 130px;
    flex: none;
  }
  .square {
    width: 28px;
    padding: 4px 0;
    flex: none;
    text-align: center;
  }
  .msg {
    margin-top: 10px;
    padding: 6px 8px;
    border-radius: 5px;
    font-size: 12px;
    background: var(--deleted-bg);
    color: var(--deleted);
    white-space: pre-wrap;
  }
  .status {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 8px;
    font-size: 12px;
    min-width: 0;
  }
  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ok {
    color: var(--added);
  }
  .log {
    flex: 1;
    min-height: 60px;
    overflow: auto;
    padding: 6px 8px;
    font-size: 11px;
    line-height: 1.45;
    color: var(--text-dim);
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: 5px;
    white-space: pre-wrap;
    word-break: break-all;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-top: 1px solid var(--border);
  }
  .small {
    font-size: 11px;
  }
  .ident {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .spin {
    flex: none;
    width: 11px;
    height: 11px;
    border: 2px solid var(--text-dim);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 0.8s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
