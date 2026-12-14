/** Which kind of visual preview a file gets, decided by its extension. */
export type PreviewKind = "image" | "tga" | "model" | "unreal" | "unity" | "touchdesigner";

const IMAGE = new Set(["png", "jpg", "jpeg", "gif", "webp", "bmp", "ico", "avif", "svg"]);
export const MODEL_EXTS = ["glb", "gltf", "obj", "fbx", "stl", "ply", "dae", "3mf"] as const;
const MODEL = new Set<string>(MODEL_EXTS);
/** Unreal Engine packages, read by werk-uasset in the backend. */
const UNREAL = new Set(["uasset", "umap"]);
/** Unity scenes and prefabs (text YAML), read by werk-unity in the backend. */
const UNITY = new Set(["unity", "prefab"]);
/** TouchDesigner projects and components, unpacked with toeexpand in the backend. */
const TOUCHDESIGNER = new Set(["toe", "tox"]);
/** Text formats whose source is still worth reading next to the preview. */
const TEXTUAL = new Set(["svg", "gltf", "obj", "dae", "ply", "unity", "prefab"]);

export function extOf(path: string): string {
  const name = path.split("/").pop() ?? path;
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
}

export function previewKind(path: string): PreviewKind | null {
  const ext = extOf(path);
  if (IMAGE.has(ext)) return "image";
  if (ext === "tga") return "tga";
  if (MODEL.has(ext)) return "model";
  if (UNREAL.has(ext)) return "unreal";
  if (UNITY.has(ext)) return "unity";
  if (TOUCHDESIGNER.has(ext)) return "touchdesigner";
  return null;
}

export function hasTextSource(path: string): boolean {
  return TEXTUAL.has(extOf(path));
}

export const MIME: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  bmp: "image/bmp",
  ico: "image/x-icon",
  avif: "image/avif",
  svg: "image/svg+xml",
};

/** Resolves `rel` (as written inside a file) against the directory of `from`. */
export function resolvePath(from: string, rel: string): string {
  const parts = from.split("/").slice(0, -1);
  for (const seg of rel.replace(/\\/g, "/").split("/")) {
    if (seg === "" || seg === ".") continue;
    if (seg === "..") parts.pop();
    else parts.push(seg);
  }
  return parts.join("/");
}
