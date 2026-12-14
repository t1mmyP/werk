<script lang="ts">
  import { onMount } from "svelte";
  import { errorText } from "../api";
  import { assetsApi, type BrowseEntry, type MemberPreview } from "../assetsApi";
  import Icon from "../Icon.svelte";
  import FileThumb from "./FileThumb.svelte";
  import WorkingFilePreview from "./WorkingFilePreview.svelte";
  import { formatSize } from "./files";

  // The project's working copy as an explorer for choosing an asset's files:
  // a folder tree with checkboxes on the left, a preview of the file (or the
  // contents of the folder) on the right. Folders are stored as `folder/**`,
  // so files added there later belong to the asset too. Entries that are
  // other patterns (`*.fbx`, …) are kept as they are. Unity `.meta` files are
  // not listed next to their file: they always belong to the asset with it.
  let {
    title = "Choose files",
    members,
    onDone,
    onClose,
  }: {
    title?: string;
    members: string[];
    onDone: (members: string[]) => void;
    onClose: () => void;
  } = $props();

  const isGlob = (m: string) => /[*?[]/.test(m.replace(/\/\*\*$/, ""));
  // svelte-ignore state_referenced_locally
  let selected = $state(new Set(members.filter((m) => !isGlob(m))));
  // svelte-ignore state_referenced_locally
  let patterns = $state(members.filter(isGlob));

  let children = $state(new Map<string, BrowseEntry[]>());
  let expanded = $state(new Set<string>([""]));
  let focus = $state<BrowseEntry | null>(null);
  let showIgnored = $state(false);
  let filter = $state("");
  let error = $state<string | null>(null);
  let preview = $state<MemberPreview | null>(null);
  let treeEl = $state<HTMLElement>();

  const entries = $derived([...patterns, ...[...selected].sort()]);

  async function loadDir(dir: string) {
    if (children.has(dir)) return;
    try {
      const list = await assetsApi.browseDir(dir);
      children = new Map(children).set(dir, list);
    } catch (e) {
      error = errorText(e);
    }
  }

  onMount(() => {
    loadDir("");
    // Open the folders that lead to what is already chosen.
    const open = new Set<string>([""]);
    for (const m of selected) {
      const parts = m.replace(/\/\*\*$/, "").split("/");
      for (let i = 1; i < parts.length; i++) open.add(parts.slice(0, i).join("/"));
    }
    expanded = open;
    for (const d of open) loadDir(d);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        e.stopImmediatePropagation();
        onClose();
      }
    };
    window.addEventListener("keydown", onKey, true);
    return () => window.removeEventListener("keydown", onKey, true);
  });

  /** A folder's entries without the `.meta` files of entries next to them. */
  function withoutMeta(list: BrowseEntry[]): BrowseEntry[] {
    const names = new Set(list.map((e) => e.name));
    return list.filter((e) => !(e.name.endsWith(".meta") && names.has(e.name.slice(0, -".meta".length))));
  }
  /** Entries whose `.meta` file is next to them. */
  function hasMeta(e: BrowseEntry): boolean {
    const dir = e.path.includes("/") ? e.path.slice(0, e.path.lastIndexOf("/")) : "";
    return !!children.get(dir)?.some((s) => s.name === `${e.name}.meta`);
  }

  type Row = { entry: BrowseEntry; depth: number };
  const rows = $derived.by(() => {
    const q = filter.trim().toLowerCase();
    const out: Row[] = [];
    const walk = (dir: string, depth: number) => {
      for (const entry of withoutMeta(children.get(dir) ?? [])) {
        if (entry.ignored && !showIgnored) continue;
        const open = entry.dir && expanded.has(entry.path);
        if (!q || entry.dir || entry.name.toLowerCase().includes(q)) out.push({ entry, depth });
        if (open) walk(entry.path, depth + 1);
      }
    };
    walk("", 0);
    return out;
  });

  /** What a folder or file looks like in the selection. */
  function stateOf(e: BrowseEntry): "on" | "inherited" | "partial" | "off" {
    const own = e.dir ? `${e.path}/**` : e.path;
    if (selected.has(own)) return "on";
    const parts = e.path.split("/");
    for (let i = 1; i < parts.length; i++) if (selected.has(`${parts.slice(0, i).join("/")}/**`)) return "inherited";
    if (e.dir) for (const s of selected) if (s.startsWith(e.path + "/")) return "partial";
    return "off";
  }

  function toggle(e: BrowseEntry) {
    const st = stateOf(e);
    if (st === "inherited") return;
    const own = e.dir ? `${e.path}/**` : e.path;
    const next = new Set(selected);
    if (st === "on") next.delete(own);
    else {
      // A folder covers everything inside: drop the entries it now contains.
      if (e.dir) for (const s of next) if (s.startsWith(e.path + "/")) next.delete(s);
      next.add(own);
    }
    selected = next;
  }

  function toggleOpen(e: BrowseEntry) {
    const next = new Set(expanded);
    if (next.has(e.path)) next.delete(e.path);
    else {
      next.add(e.path);
      loadDir(e.path);
    }
    expanded = next;
  }

  function choose(e: BrowseEntry) {
    focus = e;
    if (e.dir) loadDir(e.path);
  }

  function onTreeKey(ev: KeyboardEvent) {
    if ((ev.target as HTMLElement).tagName === "INPUT" && (ev.target as HTMLInputElement).type !== "checkbox") return;
    const i = rows.findIndex((r) => r.entry.path === focus?.path);
    const go = (j: number) => {
      const r = rows[Math.max(0, Math.min(rows.length - 1, j))];
      if (!r) return;
      choose(r.entry);
      treeEl?.querySelector(`[data-path="${CSS.escape(r.entry.path)}"]`)?.scrollIntoView({ block: "nearest" });
    };
    if (ev.key === "ArrowDown") go(i + 1);
    else if (ev.key === "ArrowUp") go(i - 1);
    else if (ev.key === "ArrowRight" && focus?.dir && !expanded.has(focus.path)) toggleOpen(focus);
    else if (ev.key === "ArrowLeft" && focus?.dir && expanded.has(focus.path)) toggleOpen(focus);
    else if (ev.key === " " && focus) toggle(focus);
    else return;
    ev.preventDefault();
  }

  function removeEntry(m: string) {
    if (patterns.includes(m)) patterns = patterns.filter((p) => p !== m);
    else {
      const next = new Set(selected);
      next.delete(m);
      selected = next;
    }
  }

  // Live count of the files the selection covers.
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    const list = entries;
    clearTimeout(timer);
    if (!list.length) {
      preview = null;
      return;
    }
    timer = setTimeout(() => {
      assetsApi.previewMembers(list).then(
        (p) => (preview = p),
        () => (preview = null),
      );
    }, 200);
    return () => clearTimeout(timer);
  });

  const folderFiles = $derived(
    focus?.dir ? withoutMeta(children.get(focus.path) ?? []).filter((e) => showIgnored || !e.ignored) : [],
  );
  const crumbs = $derived(focus ? focus.path.split("/") : []);
</script>

<div class="backdrop" role="presentation" onclick={(e) => e.target === e.currentTarget && onClose()}>
  <div class="picker" role="dialog" aria-modal="true" aria-label={title}>
    <header>
      <Icon name="folder" size={15} />
      <h2>{title}</h2>
      <label class="search">
        <Icon name="search" size={13} />
        <input bind:value={filter} placeholder="Filter open folders" spellcheck="false" />
      </label>
      <label class="check"><input type="checkbox" bind:checked={showIgnored} /> Show ignored</label>
      <button class="tiny" aria-label="Close" onclick={onClose}><Icon name="x" size={14} /></button>
    </header>

    <div class="body">
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="tree" bind:this={treeEl} tabindex="0" role="tree" onkeydown={onTreeKey}>
        {#if error}<p class="err">{error}</p>{/if}
        {#each rows as { entry: e, depth } (e.path)}
          {@const st = stateOf(e)}
          <div
            class="row"
            class:focus={focus?.path === e.path}
            class:ignored={e.ignored}
            data-path={e.path}
            style:padding-left="{8 + depth * 16}px"
            role="treeitem"
            aria-selected={focus?.path === e.path}
            aria-expanded={e.dir ? expanded.has(e.path) : undefined}
            tabindex="-1"
            onclick={() => choose(e)}
            ondblclick={() => (e.dir ? toggleOpen(e) : toggle(e))}
            onkeydown={() => {}}
          >
            {#if e.dir}
              <button class="twisty" class:open={expanded.has(e.path)} tabindex="-1" aria-label="Open" onclick={(ev) => (ev.stopPropagation(), toggleOpen(e))}>
                <Icon name="chevron" size={11} />
              </button>
            {:else}
              <span class="twisty"></span>
            {/if}
            <input
              type="checkbox"
              tabindex="-1"
              checked={st === "on" || st === "inherited"}
              indeterminate={st === "partial"}
              disabled={st === "inherited"}
              onclick={(ev) => ev.stopPropagation()}
              onchange={() => toggle(e)}
            />
            {#if e.dir}
              <span class="folder"><Icon name="folder" size={14} /></span>
            {:else}
              <FileThumb path={e.path} size={18} picture={false} />
            {/if}
            <span class="name">{e.name}</span>
            {#if !e.dir && hasMeta(e)}<span class="metatag" title="Comes with its Unity settings file {e.name}.meta">+ .meta</span>{/if}
            {#if !e.dir}<span class="size">{formatSize(e.size)}</span>{/if}
          </div>
        {:else}
          {#if children.has("")}<p class="dim pad">Nothing here.</p>{/if}
        {/each}
      </div>

      <section class="side">
        {#if !focus}
          <div class="hint">
            <Icon name="layers" size={28} />
            <p>Pick the files and folders that make up this asset.</p>
            <p class="dim">Select a file to preview it: Unreal assets, TouchDesigner files, textures and 3D models open right here. A checked folder includes everything inside it, also files added later.</p>
          </div>
        {:else}
          <div class="side-head">
            <span class="crumbs">
              {#each crumbs as c, i (i)}
                {#if i > 0}<span class="sep">/</span>{/if}<span class:last={i === crumbs.length - 1}>{c}</span>
              {/each}
            </span>
            <button class:primary={stateOf(focus) === "off" || stateOf(focus) === "partial"} disabled={stateOf(focus) === "inherited"} onclick={() => focus && toggle(focus)}>
              {#if stateOf(focus) === "inherited"}Included by a folder{:else if stateOf(focus) === "on"}<Icon name="x" size={12} /> Remove{:else}<Icon name="plus" size={12} /> Add {focus.dir ? "folder" : "file"}{/if}
            </button>
          </div>
          {#if focus.dir}
            <div class="grid">
              {#each folderFiles as f (f.path)}
                {@const st = stateOf(f)}
                <button class="card" class:on={st === "on" || st === "inherited"} ondblclick={() => (f.dir ? (toggleOpen(f), choose(f)) : toggle(f))} onclick={() => choose(f)}>
                  {#if f.dir}
                    <span class="big-folder"><Icon name="folder" size={30} /></span>
                  {:else}
                    <FileThumb path={f.path} size={72} />
                  {/if}
                  <span class="cname" title={f.name}>{f.name}</span>
                  {#if st === "on" || st === "inherited"}<span class="tick"><Icon name="check" size={11} /></span>{/if}
                </button>
              {:else}
                <p class="dim pad">Empty folder.</p>
              {/each}
            </div>
          {:else}
            {#key focus.path}
              <div class="viewer"><WorkingFilePreview path={focus.path} /></div>
            {/key}
          {/if}
        {/if}
      </section>
    </div>

    <footer>
      <div class="chosen">
        {#each entries as m (m)}
          <span class="chip" class:pattern={patterns.includes(m)} title={m}>
            {#if m.endsWith("/**")}<Icon name="folder" size={11} />{/if}
            {m.replace(/\/\*\*$/, "")}
            <button aria-label="Remove {m}" onclick={() => removeEntry(m)}><Icon name="x" size={10} /></button>
          </span>
        {:else}
          <span class="dim">Nothing chosen yet.</span>
        {/each}
      </div>
      <span class="count">
        {#if preview}{preview.count.toLocaleString()} {preview.count === 1 ? "file" : "files"}{/if}
      </span>
      <button onclick={onClose}>Cancel</button>
      <button class="primary" disabled={!entries.length} onclick={() => onDone(entries)}>Use selection</button>
    </footer>
  </div>
</div>

<style>
  .metatag {
    padding: 0 5px;
    border: 1px solid var(--border);
    border-radius: 4px;
    font-size: 10px;
    color: var(--text-dim);
    white-space: nowrap;
  }
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 60;
    display: grid;
    place-items: center;
    background: rgba(0, 0, 0, 0.55);
  }
  .picker {
    width: min(1180px, calc(100vw - 40px));
    height: min(820px, calc(100vh - 40px));
    display: flex;
    flex-direction: column;
    background: var(--bg-2);
    border: 1px solid var(--border);
    border-radius: 10px;
    box-shadow: 0 20px 60px rgba(0, 0, 0, 0.5);
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px 10px 14px;
    border-bottom: 1px solid var(--border);
  }
  h2 {
    margin: 0;
    font-size: 14px;
    flex: 1;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .search {
    width: 220px;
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
  .check {
    display: flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
    color: var(--text-dim);
    white-space: nowrap;
  }
  button.tiny {
    padding: 3px 5px;
    display: inline-grid;
    place-items: center;
    border: none;
    background: none;
    color: var(--text-dim);
  }
  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(280px, 38%) 1fr;
  }
  .tree {
    overflow: auto;
    border-right: 1px solid var(--border);
    background: var(--bg);
    padding: 4px 0;
    outline: none;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding-right: 10px;
    font-size: 13px;
    cursor: default;
    user-select: none;
  }
  .row:hover {
    background: var(--accent-soft);
  }
  .row.focus {
    background: var(--selection);
  }
  .row.ignored {
    opacity: 0.5;
  }
  .twisty {
    width: 16px;
    height: 16px;
    flex: none;
    display: grid;
    place-items: center;
    padding: 0;
    border: none;
    background: none;
    color: var(--text-dim);
    transform: rotate(-90deg);
  }
  .twisty.open {
    transform: none;
  }
  .row input {
    margin: 0;
  }
  .folder {
    display: inline-grid;
    color: #e3b341;
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .size {
    font-size: 11px;
    color: var(--text-dim);
  }
  .side {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .hint {
    margin: auto;
    max-width: 380px;
    text-align: center;
    color: var(--text-dim);
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 24px;
  }
  .hint p {
    margin: 0;
  }
  .hint p:first-of-type {
    color: var(--text);
  }
  .side-head {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--border);
  }
  .side-head button {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12px;
  }
  .crumbs {
    flex: 1;
    min-width: 0;
    font-size: 12px;
    color: var(--text-dim);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .crumbs .last {
    color: var(--text);
    font-weight: 600;
  }
  .sep {
    margin: 0 3px;
    opacity: 0.6;
  }
  .viewer {
    flex: 1;
    min-height: 0;
  }
  .grid {
    flex: 1;
    overflow: auto;
    padding: 12px;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(104px, 1fr));
    gap: 8px;
    align-content: start;
  }
  .card {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 6px;
    padding: 10px 6px 8px;
    border: 1px solid transparent;
    border-radius: 8px;
    background: none;
    font-weight: normal;
  }
  .card:hover {
    background: var(--accent-soft);
  }
  .card.on {
    border-color: var(--accent);
    background: var(--selection);
  }
  .big-folder {
    width: 72px;
    height: 72px;
    display: grid;
    place-items: center;
    color: #e3b341;
  }
  .cname {
    max-width: 100%;
    font-size: 11px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tick {
    position: absolute;
    top: 6px;
    right: 6px;
    width: 16px;
    height: 16px;
    border-radius: 50%;
    display: grid;
    place-items: center;
    background: var(--accent);
    color: #fff;
  }
  footer {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
    border-top: 1px solid var(--border);
  }
  .chosen {
    flex: 1;
    min-width: 0;
    display: flex;
    gap: 5px;
    overflow-x: auto;
    font-size: 12px;
  }
  .chip {
    flex: none;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1px 3px 1px 7px;
    border-radius: 10px;
    background: var(--bg-3);
    border: 1px solid var(--border);
    font-family: var(--mono);
    font-size: 11px;
    max-width: 280px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .chip.pattern {
    border-style: dashed;
  }
  .chip button {
    padding: 1px;
    display: inline-grid;
    border: none;
    background: none;
    color: var(--text-dim);
  }
  .count {
    font-size: 12px;
    color: var(--text-dim);
    white-space: nowrap;
  }
  .dim {
    color: var(--text-dim);
  }
  .pad {
    padding: 8px 12px;
    margin: 0;
  }
  .err {
    color: #ffb4b0;
    padding: 8px 12px;
    margin: 0;
  }
</style>
