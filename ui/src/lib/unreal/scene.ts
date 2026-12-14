import * as THREE from "three";
import type { SceneActor, SceneCategory, SceneData, Vec3 } from "../api";

/** Display order, label, short marker letter and colour of each category. */
export const CATEGORIES: { id: SceneCategory; label: string; letter: string; color: string }[] = [
  { id: "geometry", label: "Geometry", letter: "M", color: "#6aa9ff" },
  { id: "character", label: "Characters", letter: "C", color: "#c792ea" },
  { id: "light", label: "Lights", letter: "L", color: "#ffd166" },
  { id: "camera", label: "Cameras", letter: "K", color: "#4dd0e1" },
  { id: "effect", label: "Effects", letter: "F", color: "#ff8a65" },
  { id: "audio", label: "Audio", letter: "A", color: "#81c784" },
  { id: "volume", label: "Volumes", letter: "V", color: "#4db6ac" },
  { id: "gameplay", label: "Gameplay", letter: "G", color: "#f06292" },
  { id: "environment", label: "Environment", letter: "E", color: "#90a4ae" },
  { id: "brush", label: "Brushes", letter: "B", color: "#bcaaa4" },
  { id: "group", label: "Groups", letter: "□", color: "#b0bec5" },
  { id: "other", label: "Other", letter: "?", color: "#9e9e9e" },
  { id: "internal", label: "Internal", letter: "·", color: "#757575" },
];
export const CATEGORY = Object.fromEntries(CATEGORIES.map((c) => [c.id, c])) as Record<
  SceneCategory,
  (typeof CATEGORIES)[number]
>;

/** `/Game/Props/SM_Chair.SM_Chair` → `SM_Chair`. */
export function assetName(path: string): string {
  return packageOf(path).split("/").pop() ?? path;
}

/**
 * `/Game/Props/SM_Chair.SM_Chair` → `/Game/Props/SM_Chair`; for Unity files the
 * path without its extension (`Assets/Props/Rock.fbx` → `Assets/Props/Rock`).
 * Only the last segment is cut, so folders may contain dots.
 */
export function packageOf(path: string): string {
  const slash = path.lastIndexOf("/");
  const dot = path.indexOf(".", slash + 1);
  return dot < 0 ? path : path.slice(0, dot);
}

export type AssetKind = "mesh" | "material" | "blueprint";
export interface UsedAsset {
  path: string;
  kind: AssetKind;
  /** Actors using it, by id. */
  users: string[];
  /** Why it could not be read, if it could not. */
  missing: string | null;
}

/** Every asset the level's actors use, grouped by what it is. */
export function usedAssets(data: SceneData): UsedAsset[] {
  const map = new Map<string, UsedAsset>();
  const add = (path: string, kind: AssetKind, actor: string) => {
    const key = `${kind}:${path}`;
    let a = map.get(key);
    if (!a) {
      a = { path, kind, users: [], missing: data.missing[path] ?? data.missing[packageOf(path)] ?? null };
      map.set(key, a);
    }
    if (!a.users.includes(actor)) a.users.push(actor);
  };
  for (const actor of data.scene?.actors ?? []) {
    if (actor.blueprint) add(actor.blueprint, "blueprint", actor.id);
    for (const c of actor.components) {
      if (c.mesh) add(c.mesh, "mesh", actor.id);
      for (const m of c.materials) if (m) add(m, "material", actor.id);
    }
  }
  return [...map.values()].sort((a, b) => assetName(a.path).localeCompare(assetName(b.path)));
}

/** Actor another actor is attached to (through its root component), if any. */
export function attachParents(actors: SceneActor[]): Map<string, string> {
  const owner = new Map<string, string>();
  for (const a of actors) for (const c of a.components) owner.set(c.id, a.id);
  const out = new Map<string, string>();
  for (const a of actors) {
    const root = a.components.find((c) => c.id === a.root);
    const parent = root?.parent ? owner.get(root.parent) : undefined;
    if (parent && parent !== a.id) out.set(a.id, parent);
  }
  return out;
}

// ---- Unreal → three.js coordinates
// Unreal is left-handed with Z up; three.js right-handed with Y up. Swapping
// Y and Z converts both at once.

export function toThree(v: Vec3): THREE.Vector3 {
  return new THREE.Vector3(v[0], v[2], v[1]);
}

/** Rotation of an `FRotator` (pitch, yaw, roll in degrees) in three.js space. */
export function rotatorToQuaternion([pitch, yaw, roll]: Vec3): THREE.Quaternion {
  const r = THREE.MathUtils.degToRad;
  const [sp, cp] = [Math.sin(r(pitch)), Math.cos(r(pitch))];
  const [sy, cy] = [Math.sin(r(yaw)), Math.cos(r(yaw))];
  const [sr, cr] = [Math.sin(r(roll)), Math.cos(r(roll))];
  // Rows of Unreal's FRotationMatrix: where the local X, Y, Z axes end up.
  const x: Vec3 = [cp * cy, cp * sy, sp];
  const y: Vec3 = [sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp];
  const z: Vec3 = [-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp];
  // three's local x, y, z are Unreal's X, Z, Y; each mapped into three space.
  const c0 = toThree(x);
  const c1 = toThree(z);
  const c2 = toThree(y);
  const m = new THREE.Matrix4().set(
    c0.x, c1.x, c2.x, 0,
    c0.y, c1.y, c2.y, 0,
    c0.z, c1.z, c2.z, 0,
    0, 0, 0, 1,
  );
  return new THREE.Quaternion().setFromRotationMatrix(m);
}

export function scaleToThree(s: Vec3): THREE.Vector3 {
  return new THREE.Vector3(s[0], s[2], s[1]);
}

/** Round marker texture with a letter, one per category. */
const markers = new Map<string, THREE.Texture>();
export function markerTexture(category: SceneCategory): THREE.Texture {
  let t = markers.get(category);
  if (t) return t;
  const { color, letter } = CATEGORY[category];
  const size = 64;
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = size;
  const g = canvas.getContext("2d")!;
  g.fillStyle = color;
  g.beginPath();
  g.arc(size / 2, size / 2, size / 2 - 3, 0, Math.PI * 2);
  g.fill();
  g.lineWidth = 3;
  g.strokeStyle = "rgba(0,0,0,0.45)";
  g.stroke();
  g.fillStyle = "#111";
  g.font = "bold 32px system-ui, sans-serif";
  g.textAlign = "center";
  g.textBaseline = "middle";
  g.fillText(letter, size / 2, size / 2 + 2);
  t = new THREE.CanvasTexture(canvas);
  t.colorSpace = THREE.SRGBColorSpace;
  markers.set(category, t);
  return t;
}

// ---- Proxy shapes

export type Primitive = "box" | "sphere" | "cylinder" | "capsule" | "cone" | "pyramid";

/** Unity's built-in meshes (named `Built-in/<Name>` by the backend). */
const UNITY_PRIMITIVES: Record<string, Primitive> = {
  Cube: "box",
  Sphere: "sphere",
  Cylinder: "cylinder",
  Capsule: "capsule",
  Plane: "box",
  Quad: "box",
};

/**
 * Engine and Starter Content meshes that are simple shapes, so they can be drawn
 * as the shape itself (fitted to the mesh bounds) instead of a box.
 */
export function primitiveFor(mesh: string): Primitive | null {
  if (mesh.startsWith("Built-in/")) return UNITY_PRIMITIVES[mesh.slice("Built-in/".length)] ?? null;
  const pkg = packageOf(mesh);
  if (!/^\/Engine\/(BasicShapes|EngineMeshes|MapTemplates)\//.test(pkg) && !/\/StarterContent\/Shapes\//.test(pkg)) {
    return null;
  }
  const name = (pkg.split("/").pop() ?? "").toLowerCase().replace(/^shape_/, "");
  if (/^(cube|plane|trim|sm_template_map_floor)$/.test(name)) return "box";
  if (name === "sphere") return "sphere";
  if (/^(cylinder|pipe)$/.test(name)) return "cylinder";
  if (name === "cone") return "cone";
  if (name === "quadpyramid") return "pyramid";
  return null;
}

/** Each shape filling the unit cube around the origin, Unreal's Z axis as three's Y. */
export function unitGeometry(p: Primitive): THREE.BufferGeometry {
  switch (p) {
    case "box":
      return new THREE.BoxGeometry(1, 1, 1);
    case "sphere":
      return new THREE.SphereGeometry(0.5, 32, 16);
    case "cylinder":
      return new THREE.CylinderGeometry(0.5, 0.5, 1, 32);
    case "capsule":
      // Twice as tall as wide, squashed into the unit cube: bounds of 1 × 2 × 1 make the caps round again.
      return new THREE.CapsuleGeometry(0.5, 1, 8, 24).scale(1, 0.5, 1);
    case "cone":
      return new THREE.ConeGeometry(0.5, 1, 32);
    case "pyramid":
      return new THREE.ConeGeometry(Math.SQRT1_2, 1, 4).rotateY(Math.PI / 4);
  }
}
