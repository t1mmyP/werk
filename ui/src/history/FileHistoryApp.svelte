<script lang="ts">
  import "@fontsource/bitcount-single/latin-500.css";
  import { ask } from "@tauri-apps/plugin-dialog";
  import { onMount } from "svelte";
  import {
    api,
    bindRepo,
    errorText,
    KIND_LETTER,
    relativeTime,
    type FileContent,
    type FileDiff,
    type FileLogEntry,
  } from "../lib/api";
  import Avatar from "../lib/Avatar.svelte";
  import ContextMenu, { menuAt, type MenuState } from "../lib/ContextMenu.svelte";
  import DiffView from "../lib/DiffView.svelte";
  import FileContentView from "../lib/FileContentView.svelte";
  import Icon from "../lib/Icon.svelte";
  import ImageCompare, { type Side } from "../lib/preview/ImageCompare.svelte";
  import { hasTextSource, previewKind } from "../lib/preview/kinds";
  import ToeView from "../lib/touchdesigner/ToeView.svelte";
  import UnrealAssetView from "../lib/unreal/UnrealAssetView.svelte";
  import UnityScenePreview from "../lib/unity/UnityScenePreview.svelte";
  import WindowControls from "../lib/WindowControls.svelte";
  import { dragRegion, isMac } from "../lib/window";

  // The window is opened with `#{"repo": "...", "path": "..."}` (see app/src/file_history.rs).
  const target: { repo: string; path: string } = (() => {
    try {
      return JSON.parse(decodeURIComponent(location.hash.slice(1)));
    } catch {
      return { repo: "", path: "" };
    }
  })();
  bindRepo(target.repo || null);

  const fileName = target.path.slice(target.path.lastIndexOf("/") + 1);
  const projectName = target.repo.split(/[\\/]/).filter(Boolean).pop() ?? "";

  let entries = $state<FileLogEntry[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let selectedId = $state<string | null>(null);
  let mode = $state<"change" | "file">("change");
  let menu = $state<MenuState>(null);
  let notice = $state<string | null>(null);

  const selected = $derived(entries.find((e) => e.commit.id === selectedId) ?? null);
  const kind = $derived(selected ? previewKind(selected.path) : null);
  /** Path of the file before the selected commit (renames). */
  const beforePath = $derived(selected ? (selected.oldPath ?? selected.path) : "");

  async function load() {
    try {
      const list = await api.fileLog(target.path);
      entries = list;
      error = null;
      if (!selectedId || !list.some((e) => e.commit.id === selectedId)) selectedId = list[0]?.commit.id ?? null;
    } catch (e) {
      error = errorText(e);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    document.title = `${fileName} – History`;
    load();
    const onFocus = () => load();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  });

  // ---- Change (diff or before/after preview) and file content of the selected commit.

  let diff = $state<FileDiff | null>(null);
  let diffLoading = $state(false);
  let content = $state<FileContent | null>(null);
  let contentLoading = $state(false);
  let showDiff = $state(false);

  $effect(() => {
    const e = selected;
    const m = mode;
    if (!e) {
      diff = null;
      content = null;
      return;
    }
    let stale = false;
    if (m === "change") {
      diffLoading = true;
      api
        .commitFileDiff(e.commit.id, e.path)
        .then((d) => !stale && (diff = d))
        .catch((err) => !stale && (error = errorText(err)))
        .finally(() => !stale && (diffLoading = false));
    } else if (e.kind !== "deleted") {
      contentLoading = true;
      api
        .commitFileContent(e.commit.id, e.path)
        .then((c) => !stale && (content = c))
        .catch(() => !stale && (content = null))
        .finally(() => !stale && (contentLoading = false));
    } else {
      content = null;
    }
    return () => (stale = true);
  });

  const compare = $derived.by(() => {
    const e = selected;
    if (!e || (kind !== "image" && kind !== "tga")) return null;
    const id = e.commit.id;
    const side = (label: string, rev: string, path: string): Side => ({
      label,
      path,
      load: () => api.commitFileBytes(rev, path),
    });
    return {
      before: e.kind === "added" ? null : side("Before", `${id}^`, beforePath),
      after: e.kind === "deleted" ? null : side("After", id, e.path),
    };
  });

  const assetSides = $derived.by(() => {
    const e = selected;
    if (!e || (kind !== "unreal" && kind !== "touchdesigner" && kind !== "unity")) return null;
    return {
      before: e.kind === "added" ? null : { kind: "commit" as const, id: `${e.commit.id}^`, path: beforePath },
      after: e.kind === "deleted" ? null : { kind: "commit" as const, id: e.commit.id, path: e.path },
    };
  });

  // ---- Actions --------------------------------------------------------------

  async function restore(e: FileLogEntry, before: boolean) {
    const version = before ? `as it was before ${e.commit.shortId}` : `as of ${e.commit.shortId}`;
    const ok = await ask(
      `Put "${target.path}" back ${version}? Any uncommitted changes to it are replaced. The result shows up in Changes, where you can commit it or discard it.`,
      { title: "Restore file", kind: "warning", okLabel: "Restore" },
    );
    if (!ok) return;
    try {
      // Restore to the file's current name, even if it had another one back then.
      await api.restoreFileAs(e.commit.id, before ? beforePath : e.path, target.path, before);
      notice = `Restored ${version}. Commit it in Changes.`;
      setTimeout(() => (notice = null), 6000);
    } catch (err) {
      error = errorText(err);
    }
  }

  function rowMenu(ev: MouseEvent, e: FileLogEntry) {
    selectedId = e.commit.id;
    menu = menuAt(ev, [
      { heading: `${e.commit.shortId} ${e.commit.summary}` },
      { label: `Restore as of ${e.commit.shortId}`, icon: "restore", disabled: e.kind === "deleted", run: () => restore(e, false) },
      {
        label: e.kind === "added" ? "Undo this change (delete the file)" : "Restore as before this commit",
        icon: "undo",
        run: () => restore(e, true),
      },
      { separator: true },
      { label: "Copy commit id", icon: "copy", run: () => navigator.clipboard.writeText(e.commit.id) },
    ]);
  }

  function onKey(ev: KeyboardEvent) {
    if (ev.key !== "ArrowDown" && ev.key !== "ArrowUp") return;
    ev.preventDefault();
    const i = entries.findIndex((e) => e.commit.id === selectedId);
    const next = entries[Math.min(entries.length - 1, Math.max(0, i + (ev.key === "ArrowDown" ? 1 : -1)))];
    if (next) {
      selectedId = next.commit.id;
      document.getElementById(`h-${next.commit.id}`)?.scrollIntoView({ block: "nearest" });
    }
  }
</script>

{#snippet switcher()}
  {#if hasTextSource(selected?.path ?? "")}
    <div class="switch">
      <button class="ghost tiny" class:active={!showDiff} onclick={() => (showDiff = false)}>Preview</button>
      <button class="ghost tiny" class:active={showDiff} onclick={() => (showDiff = true)}>Diff</button>
    </div>
  {/if}
{/snippet}

<header class="titlebar" class:mac={isMac} use:dragRegion>
  <span class="wordmark">werk.</span>
  <span class="dim">History of</span>
  <span class="file" title={target.path}>{target.path}</span>
  {#if projectName}<span class="dim project">· {projectName}</span>{/if}
  <span class="spacer"></span>
  <WindowControls />
</header>

<div class="window">
  <div class="list" tabindex="0" role="listbox" onkeydown={onKey}>
    {#if loading}
      <div class="empty dim">Loading…</div>
    {:else}
      {#each entries as e (e.commit.id)}
        <div
          id="h-{e.commit.id}"
          class="row"
          class:selected={e.commit.id === selectedId}
          role="option"
          aria-selected={e.commit.id === selectedId}
          tabindex="-1"
          onclick={() => (selectedId = e.commit.id)}
          oncontextmenu={(ev) => rowMenu(ev, e)}
          onkeydown={() => {}}
        >
          <Avatar name={e.commit.author.name} email={e.commit.author.email} size={26} />
          <div class="row-main">
            <div class="summary">
              <span class="kind kind-{e.kind}" title={e.kind}>{KIND_LETTER[e.kind]}</span>
              <span class="text">{e.commit.summary}</span>
            </div>
            <div class="meta dim">
              {e.commit.author.name} · <span title={new Date(e.commit.author.time * 1000).toLocaleString()}>{relativeTime(e.commit.author.time)}</span>
              · <span class="mono">{e.commit.shortId}</span>
              {#if !e.commit.pushed}<span class="unpushed" title="Not pushed yet">●</span>{/if}
            </div>
            {#if e.oldPath}<div class="renamed dim" title="{e.oldPath} → {e.path}">renamed from {e.oldPath}</div>{/if}
          </div>
        </div>
      {:else}
        <div class="empty dim">
          {error ? "" : "No commits changed this file yet."}
        </div>
      {/each}
    {/if}
  </div>

  <main>
    {#if selected}
      <div class="details">
        <div class="message">{selected.commit.message.trim()}</div>
        <div class="dim who">
          {selected.commit.author.name} &lt;{selected.commit.author.email}&gt; ·
          {new Date(selected.commit.author.time * 1000).toLocaleString()} ·
          <span class="mono">{selected.commit.shortId}</span>
          {#if selected.path !== target.path}· as <span class="mono">{selected.path}</span>{/if}
        </div>
        <div class="bar">
          <div class="mode" role="tablist">
            <button role="tab" class:active={mode === "change"} aria-selected={mode === "change"} onclick={() => (mode = "change")}>
              <Icon name="changes" size={13} />Change
            </button>
            <button role="tab" class:active={mode === "file"} aria-selected={mode === "file"} disabled={selected.kind === "deleted"}
              onclick={() => (mode = "file")}>
              <Icon name="file" size={13} />File at this commit
            </button>
          </div>
          <span class="spacer"></span>
          <button class="small" disabled={selected.kind === "deleted"} title="Put the file back the way it was after this commit"
            onclick={() => restore(selected!, false)}>
            <Icon name="restore" size={13} />Restore this version
          </button>
          <button class="small" title="Undo what this commit did to the file" onclick={() => restore(selected!, true)}>
            <Icon name="undo" size={13} />Restore before
          </button>
        </div>
      </div>
      <div class="view">
        {#if mode === "file"}
          <FileContentView file={content} commitId={selected.commit.id} loading={contentLoading} />
        {:else if assetSides && kind === "unity" && !showDiff}
          <UnityScenePreview path={selected.path} oldPath={selected.oldPath} kind={selected.kind} before={assetSides.before} after={assetSides.after} actions={switcher} />
        {:else if assetSides && kind === "touchdesigner"}
          <ToeView path={selected.path} oldPath={selected.oldPath} kind={selected.kind} before={assetSides.before} after={assetSides.after} />
        {:else if assetSides && kind === "unreal"}
          <UnrealAssetView path={selected.path} oldPath={selected.oldPath} kind={selected.kind} before={assetSides.before} after={assetSides.after} />
        {:else if compare && !showDiff}
          <ImageCompare path={selected.path} oldPath={selected.oldPath} kind={selected.kind} before={compare.before} after={compare.after} actions={switcher} />
        {:else}
          <DiffView {diff} loading={diffLoading} actions={compare || kind === "unity" ? switcher : undefined} />
        {/if}
      </div>
    {:else if !loading}
      <div class="empty dim">Select a commit</div>
    {/if}
  </main>
</div>

{#if menu}
  <ContextMenu {menu} onClose={() => (menu = null)} />
{/if}

{#if error || notice}
  <div class="toast" class:error={!!error} role="status">
    <span>{error ?? notice}</span>
    <button class="ghost" onclick={() => ((error = null), (notice = null))}>×</button>
  </div>
{/if}

<style>
  .titlebar {
    height: 36px;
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
  .file {
    font-family: var(--mono);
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
    height: calc(100% - 36px);
    display: flex;
  }
  .list {
    width: 360px;
    flex: none;
    overflow: auto;
    border-right: 1px solid var(--border);
    background: var(--bg-2);
    outline: none;
  }
  .row {
    display: flex;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
    cursor: default;
  }
  .row:hover {
    background: var(--bg-3);
  }
  .row.selected {
    background: var(--selection);
  }
  .row-main {
    flex: 1;
    min-width: 0;
  }
  .summary {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .text {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 500;
  }
  .meta,
  .renamed {
    font-size: 11.5px;
    margin-top: 2px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .unpushed {
    color: var(--unpushed);
    font-size: 9px;
    margin-left: 2px;
  }
  main {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .details {
    flex: none;
    padding: 12px 14px 0;
    border-bottom: 1px solid var(--border);
  }
  .message {
    white-space: pre-wrap;
    font-weight: 500;
    max-height: 90px;
    overflow: auto;
  }
  .who {
    margin-top: 4px;
    font-size: 12px;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-top: 10px;
    padding-bottom: 8px;
  }
  .mode {
    display: flex;
    gap: 2px;
  }
  .mode button {
    display: flex;
    align-items: center;
    gap: 5px;
    border-color: transparent;
    background: transparent;
    color: var(--text-dim);
  }
  .mode button.active {
    color: var(--text);
    background: var(--bg-3);
    border-color: var(--border);
  }
  button.small {
    display: flex;
    align-items: center;
    gap: 5px;
    padding: 3px 9px;
    font-size: 12px;
  }
  .view {
    flex: 1;
    min-height: 0;
  }
  .switch {
    display: flex;
    gap: 2px;
  }
  .switch .active {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .empty {
    padding: 24px;
    text-align: center;
  }
  .mono {
    font-family: var(--mono);
  }
  .toast {
    position: fixed;
    right: 16px;
    bottom: 16px;
    max-width: 520px;
    padding: 10px 12px;
    border-radius: 8px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    display: flex;
    gap: 8px;
    align-items: flex-start;
    box-shadow: 0 6px 24px rgba(0, 0, 0, 0.4);
  }
  .toast.error {
    border-color: var(--deleted);
    color: #ffb4b0;
  }
</style>
