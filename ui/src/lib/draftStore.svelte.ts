// Unfinished "new issue / pull request / release" forms. The views unmount when
// another tab opens, so whatever was typed is kept here (and in localStorage, so
// it also survives a restart) and listed as "WIP" on top of its list until it is
// created or discarded.
import { untrack } from "svelte";

export type DraftKind = "issue" | "pull" | "release";

export interface WipDraft {
  id: string;
  /** Repository the draft belongs to. */
  path: string;
  kind: DraftKind;
  /** Last change, ms since the epoch. */
  updatedAt: number;
  title: string;
  body: string;
  /** Pull requests: source and target branch, draft flag. */
  head?: string;
  base?: string;
  draft?: boolean;
  /** Releases: tag, branch to create it from, pre-release flag. */
  tag?: string;
  target?: string;
  prerelease?: boolean;
}

const KEY = "werk.wipDrafts";

function load(): WipDraft[] {
  try {
    const list = JSON.parse(localStorage.getItem(KEY) ?? "[]");
    return Array.isArray(list) ? list.filter((d) => d && typeof d.id === "string" && typeof d.path === "string") : [];
  } catch {
    return [];
  }
}

export const wip = $state<{ drafts: WipDraft[] }>({ drafts: load() });

function persist() {
  try {
    localStorage.setItem(KEY, JSON.stringify(wip.drafts));
  } catch {
    // Storage full or unavailable: the drafts still live for this session.
  }
}

// Another window (or this one) changed the drafts.
window.addEventListener("storage", (e) => {
  if (e.key === KEY) wip.drafts = load();
});

export function newDraftId(): string {
  return `${Date.now().toString(36)}-${Math.random().toString(36).slice(2, 8)}`;
}

/** Drafts of one list, newest first. */
export function draftsFor(path: string, kind: DraftKind): WipDraft[] {
  return wip.drafts.filter((d) => d.path === path && d.kind === kind).sort((a, b) => b.updatedAt - a.updatedAt);
}

export function getDraft(id: string): WipDraft | undefined {
  return wip.drafts.find((d) => d.id === id);
}

/**
 * Stores what the form holds; an empty form removes the draft instead.
 * Safe to call from an effect: it does not track the store.
 */
export function saveDraft(draft: Omit<WipDraft, "updatedAt">, empty: boolean) {
  untrack(() => {
    const i = wip.drafts.findIndex((d) => d.id === draft.id);
    if (empty) {
      if (i >= 0) discardDraft(draft.id);
      return;
    }
    const prev = i >= 0 ? wip.drafts[i] : undefined;
    // Nothing changed (e.g. the form was just reopened): keep its time.
    if (prev && sameContent(prev, draft)) return;
    const next = { ...draft, updatedAt: Date.now() };
    wip.drafts = i >= 0 ? wip.drafts.map((d, j) => (j === i ? next : d)) : [next, ...wip.drafts];
    persist();
  });
}

function sameContent(a: WipDraft, b: Omit<WipDraft, "updatedAt">): boolean {
  const keys = new Set([...Object.keys(a), ...Object.keys(b)]);
  keys.delete("updatedAt");
  return [...keys].every((k) => (a as unknown as Record<string, unknown>)[k] === (b as Record<string, unknown>)[k]);
}

export function discardDraft(id: string) {
  untrack(() => {
    if (!wip.drafts.some((d) => d.id === id)) return;
    wip.drafts = wip.drafts.filter((d) => d.id !== id);
    persist();
  });
}
