import * as THREE from "three";
import { FBXLoader } from "three/examples/jsm/loaders/FBXLoader.js";
import { api, type AssetSource, type SceneData, type Vec3 } from "../api";
import { extOf } from "../preview/kinds";
import { disposeObject, loadModel } from "../preview/loadModel";

/** At most this many models are loaded at the same time. */
const PARALLEL = 3;
/** 1×1 white PNG: textures are not needed to measure, and must not hit the network. */
const BLANK =
  "data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8/x8AAwMCAO+ip1sAAAAASUVORK5CYII=";

type Bounds = SceneData["bounds"][string];
type Import = NonNullable<SceneData["models"]>[string];

/** Reads another file of the same version as `source`. */
function reader(source: AssetSource): (path: string) => Promise<ArrayBuffer> {
  return source.kind === "commit"
    ? (p) => api.commitFileBytes(source.id, p)
    : (p) => api.workingFileBytes(p, source.source);
}

/**
 * Measures the models a Unity scene uses as meshes, since Unity stores no
 * bounds for them. Returns their bounds in the scene view's space (Unreal axes,
 * centimetres) and why the others could not be measured.
 */
export async function measureModels(
  source: AssetSource,
  imports: Record<string, Import>,
  paths: string[],
  cancelled: () => boolean,
): Promise<{ bounds: Record<string, Bounds>; missing: Record<string, string> }> {
  const read = reader(source);
  const bounds: Record<string, Bounds> = {};
  const missing: Record<string, string> = {};
  const queue = [...paths];
  const worker = async () => {
    for (let path = queue.shift(); path !== undefined && !cancelled(); path = queue.shift()) {
      try {
        bounds[path] = await measure(path, imports[path], read);
      } catch (e) {
        missing[path] = e instanceof Error ? e.message : String(e);
      }
    }
  };
  await Promise.all(Array.from({ length: PARALLEL }, worker));
  return { bounds, missing };
}

async function measure(path: string, imp: Import, read: (p: string) => Promise<ArrayBuffer>): Promise<Bounds> {
  const bytes = await read(path);
  if (new TextDecoder().decode(bytes.slice(0, 24)).startsWith("version https://git-lfs")) {
    throw new Error("stored in Git LFS and not downloaded");
  }
  let object: THREE.Object3D;
  let dispose: () => void;
  if (extOf(path) === "fbx") {
    const manager = new THREE.LoadingManager();
    manager.setURLModifier((url) => (/^(blob|data):/.test(url) ? url : BLANK));
    object = new FBXLoader(manager).parse(bytes, "");
    dispose = () => disposeObject(object);
  } else {
    const model = await loadModel(path, bytes, read);
    object = model.object;
    dispose = model.dispose;
  }
  try {
    object.updateMatrixWorld(true);
    const box = new THREE.Box3().setFromObject(object);
    if (box.isEmpty()) throw new Error("the model has no geometry");
    // File units to metres, as Unity's importer does: "Convert Units" uses the FBX unit (cm = 0.01).
    const unit = (object.userData.unitScaleFactor as number | undefined) ?? 1;
    const fileScale = imp.useFileScale && extOf(path) === "fbx" ? unit / 100 : 1;
    const metres = fileScale * (imp.globalScale || 1);
    const c = box.getCenter(new THREE.Vector3()).multiplyScalar(metres);
    const e = box.getSize(new THREE.Vector3()).multiplyScalar(metres / 2);
    // three.js (right-handed, Y up) → Unity (left-handed: X mirrored, as Unity imports it) → Unreal (X, Y, Z) = Unity (Z, X, Y), in cm.
    const unity: Vec3 = [-c.x, c.y, c.z];
    return {
      origin: [unity[2] * 100, unity[0] * 100, unity[1] * 100],
      extent: [e.z * 100, e.x * 100, e.y * 100],
    };
  } finally {
    dispose();
  }
}
