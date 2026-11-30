// Issues and pull requests this window is creating or has just changed, plus
// the open counts on the tabs. The host's lists can lag a few seconds behind a
// write, so the lists are reconciled with what we know locally until it catches up.
import { api, type NewTrackerItem, type StateFilter, type TrackerItem, type TrackerKind } from "./api";

/** The host returns one page; a full page means "at least this many". */
export const TRACKER_PAGE = 50;
/** How long a local write wins over the host's list. */
const RECENT_MS = 60_000;

export interface PendingItem {
  id: number;
  path: string;
  kind: TrackerKind;
  title: string;
}

interface Recent {
  path: string;
  item: TrackerItem;
  at: number;
}

export const tracker = $state<{
  /** Repository the counts belong to. */
  path: string | null;
  /** Open items per kind (null: unknown). */
  open: Record<TrackerKind, number | null>;
  /** Items being created right now. */
  pending: PendingItem[];
  /** Items created or changed lately, newest last. */
  recent: Recent[];
}>({ path: null, open: { pull: null, issue: null }, pending: [], recent: [] });

let pendingSeq = 0;

/** Starts the counts over for another repository (or none). */
export function resetTrackerCounts(path: string | null) {
  tracker.path = path;
  tracker.open = { pull: null, issue: null };
}

export function setOpenCount(path: string, kind: TrackerKind, n: number | null) {
  if (tracker.path === path) tracker.open[kind] = n;
}

function adjustOpenCount(path: string, kind: TrackerKind, delta: number) {
  const n = tracker.open[kind];
  if (tracker.path !== path || n === null) return;
  // A capped count ("50+") stays capped: one fewer may still be a full page.
  if (delta < 0 && n >= TRACKER_PAGE) return;
  tracker.open[kind] = Math.max(0, n + delta);
}

function secs(iso: string): number {
  const t = Date.parse(iso);
  return Number.isNaN(t) ? 0 : t;
}

function matches(item: TrackerItem, filter: StateFilter, search: string): boolean {
  if (filter === "open" && item.state !== "open") return false;
  if (filter === "closed" && item.state === "open") return false;
  return !search || item.title.toLowerCase().includes(search.toLowerCase());
}

function remember(path: string, item: TrackerItem) {
  tracker.recent = [
    ...tracker.recent.filter((r) => !(r.path === path && r.item.kind === item.kind && r.item.number === item.number)),
    { path, item, at: Date.now() },
  ];
}

/** The host's list with local writes it does not show yet. */
export function reconcile(
  path: string,
  kind: TrackerKind,
  list: TrackerItem[],
  filter: StateFilter,
  search = "",
): TrackerItem[] {
  let out = list;
  for (const r of tracker.recent) {
    if (r.path !== path || r.item.kind !== kind) continue;
    const i = out.findIndex((x) => x.number === r.item.number);
    if (i >= 0) {
      // The host caught up once its copy is at least as new as ours.
      if (secs(out[i].updatedAt) >= secs(r.item.updatedAt)) continue;
      out = matches(r.item, filter, "")
        ? out.map((x, j) => (j === i ? r.item : x))
        : out.filter((_, j) => j !== i);
    } else if (matches(r.item, filter, search)) {
      // Lists are sorted by last update, so a fresh write goes on top.
      out = [r.item, ...out];
    }
  }
  return out;
}

/** Lists items from the host, reconciled with local writes; an unfiltered open list also updates the count. */
export async function listTracker(
  path: string,
  kind: TrackerKind,
  filter: StateFilter,
  search = "",
): Promise<TrackerItem[]> {
  const s = search.trim();
  const list = await api.trackerList(kind, filter, s);
  const now = Date.now();
  // Forget writes the host shows now, and old ones it may never show (paging, filters).
  const stale = tracker.recent.filter((r) => {
    if (now - r.at >= RECENT_MS) return true;
    if (r.path !== path || r.item.kind !== kind) return false;
    const hostCopy = list.find((x) => x.number === r.item.number);
    return !!hostCopy && secs(hostCopy.updatedAt) >= secs(r.item.updatedAt);
  });
  if (stale.length) tracker.recent = tracker.recent.filter((r) => !stale.includes(r));
  const out = reconcile(path, kind, list, filter, s);
  if (filter === "open" && !s) setOpenCount(path, kind, out.length);
  return out;
}

/** Creates an item, showing a pending entry until the host answers. */
export async function createTracker(path: string, kind: TrackerKind, item: NewTrackerItem): Promise<TrackerItem> {
  const pending: PendingItem = { id: ++pendingSeq, path, kind, title: item.title };
  tracker.pending = [pending, ...tracker.pending];
  try {
    const created = await api.trackerCreate(kind, item);
    remember(path, created);
    if (created.state === "open") adjustOpenCount(path, kind, 1);
    return created;
  } finally {
    tracker.pending = tracker.pending.filter((p) => p.id !== pending.id);
  }
}

/** Records a change to an existing item (state, title, merge) so lists and counts follow at once. */
export function noteTrackerChange(path: string, before: TrackerItem, after: TrackerItem) {
  remember(path, after);
  const wasOpen = before.state === "open";
  const isOpen = after.state === "open";
  if (wasOpen !== isOpen) adjustOpenCount(path, after.kind, isOpen ? 1 : -1);
}
