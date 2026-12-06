<script lang="ts">
  import "@fontsource/bitcount-single/latin-500.css";
  import { ask } from "@tauri-apps/plugin-dialog";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { bindRepo, errorText, relativeTime } from "../lib/api";
  import {
    assetsApi,
    bindAssetsRepo,
    kindLabel,
    nextLabel,
    type AssetDetail,
    type AssetTestState,
    type AssetVersion,
    type RestoreMode,
  } from "../lib/assetsApi";
  import AssetEditDialog from "../lib/assets/AssetEditDialog.svelte";
  import AssetFiles from "../lib/assets/AssetFiles.svelte";
  import DependencyGraph from "../lib/assets/DependencyGraph.svelte";
  import { forgetPictures } from "../lib/assets/files";
  import { loadPublisherContext } from "../lib/assets/publisher.svelte";
  import PublisherBadge from "../lib/assets/PublisherBadge.svelte";
  import PublishDialog from "../lib/assets/PublishDialog.svelte";
  import RestoreDialog from "../lib/assets/RestoreDialog.svelte";
  import TestBanner from "../lib/assets/TestBanner.svelte";
  import Icon from "../lib/Icon.svelte";
  import WindowControls from "../lib/WindowControls.svelte";
  import { dragRegion, isMac } from "../lib/window";

  // One asset in its own window, opened from the Assets table with
  // `#{"repo": "...", "id": "..."}` (see app/src/assets.rs).
  const target: { repo: string; id: string } = (() => {
    try {
      return JSON.parse(decodeURIComponent(location.hash.slice(1)));
    } catch {
      return { repo: "", id: "" };
    }
  })();
  bindAssetsRepo(target.repo || null);
  // Previews (Unreal, TouchDesigner, file bytes) read from the same project.
  bindRepo(target.repo || null);
  const projectName = target.repo.split(/[\\/]/).filter(Boolean).pop() ?? "";

  let detail = $state<AssetDetail | null>(null);
  let error = $state<string | null>(null);
  let test = $state<AssetTestState | null>(null);
  let kinds = $state<string[]>([]);
  let hasRemote = $state(false);
  let thumb = $state<string | null>(null);
  let tab = $state<"versions" | "files" | "deps">("versions");
  let fileMode = $state<"grid" | "list" | "preview">("grid");
  let fileFocus = $state<string | null>(null);
  /** Bumped on every reload so previews and the graph read the files again. */
  let reloadKey = $state(0);
  let lastState = "";
  let message = $state<{ text: string; tone: "ok" | "warn" } | null>(null);

  let editing = $state(false);
  let publishing = $state(false);
  let restoring = $state<{ version: AssetVersion; mode: RestoreMode } | null>(null);

  async function load() {
    try {
      const [d, list] = await Promise.all([assetsApi.detail(target.id), assetsApi.list()]);
      if (test && !list.test && message?.text.startsWith("Testing")) message = null;
      detail = d;
      test = list.test;
      kinds = list.kinds;
      hasRemote = list.hasRemote;
      error = null;
      document.title = `${d.asset.name} – Asset`;
      const state = JSON.stringify([d.asset.dirty, d.asset.members, d.asset.latest?.commit, d.commits[0]?.id, d.files.count]);
      if (state !== lastState) {
        lastState = state;
        reloadKey++;
      }
    } catch (e) {
      error = errorText(e);
    }
  }

  async function loadThumb() {
    thumb = await assetsApi.thumbnail(target.id).catch(() => null);
  }

  onMount(() => {
    load();
    loadThumb();
    loadPublisherContext();
    // Changes made in the main window (commits, other tests) show up on focus.
    const onFocus = () => {
      forgetPictures();
      load();
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  });

  function done(text: string, tone: "ok" | "warn" = "ok") {
    message = { text, tone };
    load();
  }

  async function removeAsset() {
    if (!detail) return;
    const a = detail.asset;
    const ok = await ask(
      `Remove the asset “${a.name}”? Its files and versions stay in the project, only the asset definition is removed (as a commit).`,
      { title: "Remove asset", kind: "warning", okLabel: "Remove" },
    );
    if (!ok) return;
    try {
      await assetsApi.remove(a.id);
      await getCurrentWindow().close();
    } catch (e) {
      message = { text: errorText(e), tone: "warn" };
    }
  }

  /** Adds files (e.g. loose dependencies) to the asset's members. */
  async function addFiles(paths: string[]) {
    if (!detail) return;
    const a = detail.asset;
    try {
      await assetsApi.update(a.id, {
        name: a.name,
        kind: a.kind,
        description: a.description,
        members: [...a.members, ...paths.filter((p) => !a.members.includes(p))],
        thumbnail: a.thumbnail,
      });
      done(paths.length === 1 ? `Added ${paths[0].split("/").pop()} to ${a.name}.` : `Added ${paths.length} files to ${a.name}.`);
    } catch (e) {
      message = { text: errorText(e), tone: "warn" };
    }
  }

  function openAsset(id: string, name: string) {
    assetsApi.openWindow(id, name).catch((e) => (message = { text: errorText(e), tone: "warn" }));
  }

  /** Version labels per commit id, for the work history. */
  const versionsByCommit = $derived.by(() => {
    const m = new Map<string, string[]>();
    for (const v of detail?.versions ?? []) m.set(v.commit, [...(m.get(v.commit) ?? []), v.label]);
    return m;
  });
</script>

<header class="titlebar" class:mac={isMac} use:dragRegion>
  <span class="wordmark">werk.</span>
  <span class="dim">Asset</span>
  <span class="name">{detail?.asset.name ?? ""}</span>
  {#if projectName}<span class="dim project">· {projectName}</span>{/if}
  <span class="spacer"></span>
  <WindowControls />
</header>

{#if test}
  <TestBanner {test} onEnded={load} onError={(m) => (message = { text: m, tone: "warn" })} onOpen={() => {}} />
{/if}

<div class="window">
  {#if error}
    <div class="center"><p class="err">{error}</p></div>
  {:else if !detail}
    <div class="center"><span class="spin"><Icon name="fetch" size={18} /></span></div>
  {:else}
    {@const a = detail.asset}
    {#if message}
      <div class="message {message.tone}">
        <span>{message.text}</span>
        <button class="tiny" aria-label="Dismiss" onclick={() => (message = null)}><Icon name="x" size={12} /></button>
      </div>
    {/if}

    <header class="head">
      <span class="thumb">
        {#if thumb}<img src={thumb} alt="" />{:else}<Icon name="layers" size={32} />{/if}
      </span>
      <div class="title">
        <h1>{a.name}</h1>
        <div class="sub">
          <span class="chip">{kindLabel(a.kind)}</span>
          <span>{a.versionCount} {a.versionCount === 1 ? "version" : "versions"}</span>
          <span>·</span>
          <button class="link" onclick={() => (tab = "files")}>
            {detail.files.count.toLocaleString()} {detail.files.count === 1 ? "file" : "files"}
          </button>
        </div>
        {#if a.description}<p class="desc">{a.description}</p>{/if}
      </div>
      <div class="actions">
        <button
          title="Look at the asset's files"
          onclick={() => {
            tab = "files";
            fileMode = "preview";
          }}><Icon name="appWindow" size={14} /> Preview</button>
        <button title="Edit asset" onclick={() => (editing = true)}><Icon name="edit" size={14} /> Edit</button>
        <button class="tiny" title="Remove asset" onclick={removeAsset}><Icon name="trash" size={14} /></button>
        <button
          class="primary"
          disabled={test?.assetId === a.id}
          title={test?.assetId === a.id ? "Keep or discard the running test first" : ""}
          onclick={() => (publishing = true)}
        >
          <Icon name="tag" size={14} /> Publish {nextLabel(a.latest)}
        </button>
      </div>
    </header>

    {#if test?.assetId !== a.id && (a.dirty.length || a.changedSinceLatest)}
      <p class="hint">
        <Icon name="alert" size={13} />
        {#if a.dirty.length}
          {a.dirty.length === 1 ? "1 file has" : `${a.dirty.length} files have`} unsaved changes.
        {/if}
        {#if a.changedSinceLatest && a.latest}
          Committed changes since {a.latest.label}.
        {/if}
        Publish {nextLabel(a.latest)} to mark this state.
      </p>
    {/if}

    <div class="tabs" role="tablist">
      <button role="tab" class:active={tab === "versions"} aria-selected={tab === "versions"} onclick={() => (tab = "versions")}>
        <Icon name="tag" size={13} /> Versions <span class="count">{detail.versions.length}</span>
      </button>
      <button role="tab" class:active={tab === "files"} aria-selected={tab === "files"} onclick={() => (tab = "files")}>
        <Icon name="file" size={13} /> Files <span class="count">{detail.files.count.toLocaleString()}</span>
      </button>
      <button role="tab" class:active={tab === "deps"} aria-selected={tab === "deps"} onclick={() => (tab = "deps")}>
        <Icon name="tree" size={13} /> Dependencies
      </button>
    </div>

    {#if tab === "files"}
      <AssetFiles paths={detail.files.paths} count={detail.files.count} dirty={a.dirty} bind:mode={fileMode} bind:focus={fileFocus} {reloadKey} />
    {:else if tab === "deps"}
      <DependencyGraph
        assetId={a.id}
        name={a.name}
        kind={a.kind}
        latest={a.latest?.label ?? null}
        {thumb}
        fileCount={detail.files.count}
        {reloadKey}
        onAddFiles={addFiles}
        onOpenAsset={openAsset}
      />
    {:else}
    <h2>Versions</h2>
    {#if detail.versions.length === 0}
      <p class="dim">No version yet. Publish one to be able to come back to this state.</p>
    {:else}
      <ul class="versions">
        {#each detail.versions as v, i (v.number)}
          <li>
            <span class="label">{v.label}</span>
            <span class="vmeta">
              <span class="note-text">
                {v.note || "No description"}
                {#if i === 0}<span class="chip latest">latest</span>{/if}
                {#if test?.assetId === a.id && test.number === v.number}<span class="chip testing">testing</span>{/if}
              </span>
              <span class="sub">
                <PublisherBadge name={v.author} email={v.email} size={16} detail={false} />
                {v.author} · {relativeTime(v.time)} · <span class="mono">{v.shortCommit}</span>
                {#if v.assetName && v.assetName !== a.name}· was “{v.assetName}”{/if}
                {#if v.published === false}
                  · <span class="local" title="Only on this computer; sync to upload">not uploaded</span>
                {/if}
              </span>
            </span>
            <span class="vactions">
              <button
                disabled={!!test}
                title={test ? "A test is running" : "Put this version into the working copy to try it"}
                onclick={() => (restoring = { version: v, mode: "test" })}
              >
                <Icon name="play" size={12} /> Test
              </button>
              <button
                disabled={!!test}
                title={test ? "A test is running" : "Restore this version and commit it"}
                onclick={() => (restoring = { version: v, mode: "overwrite" })}
              >
                <Icon name="restore" size={12} /> Overwrite
              </button>
            </span>
          </li>
        {/each}
      </ul>
    {/if}

    <h2>Work history</h2>
    {#if detail.commits.length === 0}
      <p class="dim">No commit has changed these files yet.</p>
    {:else}
      <ul class="commits">
        {#each detail.commits as c (c.id)}
          <li>
            <span class="summary">{c.summary}</span>
            {#each versionsByCommit.get(c.id) ?? [] as l (l)}<span class="chip">{l}</span>{/each}
            <span class="sub">{c.author.name} · {relativeTime(c.author.time)}</span>
            <span class="mono dim">{c.shortId}</span>
          </li>
        {/each}
      </ul>
    {/if}
    {/if}
  {/if}
</div>

{#if editing && detail}
  <AssetEditDialog
    asset={detail.asset}
    {kinds}
    onClose={() => (editing = false)}
    onSaved={(a) => {
      editing = false;
      loadThumb();
      done(`Saved ${a.name}.`);
    }}
  />
{/if}

{#if publishing && detail}
  <PublishDialog
    asset={detail.asset}
    {hasRemote}
    onClose={() => (publishing = false)}
    onDone={(v, pushError) => {
      const name = detail?.asset.name ?? "";
      publishing = false;
      done(
        pushError ? `Published ${name} ${v.label} on this computer. Upload failed: ${pushError}` : `Published ${name} ${v.label}.`,
        pushError ? "warn" : "ok",
      );
    }}
  />
{/if}

{#if restoring && detail}
  <RestoreDialog
    asset={detail.asset}
    version={restoring.version}
    mode={restoring.mode}
    onClose={() => (restoring = null)}
    onDone={(r) => {
      const { version, mode } = restoring!;
      const name = detail?.asset.name ?? "";
      restoring = null;
      const files = `${r.changed} ${r.changed === 1 ? "file" : "files"}`;
      done(
        mode === "test"
          ? `Testing ${name} ${version.label}: ${files} changed in the working copy. Keep or discard it in the bar above.`
          : `Restored ${name} to ${version.label} (${files}, committed).${r.stashed ? " Your earlier changes are in a stash." : ""}`,
      );
    }}
  />
{/if}

<style>
  :global(html, body, #app) {
    height: 100%;
  }
  :global(#app) {
    display: flex;
    flex-direction: column;
  }
  .titlebar {
    height: 36px;
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    padding-left: 14px;
    background: var(--bg-2);
    border-bottom: 1px solid var(--border);
    font-size: 12px;
    user-select: none;
    white-space: nowrap;
  }
  .titlebar.mac {
    padding-left: 80px;
  }
  .wordmark {
    font-family: "Bitcount Single", var(--mono);
    font-size: 17px;
    font-weight: 500;
    line-height: 1;
    color: #fff;
    text-shadow: 0 0 12px rgba(255, 255, 255, 0.25);
  }
  .name {
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
  .project {
    flex: none;
  }
  .spacer {
    flex: 1;
    align-self: stretch;
  }
  .window {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 20px 24px 32px;
    display: flex;
    flex-direction: column;
  }
  .center {
    flex: 1;
    display: grid;
    place-items: center;
  }
  .err {
    color: #ffb4b0;
    white-space: pre-wrap;
  }
  .dim {
    color: var(--text-dim);
  }
  .mono {
    font-family: var(--mono);
    font-size: 11px;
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
  }
  button.link {
    padding: 0;
    border: none;
    background: none;
    color: inherit;
    text-decoration: underline;
    text-decoration-color: var(--border-hover);
    text-underline-offset: 2px;
  }
  .chip {
    display: inline-block;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 11px;
    line-height: 17px;
    border: 1px solid var(--border);
    background: var(--bg-3);
    color: var(--text-dim);
    font-weight: 600;
  }
  .chip.latest {
    color: var(--added);
    border-color: rgba(79, 191, 106, 0.4);
  }
  .chip.testing {
    color: var(--modified);
    border-color: rgba(227, 179, 65, 0.4);
  }
  .message {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 8px 10px;
    margin-bottom: 14px;
    border-radius: 6px;
    border: 1px solid var(--border);
    background: var(--bg-2);
    font-size: 12px;
  }
  .message span {
    flex: 1;
    white-space: pre-wrap;
  }
  .message.warn {
    border-color: rgba(227, 179, 65, 0.45);
    color: var(--modified);
  }
  .head {
    display: flex;
    gap: 16px;
    align-items: flex-start;
  }
  .thumb {
    flex: none;
    width: 96px;
    height: 96px;
    display: grid;
    place-items: center;
    border-radius: 10px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    color: var(--text-dim);
    overflow: hidden;
  }
  .thumb img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .title {
    flex: 1;
    min-width: 0;
  }
  h1 {
    margin: 2px 0 6px;
    font-size: 22px;
  }
  .sub {
    font-size: 12px;
    color: var(--text-dim);
  }
  .title .sub {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
  }
  .desc {
    margin: 8px 0 0;
    color: var(--text-dim);
  }
  .actions {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .actions button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .tabs {
    display: flex;
    gap: 2px;
    margin: 20px 0 14px;
    border-bottom: 1px solid var(--border);
    flex: none;
  }
  .tabs button {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 8px 12px;
    border: none;
    border-radius: 0;
    background: none;
    color: var(--text-dim);
    font-weight: 600;
  }
  .tabs button:hover,
  .tabs button.active {
    color: var(--text);
  }
  .tabs button.active::after {
    content: "";
    position: absolute;
    left: 8px;
    right: 8px;
    bottom: -1px;
    height: 2px;
    border-radius: 2px 2px 0 0;
    background: var(--accent);
  }
  .count {
    min-width: 18px;
    padding: 0 6px;
    border-radius: 9px;
    font-size: 11px;
    line-height: 17px;
    text-align: center;
    background: var(--bg-3);
    border: 1px solid var(--border);
    font-weight: normal;
  }
  .hint {
    display: flex;
    align-items: center;
    gap: 6px;
    margin: 14px 0 0;
    font-size: 12px;
    color: var(--modified);
  }
  h2 {
    margin: 24px 0 8px;
    font-size: 11px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    color: var(--text-dim);
  }
  h2 + p {
    margin: 0;
  }
  .versions,
  .commits {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
  }
  .versions li,
  .commits li {
    background: var(--bg-2);
  }
  .versions li + li,
  .commits li + li {
    border-top: 1px solid var(--border);
  }
  .versions li {
    display: flex;
    align-items: center;
    gap: 14px;
    padding: 10px 12px;
  }
  .label {
    font-family: var(--mono);
    font-weight: 700;
    font-size: 14px;
    width: 46px;
    flex: none;
  }
  .vmeta {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .vmeta .sub {
    display: flex;
    align-items: center;
    gap: 5px;
    flex-wrap: wrap;
  }
  .note-text {
    display: flex;
    align-items: center;
    gap: 6px;
    white-space: pre-wrap;
  }
  .local {
    color: var(--unpushed);
  }
  .vactions {
    display: flex;
    gap: 6px;
    flex: none;
  }
  .vactions button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    padding: 4px 9px;
  }
  .commits li {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
  }
  .commits .summary {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
</style>
