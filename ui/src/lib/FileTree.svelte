<script lang="ts">
  import { api, errorText, KIND_LETTER, type ChangeKind, type TreeEntry } from "./api";
  import Icon from "./Icon.svelte";

  // Browses the full tree of one commit. Directories load lazily when opened;
  // `expanded` is bindable so the open folders survive switching commits.
  let {
    commitId,
    changed,
    selected,
    expanded = $bindable(new Set<string>()),
    onSelect,
    onContextMenu,
    onError,
  }: {
    commitId: string;
    changed: Map<string, ChangeKind>;
    selected: string | null;
    expanded?: Set<string>;
    onSelect: (path: string) => void;
    /** Right-click on a file (not on folders). */
    onContextMenu?: (e: MouseEvent, path: string) => void;
    onError: (msg: string) => void;
  } = $props();

  let children = $state(new Map<string, TreeEntry[]>());
  let loadedFor = "";

  /** Directories that contain at least one changed file. */
  const changedDirs = $derived.by(() => {
    const dirs = new Set<string>();
    for (const p of changed.keys()) {
      const parts = p.split("/");
      for (let i = 1; i < parts.length; i++) dirs.add(parts.slice(0, i).join("/"));
    }
    return dirs;
  });

  type Row = { entry: TreeEntry; depth: number };
  const rows = $derived.by(() => {
    const out: Row[] = [];
    const walk = (dir: string, depth: number) => {
      for (const entry of children.get(dir) ?? []) {
        out.push({ entry, depth });
        if (entry.kind === "dir" && expanded.has(entry.path)) walk(entry.path, depth + 1);
      }
    };
    walk("", 0);
    return out;
  });

  async function load(id: string, dir: string): Promise<boolean> {
    try {
      const entries = await api.commitTreeDir(id, dir);
      if (id !== commitId) return false;
      children.set(dir, entries);
      children = new Map(children);
      return true;
    } catch (e) {
      // A folder that is open from another commit may not exist in this one.
      if (dir === "") onError(errorText(e));
      return false;
    }
  }

  // Reload the root and every open folder whenever the commit changes.
  $effect(() => {
    const id = commitId;
    if (id === loadedFor) return;
    loadedFor = id;
    children = new Map();
    (async () => {
      if (!(await load(id, ""))) return;
      const open = [...expanded].sort((a, b) => a.split("/").length - b.split("/").length);
      const gone: string[] = [];
      for (const dir of open) if (!(await load(id, dir))) gone.push(dir);
      if (gone.length && id === commitId) {
        expanded = new Set([...expanded].filter((d) => !gone.includes(d)));
      }
    })();
  });

  async function toggle(entry: TreeEntry) {
    const next = new Set(expanded);
    if (next.has(entry.path)) {
      next.delete(entry.path);
    } else {
      next.add(entry.path);
      if (!children.has(entry.path)) await load(commitId, entry.path);
    }
    expanded = next;
  }

  function click(entry: TreeEntry) {
    if (entry.kind === "dir") toggle(entry);
    else if (entry.kind !== "submodule") onSelect(entry.path);
  }

  function formatSize(n: number | null): string {
    if (n == null) return "";
    if (n < 1024) return `${n} B`;
    if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
    return `${(n / 1024 / 1024).toFixed(1)} MB`;
  }
</script>

<ul class="tree">
  {#each rows as { entry, depth } (entry.path)}
    {@const kind = changed.get(entry.path)}
    <li
      class:selected={entry.path === selected}
      class:dir={entry.kind === "dir"}
      style="padding-left: {8 + depth * 14}px"
      title={entry.path}
      onclick={() => click(entry)}
      oncontextmenu={(e) => entry.kind === "file" && onContextMenu?.(e, entry.path)}
    >
      {#if entry.kind === "dir"}
        <span class="chev" class:open={expanded.has(entry.path)}><Icon name="chevron" size={12} /></span>
        <span class="icon"><Icon name="folder" size={14} /></span>
      {:else}
        <span class="chev"></span>
        <span class="icon"><Icon name={entry.kind === "submodule" ? "branch" : "file"} size={14} /></span>
      {/if}
      <span class="name" class:kind-modified={entry.kind === "dir" && changedDirs.has(entry.path)}>
        {entry.name}
      </span>
      {#if kind}
        <span class="kind kind-{kind}">{KIND_LETTER[kind]}</span>
      {:else if entry.kind !== "dir"}
        <span class="size dim">{formatSize(entry.size)}</span>
      {/if}
    </li>
  {:else}
    <li class="dim">Loading…</li>
  {/each}
</ul>

<style>
  .tree {
    list-style: none;
    margin: 0;
    padding: 4px 0;
  }
  li {
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 2px 10px 2px 8px;
    cursor: default;
    white-space: nowrap;
  }
  li:hover {
    background: var(--bg-3);
  }
  li.selected {
    background: var(--selection);
  }
  .chev {
    width: 12px;
    flex: none;
    display: flex;
    color: var(--text-dim);
    transform: rotate(-90deg);
    transition: transform 0.1s;
  }
  .chev.open {
    transform: none;
  }
  .icon {
    flex: none;
    display: flex;
    color: var(--text-dim);
  }
  .dir .icon {
    color: var(--text);
  }
  .name {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .size {
    font-size: 11px;
  }
</style>
