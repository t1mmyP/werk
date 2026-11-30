import * as THREE from "three";
import { GLTFLoader } from "three/examples/jsm/loaders/GLTFLoader.js";
import { OBJLoader } from "three/examples/jsm/loaders/OBJLoader.js";
import { MTLLoader } from "three/examples/jsm/loaders/MTLLoader.js";
import { FBXLoader } from "three/examples/jsm/loaders/FBXLoader.js";
import { STLLoader } from "three/examples/jsm/loaders/STLLoader.js";
import { PLYLoader } from "three/examples/jsm/loaders/PLYLoader.js";
import { ColladaLoader } from "three/examples/jsm/loaders/ColladaLoader.js";
import { ThreeMFLoader } from "three/examples/jsm/loaders/3MFLoader.js";
import { extOf, MIME, resolvePath } from "./kinds";

/** Reads another file of the same commit (for textures, .bin buffers, .mtl files). */
export type ReadFile = (path: string) => Promise<ArrayBuffer>;

export interface LoadedModel {
  object: THREE.Object3D;
  animations: THREE.AnimationClip[];
  /** Referenced files that could not be read (e.g. missing or not downloaded from LFS). */
  missing: string[];
  dispose: () => void;
}

/** 1×1 white PNG, used for textures that cannot be found so loaders don't hit the network. */
const BLANK =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=";

const MIME_EXTRA: Record<string, string> = { ...MIME, tga: "image/x-tga", bin: "application/octet-stream" };

/**
 * Serves referenced files of the commit through blob URLs. Loaders ask for URLs
 * built from relative references; these are matched by path, then by file name.
 */
class Resources {
  readonly manager = new THREE.LoadingManager();
  private byPath = new Map<string, string>();
  private byName = new Map<string, string>();
  private blobs: string[] = [];
  readonly missing: string[] = [];

  constructor(
    private base: string,
    private read: ReadFile,
  ) {
    this.manager.setURLModifier((url) => {
      if (/^(blob|data):/.test(url)) return url;
      const path = resolvePath(this.base, decode(url)).toLowerCase();
      return this.byPath.get(path) ?? this.byName.get(path.split("/").pop()!) ?? BLANK;
    });
  }

  /** Makes `ref` (relative to file `relativeTo`) available; returns its bytes, or null. */
  async add(ref: string, relativeTo = this.base): Promise<ArrayBuffer | null> {
    if (!ref || /^(blob|data|https?):/.test(ref)) return null;
    const path = resolvePath(relativeTo, decode(ref));
    try {
      const bytes = await this.read(path);
      const url = URL.createObjectURL(new Blob([bytes], { type: MIME_EXTRA[extOf(path)] ?? "" }));
      this.blobs.push(url);
      this.byPath.set(path.toLowerCase(), url);
      const name = path.split("/").pop()!.toLowerCase();
      if (!this.byName.has(name)) this.byName.set(name, url);
      return bytes;
    } catch {
      this.missing.push(path);
      return null;
    }
  }

  dispose() {
    for (const url of this.blobs) URL.revokeObjectURL(url);
    this.blobs = [];
  }
}

function decode(ref: string): string {
  try {
    return decodeURIComponent(ref);
  } catch {
    return ref;
  }
}

const text = (b: ArrayBuffer) => new TextDecoder().decode(b);

export async function loadModel(path: string, bytes: ArrayBuffer, read: ReadFile): Promise<LoadedModel> {
  const ext = extOf(path);
  const res = new Resources(path, read);
  let object: THREE.Object3D;
  let animations: THREE.AnimationClip[] = [];

  try {
    switch (ext) {
      case "glb":
      case "gltf": {
        if (ext === "gltf") {
          const json = JSON.parse(text(bytes));
          const refs = [
            ...(json.buffers ?? []).map((b: { uri?: string }) => b.uri),
            ...(json.images ?? []).map((i: { uri?: string }) => i.uri),
          ].filter((u): u is string => typeof u === "string");
          await Promise.all(refs.map((u) => res.add(u)));
        }
        const gltf = await new GLTFLoader(res.manager).parseAsync(bytes, "");
        object = gltf.scene;
        animations = gltf.animations;
        break;
      }
      case "obj": {
        const src = text(bytes);
        const loader = new OBJLoader(res.manager);
        const mtl = src.match(/^\s*mtllib\s+(.+?)\s*$/m)?.[1];
        if (mtl) {
          const mtlBytes = await res.add(mtl);
          if (mtlBytes) {
            const mtlSrc = text(mtlBytes);
            const mtlPath = resolvePath(path, mtl);
            const maps = [...mtlSrc.matchAll(/^\s*(?:map_\w+|bump|disp|decal|norm|refl)\s+(.+?)\s*$/gim)]
              // Options such as `-bm 1.0` come before the file name, which is last.
              .map((m) => m[1].split(/\s+/).pop()!);
            await Promise.all(maps.map((m) => res.add(m, mtlPath)));
            const materials = new MTLLoader(res.manager).parse(mtlSrc, "");
            materials.preload();
            loader.setMaterials(materials);
          }
        }
        object = loader.parse(src);
        break;
      }
      case "fbx": {
        // Textures are referenced by file name; try the names FBX files mention.
        const names = new Set<string>();
        const raw = new TextDecoder("latin1").decode(bytes);
        for (const m of raw.matchAll(/[\w\-. /\\:]+\.(?:png|jpe?g|tga|bmp|gif|webp)/gi)) {
          const ref = m[0].replace(/\\/g, "/").replace(/^.*?:\//, "/");
          names.add(ref.split("/").pop()!);
        }
        await Promise.all([...names].slice(0, 64).map((n) => res.add(n)));
        object = new FBXLoader(res.manager).parse(bytes, "");
        animations = object.animations ?? [];
        break;
      }
      case "stl": {
        object = meshFor(new STLLoader(res.manager).parse(bytes), false);
        break;
      }
      case "ply": {
        const geometry = new PLYLoader(res.manager).parse(bytes);
        // PLY files without faces are point clouds.
        object = meshFor(geometry, !geometry.index);
        break;
      }
      case "dae": {
        const collada = new ColladaLoader(res.manager).parse(text(bytes), "");
        if (!collada) throw new Error("not a valid COLLADA file");
        object = collada.scene;
        break;
      }
      case "3mf": {
        object = new ThreeMFLoader(res.manager).parse(bytes);
        break;
      }
      default:
        throw new Error(`.${ext} is not supported`);
    }
  } catch (e) {
    res.dispose();
    throw e;
  }

  return {
    object,
    animations,
    missing: res.missing,
    dispose: () => {
      disposeObject(object);
      res.dispose();
    },
  };
}

function meshFor(geometry: THREE.BufferGeometry, points: boolean): THREE.Object3D {
  const hasColor = !!geometry.attributes.color;
  if (points) {
    geometry.computeBoundingSphere();
    const size = (geometry.boundingSphere?.radius ?? 1) / 300;
    return new THREE.Points(geometry, new THREE.PointsMaterial({ size, vertexColors: hasColor, color: hasColor ? 0xffffff : 0xb8bcc6 }));
  }
  if (!geometry.attributes.normal) geometry.computeVertexNormals();
  return new THREE.Mesh(
    geometry,
    new THREE.MeshStandardMaterial({ color: hasColor ? 0xffffff : 0xb8bcc6, vertexColors: hasColor, roughness: 0.6 }),
  );
}

export function disposeObject(root: THREE.Object3D) {
  root.traverse((o) => {
    const mesh = o as THREE.Mesh;
    mesh.geometry?.dispose();
    const mats = Array.isArray(mesh.material) ? mesh.material : mesh.material ? [mesh.material] : [];
    for (const m of mats) {
      for (const v of Object.values(m)) if (v instanceof THREE.Texture) v.dispose();
      m.dispose();
    }
  });
}
