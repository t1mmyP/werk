<script lang="ts">
  import { ask } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { untrack } from "svelte";
  import {
    api,
    errorText,
    KIND_LETTER,
    type ChangeKind,
    type FileDiff,
    type RepoInfo,
    type StatusEntry,
  } from "./api";
  import ContextMenu, { menuAt, type MenuItem, type MenuState } from "./ContextMenu.svelte";
  import Dialog from "./Dialog.svelte";
  import DiffView from "./DiffView.svelte";
  import DiscardDialog from "./DiscardDialog.svelte";
  import Icon from "./Icon.svelte";
  import ImageCompare, { type Side } from "./preview/ImageCompare.svelte";
  import UnrealAssetView from "./unreal/UnrealAssetView.svelte";
  import UnityScenePreview from "./unity/UnityScenePreview.svelte";
  import ToeView from "./touchdesigner/ToeView.svelte";
  import type { AssetSource } from "./api";
  import { hasTextSource, previewKind } from "./preview/kinds";

  let {
    info,
    status,
    reveal = null,
    onChanged,
    onError,
  }: {
    info: RepoInfo;
    status: StatusEntry[];
    /** A file to select and scroll to (e.g. from an error dialog); a new object reveals again. */
    reveal?: { path: string } | null;
    onChanged: () => Promise<void>;
    onError: (msg: string, retry?: () => Promise<unknown>) => void;
  } = $props();

  type ListKey = "unstaged" | "staged";
  type Move = "stage" | "unstage";
  /** One queued stage/unstage call; shared by every path it moves. */
  type MoveOp = { move: Move; done: boolean };
  type Row = { path: string; oldPath: string | null; kind: ChangeKind; moving: boolean };

  // Selection lives in one list at a time. `anchor` is where Shift+click ranges
  // start; `focusPath` is the last clicked file, whose diff is shown.
  let selList = $state<ListKey>("unstaged");
  let selPaths = $state<string[]>([]);
  let anchor = $state<string | null>(null);
  let focusPath = $state<string | null>(null);
  let hoverList = $state<ListKey | null>(null);
  let diff = $state<FileDiff | null>(null);
  let diffLoading = $state(false);
  let message = $state("");
  let amend = $state(false);
  let busyCount = $state(0);
  const busy = $derived(busyCount > 0);

  // Files being staged/unstaged. They are shown in their target list right away
  // (animated) and stay there until the status refresh after the queue drains.
  let pending = $state(new Map<string, MoveOp>());

  // Every git operation runs through one serial queue, so a long stage never
  // blocks the UI and two operations never fight over the index lock.
  let queue: Promise<void> = Promise.resolve();
  let outstanding = 0;

  function enqueue(op: () => Promise<void>) {
    outstanding++;
    queue = queue.then(op).then(async () => {
      if (--outstanding === 0) await settle();
    });
  }

  /** Re-reads the status, then drops the overlay for operations that finished. */
  async function settle() {
    const finished = new Set([...pending.values()].filter((o) => o.done));
    await onChanged().catch(() => {});
    if (finished.size) pending = new Map([...pending].filter(([, o]) => !finished.has(o)));
  }

  function move(kind: Move, paths: string[]) {
    paths = paths.filter((p) => !pending.has(p));
    if (!paths.length) return;
    const op: MoveOp = { move: kind, done: false };
    const next = new Map(pending);
    for (const p of paths) next.set(p, op);
    pending = next;
    enqueue(async () => {
      try {
        await (kind === "stage" ? api.stage(paths) : api.unstage(paths));
        op.done = true;
      } catch (e) {
        onError(errorText(e));
        pending = new Map([...pending].filter(([, o]) => o !== op));
      }
    });
  }

  /** Commit, discard: queued like the rest, and they lock the buttons while running. */
  function run(op: () => Promise<unknown>) {
    busyCount++;
    enqueue(async () => {
      try {
        await op();
      } catch (e) {
        onError(errorText(e), op);
      } finally {
        busyCount--;
      }
    });
  }

  const asStaged = (k: ChangeKind): ChangeKind => (k === "untracked" ? "added" : k);
  const asUnstaged = (k: ChangeKind): ChangeKind => (k === "added" ? "untracked" : k);

  const unstaged = $derived.by(() => {
    const rows: Row[] = [];
    for (const e of status) {
      const op = pending.get(e.path);
      if (op?.move === "stage") continue;
      if (e.unstaged) rows.push({ path: e.path, oldPath: null, kind: e.unstaged, moving: !!op });
      else if (op && e.staged) rows.push({ path: e.path, oldPath: null, kind: asUnstaged(e.staged), moving: true });
    }
    return rows;
  });
  const staged = $derived.by(() => {
    const rows: Row[] = [];
    for (const e of status) {
      const op = pending.get(e.path);
      if (op?.move === "unstage") continue;
      if (e.staged) rows.push({ path: e.path, oldPath: e.oldPath, kind: e.staged, moving: !!op });
      else if (op && e.unstaged) rows.push({ path: e.path, oldPath: null, kind: asStaged(e.unstaged), moving: true });
    }
    return rows;
  });
  const listOf = (k: ListKey) => (k === "staged" ? staged : unstaged);
  const movingInto = (k: ListKey) => listOf(k).filter((r) => r.moving).length;
  const stagingCount = $derived(movingInto("staged"));
  const unstagingCount = $derived(movingInto("unstaged"));
  const idle = (rows: Row[]) => rows.filter((r) => !r.moving).map((r) => r.path);

  // ---- Tree view: the lists grouped by folder. Folders with a single subfolder
  // and no files of their own are merged into one row ("Assets/Textures").
  // The tree is the default; only an explicit switch to the list sticks. (The
  // older "werk.changes.view" key was also written on load, so it is ignored.)
  const VIEW_KEY = "werk.changes.layout";
  let treeView = $state(localStorage.getItem(VIEW_KEY) !== "list");

  function toggleTreeView() {
    treeView = !treeView;
    localStorage.setItem(VIEW_KEY, treeView ? "tree" : "list");
  }
  /** Collapsed folders, keyed `${list}:${path}`. */
  let collapsed = $state(new Set<string>());

  type Item =
    | { type: "dir"; path: string; label: string; depth: number; files: Row[] }
    | { type: "file"; row: Row; depth: number };
  type Dir = { path: string; dirs: Map<string, Dir>; files: Row[] };

  const byName = (a: string, b: string) => a.localeCompare(b, undefined, { numeric: true, sensitivity: "base" });
  const baseName = (p: string) => p.slice(p.lastIndexOf("/") + 1);

  function treeItems(k: ListKey, rows: Row[]): Item[] {
    const root: Dir = { path: "", dirs: new Map(), files: [] };
    for (const r of rows) {
      let d = root;
      for (const part of r.path.split("/").slice(0, -1)) {
        let next = d.dirs.get(part);
        if (!next) {
          next = { path: d.path ? `${d.path}/${part}` : part, dirs: new Map(), files: [] };
          d.dirs.set(part, next);
        }
        d = next;
      }
      d.files.push(r);
    }
    // A folder's files in the order the tree shows them.
    const filesIn = (d: Dir): Row[] => [
      ...[...d.dirs.keys()].sort(byName).flatMap((n) => filesIn(d.dirs.get(n)!)),
      ...[...d.files].sort((a, b) => byName(baseName(a.path), baseName(b.path))),
    ];
    const out: Item[] = [];
    const walk = (d: Dir, depth: number) => {
      for (const name of [...d.dirs.keys()].sort(byName)) {
        let sub = d.dirs.get(name)!;
        let label = name;
        while (sub.dirs.size === 1 && sub.files.length === 0) {
          const [childName, child] = [...sub.dirs][0];
          label += `/${childName}`;
          sub = child;
        }
        out.push({ type: "dir", path: sub.path, label, depth, files: filesIn(sub) });
        if (!collapsed.has(`${k}:${sub.path}`)) walk(sub, depth + 1);
      }
      for (const row of [...d.files].sort((a, b) => byName(baseName(a.path), baseName(b.path)))) {
        out.push({ type: "file", row, depth });
      }
    };
    walk(root, 0);
    return out;
  }

  const unstagedTree = $derived(treeView ? treeItems("unstaged", unstaged) : []);
  const stagedTree = $derived(treeView ? treeItems("staged", staged) : []);
  const treeOf = (k: ListKey) => (k === "staged" ? stagedTree : unstagedTree);

  /** Files in the order they are shown, for Shift+click ranges. */
  function visibleOf(k: ListKey): Row[] {
    if (!treeView) return listOf(k);
    return treeOf(k).flatMap((it) => (it.type === "file" ? [it.row] : []));
  }

  function toggleDir(k: ListKey, path: string) {
    const key = `${k}:${path}`;
    const next = new Set(collapsed);
    if (!next.delete(key)) next.add(key);
    collapsed = next;
  }

  // The selected paths that still exist in their list, in list order.
  const selection = $derived.by(() => {
    const set = new Set(selPaths);
    return listOf(selList).filter((r) => set.has(r.path)).map((r) => r.path);
  });
  const selSet = $derived(new Set(selection));
  const shownPath = $derived(
    focusPath && selSet.has(focusPath) ? focusPath : (selection[selection.length - 1] ?? null),
  );

  function isSelected(k: ListKey, path: string) {
    return selList === k && selSet.has(path);
  }

  function selectOnly(k: ListKey, path: string) {
    selList = k;
    selPaths = [path];
    anchor = focusPath = path;
  }

  function select(ev: MouseEvent, k: ListKey, path: string) {
    if (suppressClick) return;
    const additive = ev.ctrlKey || ev.metaKey;
    if (k !== selList) return selectOnly(k, path);
    if (ev.shiftKey) {
      const paths = visibleOf(k).map((r) => r.path);
      const from = anchor ? paths.indexOf(anchor) : -1;
      const to = paths.indexOf(path);
      const range = from < 0 ? [path] : paths.slice(Math.min(from, to), Math.max(from, to) + 1);
      selPaths = additive ? [...new Set([...selection, ...range])] : range;
      if (from < 0) anchor = path;
      focusPath = path;
    } else if (additive) {
      selPaths = selSet.has(path) ? selection.filter((p) => p !== path) : [...selection, path];
      anchor = focusPath = path;
    } else {
      selectOnly(k, path);
    }
  }

  /** Click on a folder row: selects every file beneath it (Ctrl/Cmd adds or removes them). */
  function selectDir(ev: MouseEvent, k: ListKey, files: Row[]) {
    if (suppressClick || !files.length) return;
    const paths = files.map((r) => r.path);
    const additive = ev.ctrlKey || ev.metaKey || ev.shiftKey;
    if (additive && k === selList) {
      const all = paths.every((p) => selSet.has(p));
      const drop = new Set(paths);
      selPaths = all ? selection.filter((p) => !drop.has(p)) : [...new Set([...selection, ...paths])];
    } else {
      selList = k;
      selPaths = paths;
    }
    anchor = focusPath = paths[0];
  }

  function isDirSelected(k: ListKey, files: Row[]) {
    return selList === k && files.length > 0 && files.every((r) => selSet.has(r.path));
  }

  // A row button acts on the whole selection when its row is part of it.
  function targets(k: ListKey, path: string) {
    return isSelected(k, path) ? selection : [path];
  }

  function clearSelection() {
    selPaths = [];
    anchor = focusPath = null;
  }

  /** A click on the list background (not on a file row) deselects. */
  function onListClick(ev: MouseEvent) {
    if (suppressClick || ev.ctrlKey || ev.metaKey || ev.shiftKey) return;
    const row = (ev.target as HTMLElement).closest("li");
    if (!row || row.classList.contains("empty")) clearSelection();
  }

  function selectAll(k: ListKey) {
    const paths = listOf(k).map((r) => r.path);
    if (k !== selList || !focusPath || !paths.includes(focusPath)) focusPath = paths[0] ?? null;
    selList = k;
    selPaths = paths;
    anchor = paths[0] ?? null;
  }

  // Shows `reveal`: selects it in the list that holds it, opens its folders and scrolls to it.
  $effect(() => {
    const target = reveal;
    if (!target) return;
    untrack(() => {
      const k: ListKey | null = unstaged.some((r) => r.path === target.path)
        ? "unstaged"
        : staged.some((r) => r.path === target.path)
          ? "staged"
          : null;
      if (!k) return;
      const parts = target.path.split("/").slice(0, -1);
      const open = new Set(collapsed);
      parts.forEach((_, i) => open.delete(`${k}:${parts.slice(0, i + 1).join("/")}`));
      collapsed = open;
      selectOnly(k, target.path);
      requestAnimationFrame(() =>
        document
          .querySelector(`section[data-list="${k}"] li[data-path="${CSS.escape(target.path)}"]`)
          ?.scrollIntoView({ block: "center" }),
      );
    });
  });

  // ---- Drag and drop (pointer based; the WebView's native DnD is reserved for OS file drops).
  let drag = $state<{ from: ListKey; paths: string[]; x: number; y: number } | null>(null);
  let dropTarget = $state<ListKey | null>(null);
  let suppressClick = false;
  let endDrag: (() => void) | null = null;

  function listAt(x: number, y: number): ListKey | null {
    const el = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-list]");
    return (el?.dataset.list as ListKey | undefined) ?? null;
  }

  /** Starts a drag from a file row (`rows` is that file) or a folder row (its files). */
  function onRowDown(ev: PointerEvent, k: ListKey, rows: Row[]) {
    if (ev.button !== 0 || ev.shiftKey || ev.ctrlKey || ev.metaKey) return;
    const own = rows.filter((r) => !r.moving).map((r) => r.path);
    if (!own.length) return;
    if ((ev.target as HTMLElement).closest("button")) return;
    const sx = ev.clientX;
    const sy = ev.clientY;

    const onMove = (e: PointerEvent) => {
      if (!drag) {
        if (Math.hypot(e.clientX - sx, e.clientY - sy) < 5) return;
        if (!own.every((p) => isSelected(k, p))) {
          selList = k;
          selPaths = own;
          anchor = focusPath = own[0];
        }
        const moving = new Set(listOf(k).filter((r) => r.moving).map((r) => r.path));
        drag = { from: k, paths: selection.filter((p) => !moving.has(p)), x: e.clientX, y: e.clientY };
      }
      drag.x = e.clientX;
      drag.y = e.clientY;
      const over = listAt(e.clientX, e.clientY);
      dropTarget = over && over !== drag.from ? over : null;
    };
    const finish = (drop: boolean) => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
      endDrag = null;
      if (drag) {
        if (drop && dropTarget) move(dropTarget === "staged" ? "stage" : "unstage", drag.paths);
        // Swallow the click that follows the pointerup of a drag.
        suppressClick = true;
        setTimeout(() => (suppressClick = false));
      }
      drag = null;
      dropTarget = null;
    };
    const onUp = () => finish(true);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
    endDrag = () => finish(false);
  }

  function onWindowKey(e: KeyboardEvent) {
    if (e.key === "Escape" && endDrag) {
      e.preventDefault();
      endDrag();
      return;
    }
    if (confirmDiscard || stashing || menu) return; // dialogs and menus handle their own keys
    const t = e.target as HTMLElement | null;
    if (t && (t.isContentEditable || ["INPUT", "TEXTAREA", "SELECT", "BUTTON"].includes(t.tagName))) return;
    if (e.key === "Escape" && selPaths.length) {
      e.preventDefault();
      clearSelection();
    } else if (e.key.toLowerCase() === "a" && (e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey) {
      e.preventDefault();
      selectAll(hoverList ?? "unstaged");
    } else if ((e.key === "Delete" || e.key === "Backspace") && !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey) {
      // Only unstaged changes can be discarded (like the row button).
      if (selList !== "unstaged" || !selection.length) return;
      e.preventDefault();
      discard(selection);
    } else if (e.key === "Enter" && !e.ctrlKey && !e.metaKey && !e.altKey && selection.length) {
      e.preventDefault();
      move(selList === "unstaged" ? "stage" : "unstage", selection);
    }
  }

  // Reload the diff whenever the shown file or the status (file contents) changes.
  $effect(() => {
    const path = shownPath;
    const isStaged = selList === "staged";
    void status; // re-run on every status refresh, not only when the path changes
    if (!path) {
      diff = null;
      return;
    }
    let cancelled = false;
    // Untracked: reading `diff` here would re-run this effect on every load.
    diffLoading = untrack(() => diff) === null;
    api
      .workingFileDiff(path, isStaged)
      .then((d) => !cancelled && (diff = d))
      .catch((e) => !cancelled && onError(errorText(e)))
      .finally(() => !cancelled && (diffLoading = false));
    return () => (cancelled = true);
  });

  // ---- Image preview: changed images are shown before/after instead of a diff.
  const shownRow = $derived(shownPath ? (listOf(selList).find((r) => r.path === shownPath) ?? null) : null);
  /** Text formats (SVG) can switch between the preview and the text diff. */
  let showDiff = $state(false);

  const compare = $derived.by(() => {
    const r = shownRow;
    if (!r) return null;
    const pk = previewKind(r.path);
    if (pk !== "image" && pk !== "tga") return null;
    const isStaged = selList === "staged";
    const side = (label: string, path: string, source: "head" | "index" | "workdir"): Side => ({
      label,
      path,
      load: () => api.workingFileBytes(path, source),
    });
    const beforePath = r.oldPath ?? r.path;
    const isNew = r.kind === "added" || r.kind === "untracked";
    const before = isNew ? null : side("Before", beforePath, isStaged ? "head" : "index");
    const after = r.kind === "deleted" ? null : side("After", r.path, isStaged ? "index" : "workdir");
    return { row: r, before, after };
  });

  /** Unreal assets and TouchDesigner files: before/after read and compared by the backend. */
  const unrealCompare = $derived.by(() => {
    const r = shownRow;
    if (!r || (previewKind(r.path) !== "unreal" && previewKind(r.path) !== "touchdesigner")) return null;
    const isStaged = selList === "staged";
    const src = (path: string, source: "head" | "index" | "workdir"): AssetSource => ({ kind: "working", path, source });
    const isNew = r.kind === "added" || r.kind === "untracked";
    const before = isNew ? null : src(r.oldPath ?? r.path, isStaged ? "head" : "index");
    const after = r.kind === "deleted" ? null : src(r.path, isStaged ? "index" : "workdir");
    return { row: r, before, after };
  });

  /** Unity scenes and prefabs: a scene view, with the text diff one click away. */
  const unityCompare = $derived.by(() => {
    const r = shownRow;
    if (!r || previewKind(r.path) !== "unity") return null;
    const isStaged = selList === "staged";
    const src = (path: string, source: "head" | "index" | "workdir"): AssetSource => ({ kind: "working", path, source });
    const isNew = r.kind === "added" || r.kind === "untracked";
    const before = isNew ? null : src(r.oldPath ?? r.path, isStaged ? "head" : "index");
    const after = r.kind === "deleted" ? null : src(r.path, isStaged ? "index" : "workdir");
    return { row: r, before, after };
  });

  // ---- Discard: asks first, unless "Don't ask again" was ticked once.
  const SKIP_DISCARD_CONFIRM_KEY = "werk.discard.skipConfirm";
  let confirmDiscard = $state<string[] | null>(null);

  function discard(paths: string[]) {
    paths = paths.filter((p) => !pending.has(p));
    if (!paths.length || busy || confirmDiscard) return;
    if (localStorage.getItem(SKIP_DISCARD_CONFIRM_KEY) === "1") run(() => api.discard(paths));
    else confirmDiscard = paths;
  }

  function onDiscardConfirmed(dontAsk: boolean) {
    const paths = confirmDiscard;
    confirmDiscard = null;
    if (dontAsk) localStorage.setItem(SKIP_DISCARD_CONFIRM_KEY, "1");
    if (paths?.length) run(() => api.discard(paths));
  }

  function commit() {
    const msg = message;
    const isAmend = amend;
    run(async () => {
      await api.commit(msg, isAmend);
      message = "";
      amend = false;
    });
  }

  async function toggleAmend() {
    // Pre-fill the last commit message when starting an amend.
    if (amend && !message.trim() && info.headCommit) {
      const d = await api.commitDetails(info.headCommit);
      message = d.commit.message.trim();
    }
  }

  function onCommitKey(e: KeyboardEvent) {
    if (e.key === "Enter" && (e.ctrlKey || e.metaKey) && canCommit) commit();
  }

  const canCommit = $derived(!busy && message.trim().length > 0 && (staged.length > 0 || amend));

  // ---- Context menu on files and folders -------------------------------------

  let menu = $state<MenuState>(null);
  const copy = (text: string) => navigator.clipboard.writeText(text).catch((e) => onError(errorText(e)));
  const conflicts = $derived(status.filter((e) => e.unstaged === "conflicted"));
  const conflictSet = $derived(new Set(conflicts.map((e) => e.path)));

  function showInFolder(path: string) {
    const sep = info.path.includes("\\") ? "\\" : "/";
    revealItemInDir(`${info.path}${sep}${path.split("/").join(sep)}`).catch((e) => onError(errorText(e)));
  }

  /** Right-click: acts on the selection when the row is part of it, else selects the row first. */
  function rowMenu(e: MouseEvent, k: ListKey, rows: Row[]) {
    const own = rows.filter((r) => !r.moving).map((r) => r.path);
    if (!own.length) return e.preventDefault();
    let paths: string[];
    if (own.every((p) => isSelected(k, p))) {
      paths = selection.filter((p) => !pending.has(p));
    } else {
      selList = k;
      selPaths = own;
      anchor = focusPath = own[0];
      paths = own;
    }
    const n = paths.length;
    const what = n === 1 ? `"${baseName(paths[0])}"` : `${n.toLocaleString()} files`;
    const conflicted = paths.filter((p) => conflictSet.has(p));
    const items: MenuItem[] = [{ heading: n === 1 ? paths[0] : `${n.toLocaleString()} files` }];
    if (conflicted.length) {
      items.push(
        { label: `Keep ${sides.mine}`, icon: "check", run: () => resolve(conflicted, "mine") },
        { label: `Take ${sides.theirs}`, icon: "download", run: () => resolve(conflicted, "theirs") },
        { label: "Mark as resolved", icon: "check", title: "You fixed the file yourself: stage it", run: () => move("stage", conflicted) },
        { separator: true },
      );
    }
    if (k === "unstaged") {
      items.push(
        { label: `Stage ${what}`, icon: "plus", run: () => move("stage", paths) },
        { label: `Discard ${what}…`, icon: "undo", danger: true, disabled: !!conflicted.length, run: () => discard(paths) },
      );
    } else {
      items.push({ label: `Unstage ${what}`, icon: "back", run: () => move("unstage", paths) });
    }
    items.push(
      { separator: true },
      { label: `Stash ${what}…`, icon: "archive", disabled: !!conflicts.length, run: () => startStash(paths) },
      { label: "Stash all changes…", icon: "archive", disabled: !!conflicts.length, run: () => startStash([]) },
      { separator: true },
    );
    if (n === 1) {
      items.push({
        label: "File history",
        icon: "history",
        disabled: info.isUnborn,
        run: () => api.openFileHistory(paths[0]).catch((err) => onError(errorText(err))),
      });
    }
    items.push({ label: "Show in folder", icon: "folder", run: () => showInFolder(paths[0]) });
    items.push({ label: n === 1 ? "Copy path" : "Copy paths", icon: "copy", run: () => copy(paths.join("\n")) });
    menu = menuAt(e, items);
  }

  // ---- Stash ------------------------------------------------------------------

  /** Files to stash (empty: everything) while the dialog is open. */
  let stashing = $state<{ paths: string[]; message: string; busy: boolean } | null>(null);

  function startStash(paths: string[]) {
    stashing = { paths, message: "", busy: false };
  }

  function doStash() {
    const st = stashing;
    if (!st) return;
    stashing = null;
    const msg = st.message.trim();
    run(async () => {
      await api.stashPush(st.paths, msg);
      clearSelection();
    });
  }

  // ---- Conflicts --------------------------------------------------------------

  /** What "mine" and "theirs" are in the operation that stopped with conflicts. */
  const sides = $derived.by(() => {
    const branch = info.headBranch ? `"${info.headBranch}"` : "your branch";
    switch (info.state) {
      case "merge":
        return { mine: "my version", theirs: "their version", mineDesc: `what ${branch} had`, theirsDesc: "what the merged branch brings", op: "Merge" };
      case "rebase":
        return { mine: "my version", theirs: "their version", mineDesc: "your commit being replayed", theirsDesc: "the branch you rebase onto", op: "Rebase" };
      case "cherry-pick":
        return { mine: "my version", theirs: "their version", mineDesc: `what ${branch} had`, theirsDesc: "the picked commit", op: "Cherry-pick" };
      case "revert":
        return { mine: "my version", theirs: "the reverted version", mineDesc: `what ${branch} has now`, theirsDesc: "the file with the commit undone", op: "Revert" };
      default:
        return { mine: "my version", theirs: "the committed version", mineDesc: "your stashed changes", theirsDesc: "what is committed now", op: null };
    }
  });
  /** git's "ours" (HEAD) is "mine" in merges, not in rebases and stash applies. */
  const mineIsOurs = $derived(info.state === "merge" || info.state === "cherry-pick" || info.state === "revert");

  function resolve(paths: string[], keep: "mine" | "theirs") {
    run(() => api.resolveConflicts(paths, keep));
  }

  const shownConflict = $derived(
    shownPath && conflictSet.has(shownPath) ? (status.find((e) => e.path === shownPath) ?? null) : null,
  );
  const shownSides = $derived.by(() => {
    const c = shownConflict?.conflict;
    if (!c) return null;
    return { mine: mineIsOurs ? c.ours : c.theirs, theirs: mineIsOurs ? c.theirs : c.ours };
  });

  const ABORT: Record<string, string> = { merge: "Abort merge", rebase: "Abort rebase", "cherry-pick": "Abort cherry-pick", revert: "Abort revert" };
  const CONTINUE: Record<string, string> = { merge: "Commit merge", rebase: "Continue rebase", "cherry-pick": "Continue cherry-pick", revert: "Continue revert" };

  async function abortOp() {
    const ok = await ask(`${ABORT[info.state ?? ""] ?? "Abort"}? Everything goes back to how it was before it started.`, {
      title: ABORT[info.state ?? ""] ?? "Abort",
      kind: "warning",
      okLabel: "Abort",
    });
    if (ok) run(() => api.abortOperation());
  }

  function continueOp() {
    run(() => api.continueOperation());
  }
  const plural = (n: number) => `${n.toLocaleString()} file${n === 1 ? "" : "s"}`;
</script>

<svelte:window onkeydown={onWindowKey} />

{#if confirmDiscard}
  <DiscardDialog paths={confirmDiscard} onConfirm={onDiscardConfirmed} onCancel={() => (confirmDiscard = null)} />
{/if}

{#snippet progress(text: string)}
  <div class="progress" role="status">
    <span class="spin"></span>
    <span>{text}</span>
    <span class="bar"></span>
  </div>
{/snippet}

{#snippet rowButtons(k: ListKey, paths: string[], label: string)}
  {#if k === "unstaged"}
    <button class="ghost small row-btn" title={label ? "Discard " + label : "Discard"}
      onclick={(ev) => { ev.stopPropagation(); discard(paths); }}>↺</button>
    <button class="ghost small row-btn" title={label ? "Stage " + label : "Stage"}
      onclick={(ev) => { ev.stopPropagation(); move("stage", paths); }}>+</button>
  {:else}
    <button class="ghost small row-btn" title={label ? "Unstage " + label : "Unstage"}
      onclick={(ev) => { ev.stopPropagation(); move("unstage", paths); }}>−</button>
  {/if}
{/snippet}

{#snippet fileRow(k: ListKey, r: Row, depth: number | null)}
  <li
    data-path={r.path}
    class:selected={isSelected(k, r.path)}
    class:moving={r.moving}
    class:from-below={r.moving && k === "unstaged"}
    class:from-above={r.moving && k === "staged"}
    style:padding-left={depth === null ? null : `${28 + depth * 14}px`}
    onpointerdown={(ev) => onRowDown(ev, k, [r])}
    oncontextmenu={(ev) => rowMenu(ev, k, [r])}
    onclick={(ev) => select(ev, k, r.path)}
    ondblclick={() => !r.moving && move(k === "unstaged" ? "stage" : "unstage", [r.path])}
  >
    <span class="kind kind-{r.kind}">{KIND_LETTER[r.kind]}</span>
    {#if depth === null}
      <span class="path" title={r.path}>{r.oldPath ? `${r.oldPath} → ` : ""}{r.path}</span>
    {:else}
      <span class="path" title={r.oldPath ? `${r.oldPath} → ${r.path}` : r.path}>
        {baseName(r.path)}{#if r.oldPath}<span class="dim"> ← {r.oldPath}</span>{/if}
      </span>
    {/if}
    {#if r.moving}
      <span class="spin" title={k === "staged" ? "Staging…" : "Unstaging…"}></span>
    {:else}
      {@render rowButtons(k, targets(k, r.path), "")}
    {/if}
  </li>
{/snippet}

{#snippet rows(k: ListKey)}
  {#if treeView}
    {#each treeOf(k) as it (it.type === "dir" ? `dir:${it.path}` : it.row.path)}
      {#if it.type === "dir"}
        {@const open = !collapsed.has(`${k}:${it.path}`)}
        {@const free = idle(it.files)}
        <li class="dir" class:selected={isDirSelected(k, it.files)} style:padding-left="{10 + it.depth * 14}px"
          title={it.path}
          onpointerdown={(ev) => onRowDown(ev, k, it.files)}
          oncontextmenu={(ev) => rowMenu(ev, k, it.files)}
          onclick={(ev) => { ev.stopPropagation(); selectDir(ev, k, it.files); }}
          ondblclick={() => toggleDir(k, it.path)}>
          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <span class="chev" class:open role="button" tabindex="-1" aria-label={open ? "Collapse" : "Expand"}
            onpointerdown={(ev) => ev.stopPropagation()}
            ondblclick={(ev) => ev.stopPropagation()}
            onclick={(ev) => { ev.stopPropagation(); toggleDir(k, it.path); }}><Icon name="chevron" size={12} /></span>
          <span class="folder"><Icon name="folder" size={14} /></span>
          <span class="path">{it.label}</span>
          <span class="dir-count dim">{it.files.length.toLocaleString()}</span>
          {#if free.length}{@render rowButtons(k, free, "folder")}{/if}
        </li>
      {:else}
        {@render fileRow(k, it.row, it.depth)}
      {/if}
    {:else}
      {@render emptyRow(k)}
    {/each}
  {:else}
    {#each listOf(k) as r (r.path)}
      {@render fileRow(k, r, null)}
    {:else}
      {@render emptyRow(k)}
    {/each}
  {/if}
{/snippet}

{#snippet emptyRow(k: ListKey)}
  {#if k === "unstaged"}
    <li class="dim empty">{dropTarget === "unstaged" ? "Drop to unstage" : "Working tree clean"}</li>
  {:else}
    <li class="dim empty">{dropTarget === "staged" ? "Drop to stage" : "Nothing staged"}</li>
  {/if}
{/snippet}

{#snippet diffActions()}
  {#if (compare && hasTextSource(compare.row.path)) || unityCompare}
    <div class="switch">
      <button class="ghost tiny" class:active={!showDiff} onclick={() => (showDiff = false)}>Preview</button>
      <button class="ghost tiny" class:active={showDiff} onclick={() => (showDiff = true)}>Diff</button>
    </div>
  {/if}
{/snippet}

{#if menu}
  <ContextMenu {menu} onClose={() => (menu = null)} />
{/if}

{#if stashing}
  <Dialog
    title="Stash changes"
    icon="archive"
    submitLabel="Stash"
    onSubmit={doStash}
    onClose={() => (stashing = null)}
  >
    <p>
      {stashing.paths.length
        ? `Set the changes to ${stashing.paths.length === 1 ? `"${stashing.paths[0]}"` : `${stashing.paths.length.toLocaleString()} files`} aside`
        : "Set all changes aside, new files included"}.
      They disappear from Changes and wait under <strong>Stashes</strong> in the sidebar until you apply them.
    </p>
    <label class="field">
      <span>Message</span>
      <input bind:value={stashing.message} placeholder="e.g. lighting experiment" />
    </label>
  </Dialog>
{/if}

<div class="changes" class:dragging={!!drag}>
  <div class="files">
    {#if info.state || conflicts.length}
      <div class="op-banner" class:has-conflicts={conflicts.length > 0}>
        <Icon name={conflicts.length ? "alert" : "merge"} size={14} />
        <span class="op-text">
          {#if sides.op}<strong>{sides.op} in progress</strong>{:else}<strong>Stash applied with conflicts</strong>{/if}
          <span class="dim">
            · {conflicts.length
              ? `${conflicts.length} conflict${conflicts.length === 1 ? "" : "s"} left`
              : "all conflicts resolved"}
          </span>
        </span>
        {#if info.state && ABORT[info.state]}
          <button class="small" disabled={busy} onclick={abortOp}>Abort</button>
        {/if}
        {#if info.state && CONTINUE[info.state]}
          <button class="small primary" disabled={busy || conflicts.length > 0}
            title={conflicts.length ? "Resolve all conflicts first" : undefined}
            onclick={continueOp}>{CONTINUE[info.state]}</button>
        {/if}
      </div>
    {/if}
    <section
      role="group"
      data-list="unstaged"
      class:drop-target={dropTarget === "unstaged"}
      onmouseenter={() => (hoverList = "unstaged")}
      onmouseleave={() => (hoverList = null)}
    >
      <div class="pane-title">
        Unstaged <span class="count">{unstaged.length}</span>
        <span class="spacer"></span>
        <button class="ghost small icon-btn" title={treeView ? "Show as list" : "Show as folder tree"}
          aria-label={treeView ? "Show as list" : "Show as folder tree"}
          onclick={toggleTreeView}><Icon name={treeView ? "list" : "tree"} size={13} /></button>
        <button class="ghost small" disabled={busy || !idle(unstaged).length}
          onclick={() => discard(idle(unstaged))}>Discard all</button>
        <button class="small" disabled={!idle(unstaged).length}
          onclick={() => move("stage", idle(unstaged))}>Stage all</button>
      </div>
      {#if unstagingCount}{@render progress(`Unstaging ${plural(unstagingCount)}…`)}{/if}
      <ul onclick={onListClick}>
        {@render rows("unstaged")}
      </ul>
    </section>

    <section
      role="group"
      data-list="staged"
      class:drop-target={dropTarget === "staged"}
      onmouseenter={() => (hoverList = "staged")}
      onmouseleave={() => (hoverList = null)}
    >
      <div class="pane-title">
        Staged <span class="count">{staged.length}</span>
        <span class="spacer"></span>
        <button class="small" disabled={!idle(staged).length}
          onclick={() => move("unstage", idle(staged))}>Unstage all</button>
      </div>
      {#if stagingCount}{@render progress(`Staging ${plural(stagingCount)}…`)}{/if}
      <ul onclick={onListClick}>
        {@render rows("staged")}
      </ul>
    </section>

    <div class="commit-box">
      <textarea
        rows="4"
        placeholder="Commit message (Ctrl+Enter to commit)"
        bind:value={message}
        onkeydown={onCommitKey}
      ></textarea>
      <div class="commit-actions">
        <label class="dim">
          <input type="checkbox" bind:checked={amend} onchange={toggleAmend} disabled={info.isUnborn} />
          Amend last commit
        </label>
        <button class="primary" disabled={!canCommit} onclick={commit}>
          {amend ? "Amend" : `Commit${staged.length ? ` ${plural(staged.length)}` : ""}`}
        </button>
      </div>
    </div>
  </div>

  <div class="diff-pane">
    {#if shownConflict && shownSides}
      <div class="conflict-panel">
        <div class="conflict-head">
          <Icon name="alert" size={15} />
          <strong>Conflict in {baseName(shownConflict.path)}</strong>
          <span class="dim">
            {!shownSides.mine
              ? `– deleted in ${sides.mineDesc}, changed in ${sides.theirsDesc}`
              : !shownSides.theirs
                ? `– changed in ${sides.mineDesc}, deleted in ${sides.theirsDesc}`
                : "– both sides changed this file"}
          </span>
        </div>
        <div class="choices">
          <button class="choice" disabled={busy} onclick={() => resolve([shownConflict.path], "mine")}>
            <strong>{shownSides.mine ? `Keep ${sides.mine}` : "Keep it deleted"}</strong>
            <span class="dim">{sides.mineDesc}</span>
          </button>
          <button class="choice" disabled={busy} onclick={() => resolve([shownConflict.path], "theirs")}>
            <strong>{shownSides.theirs ? `Take ${sides.theirs}` : "Delete it"}</strong>
            <span class="dim">{sides.theirsDesc}</span>
          </button>
          {#if shownSides.mine && shownSides.theirs}
            <button class="choice" disabled={busy} onclick={() => move("stage", [shownConflict.path])}>
              <strong>Mark as resolved</strong>
              <span class="dim">you merged the file by hand</span>
            </button>
          {/if}
        </div>
        {#if shownSides.mine && shownSides.theirs && (!previewKind(shownConflict.path) || previewKind(shownConflict.path) === "unity")}
          <div class="dim hint">
            Text files can also be fixed by hand: edit the parts between <code>&lt;&lt;&lt;&lt;&lt;&lt;&lt;</code> and
            <code>&gt;&gt;&gt;&gt;&gt;&gt;&gt;</code>, then mark it as resolved.
          </div>
        {/if}
      </div>
    {/if}
    {#if unityCompare && !showDiff}
      <UnityScenePreview
        path={unityCompare.row.path}
        oldPath={unityCompare.row.oldPath}
        kind={unityCompare.row.kind}
        before={unityCompare.before}
        after={unityCompare.after}
        reloadKey={status}
        actions={diffActions}
      />
    {:else if unrealCompare && previewKind(unrealCompare.row.path) === "touchdesigner"}
      <ToeView
        path={unrealCompare.row.path}
        oldPath={unrealCompare.row.oldPath}
        kind={unrealCompare.row.kind}
        before={unrealCompare.before}
        after={unrealCompare.after}
        reloadKey={status}
      />
    {:else if unrealCompare}
      <UnrealAssetView
        path={unrealCompare.row.path}
        oldPath={unrealCompare.row.oldPath}
        kind={unrealCompare.row.kind}
        before={unrealCompare.before}
        after={unrealCompare.after}
        reloadKey={status}
      />
    {:else if compare && !showDiff}
      <ImageCompare
        path={compare.row.path}
        oldPath={compare.row.oldPath}
        kind={compare.row.kind}
        before={compare.before}
        after={compare.after}
        reloadKey={status}
        actions={diffActions}
      />
    {:else}
      <DiffView {diff} loading={diffLoading} actions={compare || unityCompare ? diffActions : undefined} />
    {/if}
  </div>
</div>

{#if drag && drag.paths.length}
  <div class="drag-ghost" class:can-drop={!!dropTarget} style="left: {drag.x + 14}px; top: {drag.y + 10}px">
    <span class="drag-count">{drag.paths.length.toLocaleString()}</span>
    {drag.paths.length === 1 ? drag.paths[0].split("/").pop() : "files"}
    {#if dropTarget}<span class="dim">→ {dropTarget === "staged" ? "stage" : "unstage"}</span>{/if}
  </div>
{/if}

<style>
  .changes {
    display: flex;
    height: 100%;
  }
  .changes.dragging,
  .changes.dragging * {
    cursor: grabbing !important;
  }
  .files {
    width: 360px;
    flex: none;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    background: var(--bg-2);
  }
  section {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    border-bottom: 1px solid var(--border);
    position: relative;
    transition: background 0.12s;
  }
  section.drop-target {
    background: var(--accent-soft);
  }
  section.drop-target::after {
    content: "";
    position: absolute;
    inset: 3px;
    border: 1px dashed var(--border-hover);
    border-radius: 6px;
    pointer-events: none;
  }
  .count {
    background: var(--bg-3);
    border-radius: 8px;
    padding: 0 6px;
  }
  .spacer {
    flex: 1;
  }
  button.small {
    padding: 1px 8px;
    font-size: 11px;
    text-transform: none;
    letter-spacing: 0;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 0 6px;
    overflow: auto;
    flex: 1;
  }
  li {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px 10px;
    cursor: default;
    user-select: none;
  }
  li:hover {
    background: var(--bg-3);
  }
  li.selected {
    background: var(--selection);
  }
  li.empty {
    justify-content: center;
    padding: 16px;
  }
  .path {
    flex: 1;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .icon-btn {
    display: flex;
    align-items: center;
    padding: 2px 5px;
  }
  li.dir {
    gap: 4px;
  }
  .chev {
    width: 16px;
    height: 16px;
    margin-left: -2px;
    align-items: center;
    justify-content: center;
    border-radius: 3px;
    cursor: pointer;
    flex: none;
    display: flex;
    color: var(--text-dim);
    transform: rotate(-90deg);
    transition: transform 0.1s;
  }
  .chev.open {
    transform: none;
  }
  .chev:hover {
    background: var(--border);
    color: var(--text);
  }
  .folder {
    flex: none;
    display: flex;
    margin-right: 2px;
  }
  .dir-count {
    font-size: 11px;
  }
  .switch {
    display: flex;
    gap: 2px;
  }
  .switch .active {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .row-btn {
    visibility: hidden;
    padding: 0 6px;
  }
  li:hover .row-btn {
    visibility: visible;
  }

  /* Files on their way into this list: slide in, then shimmer until git is done. */
  li.moving {
    position: relative;
    overflow: hidden;
    color: var(--text-dim);
  }
  li.moving::after {
    content: "";
    position: absolute;
    inset: 0;
    background: linear-gradient(90deg, transparent, rgba(255, 255, 255, 0.07), transparent);
    transform: translateX(-100%);
    animation: sweep 1.4s ease-in-out infinite;
    pointer-events: none;
  }
  li.from-above {
    animation: arrive-down 0.25s ease-out;
  }
  li.from-below {
    animation: arrive-up 0.25s ease-out;
  }
  @keyframes sweep {
    to {
      transform: translateX(100%);
    }
  }
  @keyframes arrive-down {
    from {
      opacity: 0;
      transform: translateY(-8px);
    }
  }
  @keyframes arrive-up {
    from {
      opacity: 0;
      transform: translateY(8px);
    }
  }

  .spin {
    flex: none;
    width: 10px;
    height: 10px;
    margin: 0 4px;
    border: 1.5px solid var(--border-hover);
    border-top-color: var(--text);
    border-radius: 50%;
    animation: spin 0.7s linear infinite;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }

  .progress {
    position: relative;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 10px 6px;
    font-size: 11px;
    color: var(--text-dim);
  }
  .progress .spin {
    margin: 0;
  }
  .progress .bar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 2px;
    overflow: hidden;
    background: var(--bg-3);
  }
  .progress .bar::before {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    width: 30%;
    background: var(--text);
    opacity: 0.6;
    animation: indeterminate 1.1s ease-in-out infinite;
  }
  @keyframes indeterminate {
    from {
      left: -30%;
    }
    to {
      left: 100%;
    }
  }

  .drag-ghost {
    position: fixed;
    z-index: 1000;
    pointer-events: none;
    display: flex;
    align-items: center;
    gap: 6px;
    max-width: 280px;
    padding: 4px 10px 4px 4px;
    font-size: 12px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    background: var(--bg-3);
    border: 1px solid var(--border-hover);
    border-radius: 6px;
    box-shadow: 0 6px 20px rgba(0, 0, 0, 0.5);
    opacity: 0.85;
    transition: opacity 0.1s;
  }
  .drag-ghost.can-drop {
    opacity: 1;
  }
  .drag-count {
    min-width: 18px;
    padding: 0 5px;
    text-align: center;
    border-radius: 4px;
    background: var(--accent);
    color: var(--accent-fg);
    font-weight: 600;
  }

  .commit-box {
    padding: 10px;
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  textarea {
    resize: vertical;
    min-height: 70px;
  }
  .commit-actions {
    display: flex;
    justify-content: space-between;
    align-items: center;
  }
  label {
    display: flex;
    gap: 6px;
    align-items: center;
  }
  .diff-pane {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .diff-pane > :global(*:last-child) {
    flex: 1;
    min-height: 0;
  }
  .op-banner {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--border);
    background: rgba(77, 148, 255, 0.1);
    color: var(--unpushed);
  }
  .op-banner.has-conflicts {
    background: rgba(229, 96, 90, 0.12);
    color: var(--deleted);
  }
  .op-text {
    flex: 1;
    min-width: 0;
    color: var(--text);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .conflict-panel {
    flex: none !important;
    padding: 12px 14px;
    border-bottom: 1px solid var(--border);
    background: rgba(229, 96, 90, 0.07);
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .conflict-head {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--deleted);
    flex-wrap: wrap;
  }
  .conflict-head strong {
    color: var(--text);
  }
  .choices {
    display: flex;
    gap: 8px;
    flex-wrap: wrap;
  }
  .choice {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 2px;
    padding: 7px 12px;
    text-align: left;
    min-width: 170px;
  }
  .choice span {
    font-size: 11.5px;
  }
  .hint {
    font-size: 12px;
  }
  .hint code {
    font-family: var(--mono);
    font-size: 11px;
  }
</style>
