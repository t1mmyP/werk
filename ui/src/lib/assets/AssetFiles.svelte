<script lang="ts">
  import Icon from "../Icon.svelte";
  import FileThumb from "./FileThumb.svelte";
  import WorkingFilePreview from "./WorkingFilePreview.svelte";
  import {
    baseName,
    CATEGORY_COLOR,
    CATEGORY_LABEL,
    categoryOf,
    commonDir,
    dirName,
    foldMeta,
    metaTarget,
    type FileCategory,
  } from "./files";

  // The files of an asset: as cards grouped by folder, as a list, or in the
  // preview mode (file strip on the left, the file's preview on the right).
  // Unity `.meta` files are shown as part of their file, not on their own.
  let {
    paths,
    count,
    dirty,
    mode = $bindable("grid"),
    focus = $bindable(null),
    reloadKey,
  }: {
    paths: string[];
    /** All files, a `.meta` counted with its file; `paths` may be cut off. */
    count: number;
    dirty: string[];
    mode?: "grid" | "list" | "preview";
    /** The file shown in the preview mode. */
    focus?: string | null;
    reloadKey?: unknown;
  } = $props();

  let filter = $state("");
  let category = $state<FileCategory | null>(null);

  const folded = $derived(foldMeta(paths));
  /** The files as shown: without the `.meta` files that belong to one of them. */
  const files = $derived(folded.files);
  const root = $derived(commonDir(files));
  const rel = (p: string) => (root ? p.slice(root.length + 1) : p);
  /** A file's folder below the common root ("" for the root itself). */
  const relDir = (p: string) => {
    const d = dirName(p);
    return !root ? d : d === root ? "" : d.slice(root.length + 1);
  };
  /** Changed files; a file counts as changed when its `.meta` changed. */
  const dirtySet = $derived(new Set([...dirty, ...dirty.map(metaTarget).filter((t): t is string => !!t)]));

  const categories = $derived.by(() => {
    const m = new Map<FileCategory, number>();
    for (const p of files) {
      const c = categoryOf(p);
      m.set(c, (m.get(c) ?? 0) + 1);
    }
    return [...m.entries()].sort((a, b) => b[1] - a[1]);
  });

  const shown = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    return files.filter((p) => (!category || categoryOf(p) === category) && (!q || rel(p).toLowerCase().includes(q)));
  });

  /** Files grouped by their folder below the common root. */
  const groups = $derived.by(() => {
    const m = new Map<string, string[]>();
    for (const p of shown) {
      const d = relDir(p);
      m.set(d, [...(m.get(d) ?? []), p]);
    }
    return [...m.entries()];
  });

  function show(p: string) {
    focus = p;
    mode = "preview";
  }

  $effect(() => {
    if (focus && folded.meta.has(metaTarget(focus) ?? "")) focus = metaTarget(focus);
    if (mode === "preview" && (!focus || !files.includes(focus))) focus = shown[0] ?? null;
  });

  let stripEl = $state<HTMLElement>();
  function onStripKey(e: KeyboardEvent) {
    if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
    e.preventDefault();
    const i = shown.indexOf(focus ?? "");
    const next = shown[Math.max(0, Math.min(shown.length - 1, i + (e.key === "ArrowDown" ? 1 : -1)))];
    if (!next) return;
    focus = next;
    stripEl?.querySelector(`[data-path="${CSS.escape(next)}"]`)?.scrollIntoView({ block: "nearest" });
  }
</script>

<div class="files" class:previewing={mode === "preview"}>
  <div class="bar">
    <label class="search">
      <Icon name="search" size={13} />
      <input bind:value={filter} placeholder="Filter files" spellcheck="false" />
    </label>
    <div class="cats">
      <button class="cat" class:on={!category} onclick={() => (category = null)}>All <span>{files.length}</span></button>
      {#each categories as [c, n] (c)}
        <button class="cat" class:on={category === c} style:--c={CATEGORY_COLOR[c]} onclick={() => (category = category === c ? null : c)}>
          <i></i>{CATEGORY_LABEL[c]} <span>{n}</span>
        </button>
      {/each}
    </div>
    <div class="modes" role="radiogroup" aria-label="View">
      <button class:on={mode === "grid"} title="Cards" aria-label="Cards" onclick={() => (mode = "grid")}><Icon name="template" size={14} /></button>
      <button class:on={mode === "list"} title="List" aria-label="List" onclick={() => (mode = "list")}><Icon name="list" size={14} /></button>
      <button class:on={mode === "preview"} title="Preview" aria-label="Preview" onclick={() => (mode = "preview")}><Icon name="appWindow" size={14} /></button>
    </div>
  </div>
  {#if root}<p class="root"><Icon name="folder" size={12} /> {root}</p>{/if}

  {#if mode === "grid"}
    <div class="scroll">
      {#each groups as [dir, files] (dir)}
        <section>
          {#if groups.length > 1 || dir}<h3><Icon name="folder" size={12} /> {dir || "/"} <span>{files.length}</span></h3>{/if}
          <div class="grid">
            {#each files as p (p)}
              {@const c = categoryOf(p)}
              <button class="card" style:--c={CATEGORY_COLOR[c]} title={p} onclick={() => show(p)}>
                <FileThumb path={p} size={92} />
                <span class="cname">{baseName(p)}</span>
                <span class="ckind"><i></i>{CATEGORY_LABEL[c]}</span>
                {#if dirtySet.has(p)}<span class="dot" title="Unsaved changes"></span>{/if}
              </button>
            {/each}
          </div>
        </section>
      {:else}
        <p class="dim pad">No file matches.</p>
      {/each}
    </div>
  {:else if mode === "list"}
    <div class="scroll list">
      {#each shown as p (p)}
        {@const c = categoryOf(p)}
        <button class="lrow" title={p} onclick={() => show(p)}>
          <FileThumb path={p} size={28} />
          <span class="lname">{baseName(p)}{@render metaTag(p)}{#if dirtySet.has(p)}<span class="dot inline" title="Unsaved changes"></span>{/if}</span>
          <span class="ldir">{relDir(p)}</span>
          <span class="lkind" style:--c={CATEGORY_COLOR[c]}><i></i>{CATEGORY_LABEL[c]}</span>
        </button>
      {:else}
        <p class="dim pad">No file matches.</p>
      {/each}
    </div>
  {:else}
    <div class="split">
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="strip" bind:this={stripEl} tabindex="0" role="listbox" onkeydown={onStripKey}>
        {#each shown as p (p)}
          <button class="srow" class:on={focus === p} data-path={p} role="option" aria-selected={focus === p} tabindex="-1" onclick={() => (focus = p)}>
            <FileThumb path={p} size={30} />
            <span class="sname">
              <span>{baseName(p)}</span>
              <small>{relDir(p) || "/"}</small>
            </span>
            {#if dirtySet.has(p)}<span class="dot inline" title="Unsaved changes"></span>{/if}
          </button>
        {/each}
      </div>
      <div class="stage">
        {#if focus}
          <div class="stage-head">
            <span class="sp" title={focus}>{rel(focus)}</span>
            {@render metaTag(focus)}
            {#if dirtySet.has(focus)}<span class="mod">unsaved changes</span>{/if}
          </div>
          {#key focus}
            <div class="stage-body"><WorkingFilePreview path={focus} {reloadKey} /></div>
          {/key}
        {:else}
          <p class="dim pad">No file to preview.</p>
        {/if}
      </div>
    </div>
  {/if}
  {#if count > files.length}
    <p class="more dim">Showing {files.length.toLocaleString()} of {count.toLocaleString()} files.</p>
  {/if}
</div>

{#snippet metaTag(p: string)}
  {#if folded.meta.has(p)}<span class="metatag" title="With its Unity settings file {baseName(folded.meta.get(p)!)}">+ .meta</span>{/if}
{/snippet}

<style>
  .metatag {
    margin-left: 6px;
    padding: 0 5px;
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 10px;
    color: var(--text-dim);
    white-space: nowrap;
  }
  .files {
    display: flex;
    flex-direction: column;
    min-height: 0;
    flex: 1;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
  }
  .search {
    width: 200px;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--bg);
    color: var(--text-dim);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    padding: 5px 0;
  }
  .cats {
    flex: 1;
    display: flex;
    gap: 4px;
    flex-wrap: wrap;
  }
  .cat {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 2px 9px;
    border-radius: 12px;
    font-size: 12px;
    font-weight: normal;
    background: none;
  }
  .cat i,
  .ckind i,
  .lkind i {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--c, var(--text-dim));
  }
  .cat span {
    color: var(--text-dim);
    font-size: 11px;
  }
  .cat.on {
    background: var(--selection);
    border-color: var(--accent);
  }
  .modes {
    display: flex;
    border: 1px solid var(--border);
    border-radius: 6px;
    overflow: hidden;
  }
  .modes button {
    border: none;
    border-radius: 0;
    padding: 4px 8px;
    display: grid;
    place-items: center;
    background: none;
    color: var(--text-dim);
  }
  .modes button + button {
    border-left: 1px solid var(--border);
  }
  .modes button.on {
    background: var(--selection);
    color: var(--text);
  }
  .root {
    display: flex;
    align-items: center;
    gap: 5px;
    margin: 10px 0 0;
    font-family: var(--mono);
    font-size: 11px;
    color: var(--text-dim);
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
    margin-top: 10px;
  }
  h3 {
    display: flex;
    align-items: center;
    gap: 5px;
    margin: 12px 0 6px;
    font-size: 12px;
    font-weight: 600;
    font-family: var(--mono);
    color: var(--text-dim);
  }
  section:first-child h3 {
    margin-top: 0;
  }
  h3 span {
    font-family: var(--sans, inherit);
    font-weight: normal;
    opacity: 0.7;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(124px, 1fr));
    gap: 8px;
  }
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 12px 8px 9px;
    border: 1px solid var(--border);
    border-radius: 9px;
    background: var(--bg-2);
    font-weight: normal;
    min-width: 0;
  }
  .card:hover {
    border-color: color-mix(in srgb, var(--c) 60%, var(--border));
    background: var(--bg-3);
  }
  .cname {
    max-width: 100%;
    font-size: 12px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ckind,
  .lkind {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 10px;
    color: var(--text-dim);
    text-transform: uppercase;
    letter-spacing: 0.04em;
  }
  .dot {
    position: absolute;
    top: 8px;
    right: 8px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--modified);
  }
  .dot.inline {
    position: static;
    display: inline-block;
    margin-left: 6px;
    flex: none;
  }
  .list {
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  .lrow {
    width: 100%;
    display: grid;
    grid-template-columns: auto minmax(0, 1.2fr) minmax(0, 1fr) 120px;
    align-items: center;
    gap: 10px;
    padding: 5px 10px;
    border: none;
    border-radius: 0;
    background: none;
    text-align: left;
    font-weight: normal;
  }
  .lrow + .lrow {
    border-top: 1px solid var(--border);
  }
  .lrow:hover {
    background: var(--accent-soft);
  }
  .lname,
  .ldir {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ldir {
    font-family: var(--mono);
    font-size: 11px;
    color: var(--text-dim);
  }
  .split {
    flex: 1;
    min-height: 360px;
    margin-top: 10px;
    display: grid;
    grid-template-columns: minmax(200px, 260px) 1fr;
    border: 1px solid var(--border);
    border-radius: 8px;
    overflow: hidden;
  }
  .strip {
    overflow: auto;
    border-right: 1px solid var(--border);
    background: var(--bg);
    outline: none;
  }
  .srow {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 5px 8px;
    border: none;
    border-radius: 0;
    background: none;
    text-align: left;
    font-weight: normal;
  }
  .srow:hover {
    background: var(--accent-soft);
  }
  .srow.on {
    background: var(--selection);
  }
  .sname {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    font-size: 12px;
  }
  .sname > * {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sname small {
    font-family: var(--mono);
    font-size: 10px;
    color: var(--text-dim);
  }
  .stage {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-2);
  }
  .stage-head {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 7px 12px;
    border-bottom: 1px solid var(--border);
    font-size: 12px;
  }
  .sp {
    flex: 1;
    min-width: 0;
    font-family: var(--mono);
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mod {
    color: var(--modified);
    font-size: 11px;
  }
  .stage-body {
    flex: 1;
    min-height: 0;
  }
  .more {
    margin: 8px 0 0;
    font-size: 12px;
  }
  .dim {
    color: var(--text-dim);
  }
  .pad {
    padding: 12px;
    margin: 0;
  }
</style>
