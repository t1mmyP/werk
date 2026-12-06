// How asset files are shown: a category per extension (colour and short label
// for the badges), folder helpers and readable sizes.
import { extOf } from "../preview/kinds";

export type FileCategory = "unreal" | "map" | "texture" | "model" | "source" | "audio" | "td" | "unity" | "code" | "data" | "other";

const CATEGORIES: [FileCategory, string[]][] = [
  ["unreal", ["uasset"]],
  ["map", ["umap", "unity"]],
  ["texture", ["png", "jpg", "jpeg", "tga", "tif", "tiff", "exr", "hdr", "psd", "bmp", "gif", "webp", "dds", "svg", "avif"]],
  ["model", ["fbx", "obj", "glb", "gltf", "abc", "usd", "usda", "usdc", "usdz", "stl", "ply", "dae", "3mf"]],
  ["source", ["blend", "ma", "mb", "max", "c4d", "ztl", "zpr", "spp", "sbs", "sbsar", "hip", "hiplc", "hipnc", "kra", "afphoto"]],
  ["audio", ["wav", "mp3", "ogg", "flac", "aiff", "uexp"]],
  ["td", ["toe", "tox"]],
  ["unity", ["prefab", "mat", "asset", "controller", "anim", "meta", "shadergraph", "physicmaterial"]],
  ["code", ["cpp", "h", "hpp", "cs", "py", "js", "ts", "glsl", "hlsl", "usf", "ush", "shader", "lua"]],
  ["data", ["json", "toml", "yaml", "yml", "xml", "csv", "ini", "txt", "md"]],
];

const BY_EXT = new Map<string, FileCategory>(CATEGORIES.flatMap(([c, exts]) => exts.map((e) => [e, c] as const)));

export const CATEGORY_LABEL: Record<FileCategory, string> = {
  unreal: "Unreal asset",
  map: "Level",
  texture: "Texture",
  model: "3D model",
  source: "Source file",
  audio: "Audio",
  td: "TouchDesigner",
  unity: "Unity asset",
  code: "Code",
  data: "Data",
  other: "Other",
};

/** Badge colours, readable on the dark theme. */
export const CATEGORY_COLOR: Record<FileCategory, string> = {
  unreal: "#7aa2ff",
  map: "#c792ea",
  texture: "#4fbf6a",
  model: "#f78c6c",
  source: "#e3b341",
  audio: "#59c2c9",
  td: "#ff6b9a",
  unity: "#9aa5b1",
  code: "#82aaff",
  data: "#a0a7b4",
  other: "#7d8590",
};

export function categoryOf(path: string): FileCategory {
  return BY_EXT.get(extOf(path)) ?? "other";
}

export function baseName(path: string): string {
  return path.split("/").pop() ?? path;
}

export function dirName(path: string): string {
  const i = path.lastIndexOf("/");
  return i < 0 ? "" : path.slice(0, i);
}

/** The folder all paths share ("" if none). */
export function commonDir(paths: string[]): string {
  if (!paths.length) return "";
  let parts = dirName(paths[0]).split("/");
  for (const p of paths) {
    const d = dirName(p).split("/");
    let i = 0;
    while (i < parts.length && i < d.length && parts[i] === d[i]) i++;
    parts = parts.slice(0, i);
  }
  return parts.filter(Boolean).join("/");
}

export function formatSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let v = bytes / 1024;
  let i = 0;
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${v < 10 ? v.toFixed(1) : Math.round(v)} ${units[i]}`;
}

/** Files that have a picture worth loading (images and Unreal thumbnails). */
export function hasPicture(path: string): boolean {
  return ["png", "jpg", "jpeg", "webp", "gif", "uasset", "umap"].includes(extOf(path));
}

/** Pictures per file, shared by every view in the window. */
const pictures = new Map<string, Promise<string | null>>();
export function cachedPicture(path: string, load: (p: string) => Promise<string | null>): Promise<string | null> {
  let p = pictures.get(path);
  if (!p) {
    p = load(path).catch(() => null);
    pictures.set(path, p);
  }
  return p;
}
export function forgetPictures() {
  pictures.clear();
}
