<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import * as THREE from "three";
  import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
  import { RoomEnvironment } from "three/examples/jsm/environments/RoomEnvironment.js";
  import { loadModel, type LoadedModel, type ReadFile } from "./loadModel";

  let { path, bytes, read }: { path: string; bytes: ArrayBuffer; read: ReadFile } = $props();

  let host: HTMLDivElement;
  let status = $state<"loading" | "ready" | "error">("loading");
  let error = $state("");
  let info = $state<{ meshes: number; triangles: number; vertices: number; size: string; animations: number } | null>(null);
  let missing = $state<string[]>([]);
  let wireframe = $state(false);
  let showGrid = $state(true);

  let renderer: THREE.WebGLRenderer | null = null;
  let scene: THREE.Scene;
  let camera: THREE.PerspectiveCamera;
  let controls: OrbitControls;
  let grid: THREE.GridHelper | null = null;
  let model: LoadedModel | null = null;
  let mixer: THREE.AnimationMixer | null = null;
  let resize: ResizeObserver | null = null;
  let frame = 0;
  let loadToken = 0;
  const clock = new THREE.Clock();

  onMount(() => {
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    } catch {
      status = "error";
      error = "3D preview needs WebGL, which is not available.";
      return;
    }
    renderer.setPixelRatio(window.devicePixelRatio);
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    renderer.toneMapping = THREE.ACESFilmicToneMapping;
    host.appendChild(renderer.domElement);

    scene = new THREE.Scene();
    const pmrem = new THREE.PMREMGenerator(renderer);
    scene.environment = pmrem.fromScene(new RoomEnvironment(), 0.04).texture;
    pmrem.dispose();
    scene.add(new THREE.HemisphereLight(0xffffff, 0x444455, 0.6));
    const sun = new THREE.DirectionalLight(0xffffff, 1.2);
    sun.position.set(3, 5, 4);
    scene.add(sun);

    camera = new THREE.PerspectiveCamera(45, 1, 0.01, 1000);
    controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;

    resize = new ResizeObserver(fitSize);
    resize.observe(host);
    fitSize();

    const loop = () => {
      frame = requestAnimationFrame(loop);
      mixer?.update(clock.getDelta());
      controls.update();
      renderer!.render(scene, camera);
    };
    loop();
  });

  onDestroy(() => {
    cancelAnimationFrame(frame);
    resize?.disconnect();
    clearModel();
    controls?.dispose();
    scene?.environment?.dispose();
    renderer?.dispose();
    renderer?.domElement.remove();
  });

  // Runs after the onMount above has created the renderer, and again whenever the file changes.
  $effect(() => {
    const p = path;
    const b = bytes;
    if (renderer) void show(p, b);
  });

  function fitSize() {
    if (!renderer) return;
    const w = Math.max(host.clientWidth, 1);
    const h = Math.max(host.clientHeight, 1);
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
  }

  function clearModel() {
    if (model) {
      scene?.remove(model.object);
      model.dispose();
      model = null;
    }
    mixer?.stopAllAction();
    mixer = null;
    if (grid) {
      scene?.remove(grid);
      grid.geometry.dispose();
      (grid.material as THREE.Material).dispose();
      grid = null;
    }
  }

  async function show(p: string, b: ArrayBuffer) {
    const token = ++loadToken;
    status = "loading";
    clearModel();
    let loaded: LoadedModel;
    try {
      loaded = await loadModel(p, b, read);
    } catch (e) {
      if (token !== loadToken) return;
      status = "error";
      error = `Could not load this model: ${e instanceof Error ? e.message : e}`;
      return;
    }
    if (token !== loadToken || !renderer) {
      loaded.dispose();
      return;
    }
    model = loaded;
    missing = loaded.missing;
    scene.add(loaded.object);
    if (loaded.animations.length) {
      mixer = new THREE.AnimationMixer(loaded.object);
      mixer.clipAction(loaded.animations[0]).play();
    }
    measure(loaded);
    frameModel();
    applyWireframe();
    status = "ready";
  }

  function measure(m: LoadedModel) {
    let meshes = 0,
      triangles = 0,
      vertices = 0;
    m.object.traverse((o) => {
      const g = (o as THREE.Mesh).geometry as THREE.BufferGeometry | undefined;
      if (!g?.attributes?.position) return;
      meshes++;
      const count = g.attributes.position.count;
      vertices += count;
      if ((o as THREE.Mesh).isMesh) triangles += (g.index ? g.index.count : count) / 3;
    });
    const box = new THREE.Box3().setFromObject(m.object);
    const s = box.getSize(new THREE.Vector3());
    const f = (n: number) => (n >= 100 ? n.toFixed(0) : n >= 1 ? n.toFixed(2) : n.toPrecision(2));
    info = {
      meshes,
      triangles: Math.round(triangles),
      vertices,
      size: `${f(s.x)} × ${f(s.y)} × ${f(s.z)}`,
      animations: m.animations.length,
    };
  }

  /** Points the camera at the whole model and puts a grid under it. */
  function frameModel() {
    if (!model) return;
    const box = new THREE.Box3().setFromObject(model.object);
    if (box.isEmpty()) return;
    const center = box.getCenter(new THREE.Vector3());
    const radius = Math.max(box.getBoundingSphere(new THREE.Sphere()).radius, 1e-3);
    const dist = radius / Math.sin(THREE.MathUtils.degToRad(camera.fov / 2));
    camera.near = dist / 1000;
    camera.far = dist * 100;
    camera.position.copy(center).add(new THREE.Vector3(0.6, 0.45, 1).normalize().multiplyScalar(dist * 1.05));
    camera.updateProjectionMatrix();
    controls.target.copy(center);
    controls.update();

    if (!grid) {
      grid = new THREE.GridHelper(radius * 4, 20, 0x888888, 0x555555);
      (grid.material as THREE.Material).transparent = true;
      (grid.material as THREE.Material).opacity = 0.35;
      grid.position.set(center.x, box.min.y, center.z);
      grid.visible = showGrid;
      scene.add(grid);
    }
  }

  function applyWireframe() {
    model?.object.traverse((o) => {
      const mat = (o as THREE.Mesh).material;
      for (const m of Array.isArray(mat) ? mat : mat ? [mat] : []) {
        if ("wireframe" in m) (m as THREE.MeshStandardMaterial).wireframe = wireframe;
      }
    });
  }

  function toggleWireframe() {
    wireframe = !wireframe;
    applyWireframe();
  }

  function toggleGrid() {
    showGrid = !showGrid;
    if (grid) grid.visible = showGrid;
  }
</script>

<div class="model-preview">
  <div class="bar dim small">
    {#if info}
      <span>{info.triangles.toLocaleString()} triangles</span>
      <span>· {info.vertices.toLocaleString()} vertices</span>
      <span>· {info.meshes} {info.meshes === 1 ? "mesh" : "meshes"}</span>
      <span title="Bounding box">· {info.size}</span>
      {#if info.animations}<span>· {info.animations} {info.animations === 1 ? "animation" : "animations"}</span>{/if}
    {/if}
    <span class="spacer"></span>
    <button class="ghost tiny" class:active={wireframe} onclick={toggleWireframe}>Wireframe</button>
    <button class="ghost tiny" class:active={showGrid} onclick={toggleGrid}>Grid</button>
    <button class="ghost tiny" onclick={frameModel} title="Reset the camera">Reset view</button>
  </div>
  {#if missing.length}
    <div class="note" title={missing.join("\n")}>
      {missing.length} referenced {missing.length === 1 ? "file was" : "files were"} not found, so some textures are missing.
    </div>
  {/if}
  <div class="stage" bind:this={host}>
    {#if status === "loading"}
      <div class="overlay dim">Loading model…</div>
    {:else if status === "error"}
      <div class="overlay dim">{error}</div>
    {/if}
  </div>
  <div class="hint dim">Drag to orbit · right-drag to pan · scroll to zoom</div>
</div>

<style>
  .model-preview {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 4px 12px;
    border-bottom: 1px solid var(--border);
    white-space: nowrap;
    overflow: hidden;
  }
  .small {
    font-size: 11px;
  }
  .spacer {
    flex: 1;
  }
  .active {
    color: var(--accent);
  }
  .note {
    padding: 6px 12px;
    font-size: 12px;
    color: var(--modified);
    border-bottom: 1px solid var(--border);
  }
  .stage {
    flex: 1;
    min-height: 0;
    position: relative;
    overflow: hidden;
    background: radial-gradient(circle at 50% 40%, var(--bg-2), var(--bg));
  }
  .stage :global(canvas) {
    display: block;
    width: 100%;
    height: 100%;
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    text-align: center;
  }
  .hint {
    font-size: 11px;
    padding: 4px 12px;
    border-top: 1px solid var(--border);
  }
</style>
