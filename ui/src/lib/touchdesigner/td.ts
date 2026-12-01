import type { ToeNetwork, ToeNode, ToeParam } from "../api";

/** Operator family colors, after TouchDesigner's network editor. */
export const FAMILY: Record<string, { color: string; label: string }> = {
  TOP: { color: "#8c63b5", label: "TOP" },
  CHOP: { color: "#5a9e47", label: "CHOP" },
  SOP: { color: "#4f7bc0", label: "SOP" },
  POP: { color: "#2f9fa8", label: "POP" },
  DAT: { color: "#c25a92", label: "DAT" },
  MAT: { color: "#b8a737", label: "MAT" },
  COMP: { color: "#8f8f8f", label: "COMP" },
};

export function familyColor(family: string): string {
  return FAMILY[family]?.color ?? "#8f8f8f";
}

/** Operator tile color set in TouchDesigner (0–1 RGB), as CSS. */
export function rgb(c: [number, number, number] | null): string | null {
  if (!c) return null;
  const b = (v: number) => Math.round(Math.min(1, Math.max(0, v)) * 255);
  return `rgb(${b(c[0])}, ${b(c[1])}, ${b(c[2])})`;
}

/** Annotate COMPs (comments, network boxes) are drawn as boxes, not tiles. */
export const isAnnotation = (n: ToeNode) => n.family === "COMP" && n.opType === "annotate";

/** Value of a parameter in the newer version (older for removed nodes). */
export function param(n: ToeNode, name: string): ToeParam | null {
  const p = n.params.find((p) => p.name === name);
  return p ? (p.after ?? p.before) : null;
}

/** Shown value: the expression when the parameter evaluates it. */
export function shown(p: ToeParam | null): string {
  if (!p) return "";
  return p.expressionMode && p.expr ? p.expr : p.value;
}

/** Index of an `outN` operator, from 0 (`out1` → 0). */
export function outIndex(name: string | null): number {
  const m = name?.match(/(\d+)$/);
  return m ? Math.max(0, Number(m[1]) - 1) : 0;
}

/** `project1/audio` → `/project1/audio`; "" → `/`. */
export const opPath = (p: string) => "/" + p;

export function parentOf(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i);
}

export const depth = (path: string) => (path ? path.split("/").length : 0);

/** The network to open first: the shallowest one with the most changes, else /project1. */
export function startNetwork(networks: ToeNetwork[], single: boolean): string {
  if (!single) {
    const changed = networks
      .filter((n) => n.changes > 0)
      .sort((a, b) => depth(a.path) - depth(b.path) || b.changes - a.changes);
    if (changed.length) return changed[0].path;
  }
  if (networks.some((n) => n.path === "project1")) return "project1";
  return networks.find((n) => n.path !== "")?.path ?? "";
}

export const DATA_LABEL: Record<string, string> = {
  text: "Text",
  table: "Table",
  cparm: "Custom parameters",
  panel: "Panel state",
  chop: "Stored channels",
  ts: "Time slice",
  start: "Start settings",
  parm: "Root parameters",
  grps: "Groups",
  application: "Application",
};
