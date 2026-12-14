<script lang="ts">
  import { onDestroy, onMount } from "svelte";
  import * as THREE from "three";
  import { OrbitControls } from "three/examples/jsm/controls/OrbitControls.js";
  import { api, type AssetSource, type SceneActor, type SceneCategory, type SceneData, type Vec3 } from "../api";
  import Icon from "../Icon.svelte";
  import { measureModels } from "./modelBounds";
  import {
    assetName,
    attachParents,
    CATEGORIES,
    CATEGORY,
    markerTexture,
    packageOf,
    primitiveFor,
    rotatorToQuaternion,
    scaleToThree,
    toThree,
    unitGeometry,
    usedAssets,
    type AssetKind,
    type Primitive,
    type UsedAsset,
  } from "./scene";

  // A level (.umap) or Unity scene/prefab as an outliner-like list of its
  // objects and a 3D view. Geometry is not drawn: simple engine shapes are drawn
  // as that shape, other meshes as their bounds (stored in the mesh asset, or
  // for Unity models measured here), point-like actors (lights, cameras, …) as
  // markers. Editor thumbnails (Unreal only) show what a mesh looks like.
  let {
    source,
    reloadKey,
    engine = "unreal",
  }: { source: AssetSource; reloadKey?: unknown; engine?: "unreal" | "unity" } = $props();
  const unity = $derived(engine === "unity");

  let data = $state<SceneData | null>(null);
  let error = $state<string | null>(null);
  let tab = $state<"objects" | "assets">("objects");
  let query = $state("");
  let hiddenCategories = $state(new Set<SceneCategory>(["internal"]));
  let collapsed = $state(new Set<string>());
  let selected = $state<string | null>(null);
  /** Selected asset (`kind:path`): its users are highlighted. */
  let selectedAsset = $state<string | null>(null);
  let showGrid = $state(true);
  /** Proxies draws known shapes solid; boxes draws every mesh as its bounds. */
  let view = $state<"proxies" | "boxes">("proxies");
  /** Object under the pointer in the 3D view, for the tooltip. */
  let hover = $state<{ id: string; x: number; y: number } | null>(null);

  $effect(() => {
    const src = source;
    void reloadKey;
    error = null;
    let stale = false;
    (engine === "unity" ? api.unityScene(src) : api.unrealScene(src))
      .then(async (d) => {
        if (stale) return;
        data = d;
        if (selected && !d.scene?.actors.some((a) => a.id === selected)) selected = null;
        // Unity keeps no bounds for models: load them here and measure.
        const models = Object.keys(d.models ?? {}).filter((p) => !d.bounds[p]);
        if (!models.length) return;
        const measured = await measureModels(src, d.models!, models, () => stale);
        if (stale) return;
        data = {
          ...d,
          bounds: { ...d.bounds, ...measured.bounds },
          missing: { ...d.missing, ...measured.missing },
        };
      })
      .catch((e) => !stale && (error = String(e)));
    return () => (stale = true);
  });

  const actors = $derived(data?.scene?.actors ?? []);
  const byId = $derived(new Map(actors.map((a) => [a.id, a])));
  const parents = $derived(attachParents(actors));
  const assets = $derived(data ? usedAssets(data) : []);
  const missingCount = $derived(Object.keys(data?.missing ?? {}).length);
  const counts = $derived(
    actors.reduce((m, a) => m.set(a.category, (m.get(a.category) ?? 0) + 1), new Map<SceneCategory, number>()),
  );
  const presentCategories = $derived(CATEGORIES.filter((c) => counts.has(c.id)));
  const shownCount = $derived(actors.filter((a) => !hiddenCategories.has(a.category)).length);

  const highlighted = $derived.by(() => {
    const asset = assets.find((a) => `${a.kind}:${a.path}` === selectedAsset);
    return new Set(asset?.users ?? []);
  });

  function matches(a: SceneActor, q: string): boolean {
    return a.name.toLowerCase().includes(q) || a.class.toLowerCase().includes(q);
  }

  // ---- Outliner tree: folders, then actors; attached actors below their parent.

  type TreeNode =
    | { kind: "folder"; key: string; name: string; children: TreeNode[]; count: number }
    | { kind: "actor"; actor: SceneActor; children: TreeNode[] };

  const tree = $derived.by((): TreeNode[] => {
    const visible = actors.filter((a) => !hiddenCategories.has(a.category));
    const q = query.trim().toLowerCase();
    if (q) return visible.filter((a) => matches(a, q)).map((actor) => ({ kind: "actor", actor, children: [] }));

    const nodes = new Map<string, TreeNode & { kind: "actor" }>();
    for (const actor of visible) nodes.set(actor.id, { kind: "actor", actor, children: [] });
    const root: TreeNode[] = [];
    const folders = new Map<string, TreeNode & { kind: "folder" }>();
    const folder = (path: string): TreeNode[] => {
      let list = root;
      let key = "";
      for (const part of path.split("/").filter(Boolean)) {
        key = key ? `${key}/${part}` : part;
        let f = folders.get(key);
        if (!f) {
          f = { kind: "folder", key, name: part, children: [], count: 0 };
          folders.set(key, f);
          list.push(f);
        }
        list = f.children;
      }
      return list;
    };
    for (const node of nodes.values()) {
      const parent = parents.get(node.actor.id);
      const parentNode = parent ? nodes.get(parent) : undefined;
      if (parentNode) parentNode.children.push(node);
      else (node.actor.folder ? folder(node.actor.folder) : root).push(node);
    }
    const finish = (list: TreeNode[]): number => {
      list.sort((a, b) => (a.kind === b.kind ? 0 : a.kind === "folder" ? -1 : 1));
      let n = 0;
      for (const node of list) {
        const inner = finish(node.children);
        if (node.kind === "folder") node.count = inner;
        n += node.kind === "folder" ? inner : 1 + inner;
      }
      return n;
    };
    finish(root);
    return root;
  });

  function toggleCategory(id: SceneCategory, solo: boolean) {
    const next = new Set(hiddenCategories);
    if (solo) {
      const alone = presentCategories.every((c) => c.id === id || next.has(c.id)) && !next.has(id);
      for (const c of presentCategories) {
        if (alone || c.id === id) next.delete(c.id);
        else next.add(c.id);
      }
    } else if (next.has(id)) next.delete(id);
    else next.add(id);
    hiddenCategories = next;
  }

  function toggleFolder(key: string) {
    const next = new Set(collapsed);
    if (next.has(key)) next.delete(key);
    else next.add(key);
    collapsed = next;
  }

  function select(id: string | null, scroll = false) {
    selected = id;
    if (id && scroll) {
      requestAnimationFrame(() =>
        listEl?.querySelector(`[data-actor="${CSS.escape(id)}"]`)?.scrollIntoView({ block: "nearest" }),
      );
    }
  }

  const selectedActor = $derived(selected ? (byId.get(selected) ?? null) : null);
  const selectedRoot = $derived(selectedActor?.components.find((c) => c.id === selectedActor.root) ?? null);
  const selectedAssets = $derived(selectedActor ? assets.filter((a) => a.users.includes(selectedActor.id)) : []);

  const KIND_LABEL = $derived<Record<AssetKind, string>>({
    mesh: "Meshes",
    material: "Materials",
    blueprint: unity ? "Prefabs" : "Blueprints",
  });
  const assetGroups = $derived(
    (["mesh", "material", "blueprint"] as AssetKind[])
      .map((kind) => ({ kind, items: assets.filter((a) => a.kind === kind) }))
      .filter((g) => g.items.length),
  );

  /** Thumbnail of an asset (mesh or Blueprint), if the asset has one. */
  function thumbOf(a: UsedAsset): string | null {
    return data?.thumbnails[a.path] ?? null;
  }

  /** Thumbnail that best shows an actor: its first mesh, else its Blueprint. */
  function actorThumb(a: SceneActor): string | null {
    for (const c of a.components) if (c.mesh && data?.thumbnails[c.mesh]) return data.thumbnails[c.mesh];
    return a.blueprint ? (data?.thumbnails[a.blueprint] ?? null) : null;
  }

  const hoverActor = $derived(hover ? (byId.get(hover.id) ?? null) : null);

  function fmt(v: Vec3): string {
    return v.map((n) => (Math.abs(n) < 1e-4 ? 0 : Math.round(n * 100) / 100).toLocaleString()).join(", ");
  }

  // ---- 3D view

  let host: HTMLDivElement;
  let listEl = $state<HTMLDivElement | null>(null);
  let renderer: THREE.WebGLRenderer | null = null;
  let scene: THREE.Scene;
  let camera: THREE.PerspectiveCamera;
  let controls: OrbitControls;
  let world: THREE.Group | null = null;
  let grid: THREE.GridHelper | null = null;
  let resize: ResizeObserver | null = null;
  let frame = 0;
  let glError = $state<string | null>(null);

  /** Drawn objects of each actor, to show, hide and highlight them. */
  let visuals = new Map<string, THREE.Object3D[]>();
  const unitBox = new THREE.BoxGeometry(1, 1, 1);
  const unitEdges = new THREE.EdgesGeometry(unitBox);
  const disposables: { dispose(): void }[] = [];
  /** Shared geometry and outline of each proxy shape. */
  const primitives = new Map<Primitive, { geometry: THREE.BufferGeometry; edges: THREE.EdgesGeometry }>();
  function primitive(p: Primitive) {
    let g = primitives.get(p);
    if (!g) {
      const geometry = unitGeometry(p);
      g = { geometry, edges: new THREE.EdgesGeometry(geometry, 25) };
      primitives.set(p, g);
    }
    return g;
  }
  let sun: THREE.DirectionalLight;

  type Look = "normal" | "selected" | "highlighted" | "missing";
  const lineMaterials = new Map<string, THREE.LineBasicMaterial>();
  const fillMaterials = new Map<string, THREE.MeshBasicMaterial>();
  function lineMaterial(category: SceneCategory, look: Look) {
    const key = `${category}:${look}`;
    let m = lineMaterials.get(key);
    if (!m) {
      const color = look === "selected" ? "#ffffff" : look === "missing" ? "#8a8a8a" : CATEGORY[category].color;
      m = new THREE.LineBasicMaterial({
        color,
        transparent: true,
        opacity: look === "normal" ? 0.85 : 1,
      });
      lineMaterials.set(key, m);
    }
    return m;
  }
  const solidMaterials = new Map<Look, THREE.MeshStandardMaterial>();
  function solidMaterial(look: Look) {
    let m = solidMaterials.get(look);
    if (!m) {
      m = new THREE.MeshStandardMaterial({
        color: "#a9adb3",
        roughness: 0.85,
        metalness: 0,
        emissive: look === "selected" ? "#5a6a80" : look === "highlighted" ? "#5c4a14" : "#000000",
        polygonOffset: true,
        polygonOffsetFactor: 1,
        polygonOffsetUnits: 1,
      });
      solidMaterials.set(look, m);
    }
    return m;
  }
  const proxyEdge = new THREE.LineBasicMaterial({ color: "#000000", transparent: true, opacity: 0.28 });

  function fillMaterial(category: SceneCategory, look: Look) {
    const key = `${category}:${look}`;
    let m = fillMaterials.get(key);
    if (!m) {
      m = new THREE.MeshBasicMaterial({
        color: look === "selected" ? "#ffffff" : CATEGORY[category].color,
        transparent: true,
        opacity: look === "selected" ? 0.22 : look === "highlighted" ? 0.18 : 0.06,
        depthWrite: false,
        side: THREE.DoubleSide,
      });
      fillMaterials.set(key, m);
    }
    return m;
  }

  onMount(() => {
    try {
      renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true, logarithmicDepthBuffer: true });
    } catch {
      glError = "The 3D view needs WebGL, which is not available.";
      return;
    }
    renderer.setPixelRatio(window.devicePixelRatio);
    renderer.outputColorSpace = THREE.SRGBColorSpace;
    host.appendChild(renderer.domElement);
    scene = new THREE.Scene();
    scene.add(new THREE.HemisphereLight(0xffffff, 0x3a3d45, 1.0));
    sun = new THREE.DirectionalLight(0xffffff, 1.2);
    sun.position.set(-0.4, 1, 0.3);
    scene.add(sun, sun.target);
    camera = new THREE.PerspectiveCamera(50, 1, 1, 1e6);
    controls = new OrbitControls(camera, renderer.domElement);
    controls.enableDamping = true;
    resize = new ResizeObserver(fitSize);
    resize.observe(host);
    fitSize();
    renderer.domElement.addEventListener("pointerdown", onPointerDown);
    renderer.domElement.addEventListener("pointerup", onPointerUp);
    renderer.domElement.addEventListener("dblclick", onDoubleClick);
    renderer.domElement.addEventListener("pointermove", onPointerMove);
    renderer.domElement.addEventListener("pointerleave", () => (hover = null));
    const loop = () => {
      frame = requestAnimationFrame(loop);
      controls.update();
      renderer!.render(scene, camera);
    };
    loop();
  });

  onDestroy(() => {
    cancelAnimationFrame(frame);
    resize?.disconnect();
    clearWorld();
    controls?.dispose();
    unitBox.dispose();
    unitEdges.dispose();
    for (const g of primitives.values()) {
      g.geometry.dispose();
      g.edges.dispose();
    }
    proxyEdge.dispose();
    for (const m of [...lineMaterials.values(), ...fillMaterials.values(), ...solidMaterials.values()]) m.dispose();
    renderer?.dispose();
    renderer?.domElement.remove();
  });

  // Rebuild when new data arrives (after onMount created the renderer).
  let builtFor: { data: SceneData; view: string } | null = null;
  $effect(() => {
    const d = data;
    const v = view;
    if (!d || !renderer || (builtFor?.data === d && builtFor.view === v)) return;
    const first = !builtFor;
    builtFor = { data: d, view: v };
    build(d);
    if (first) frameAll();
  });

  // Visibility and highlight follow the list state.
  $effect(() => {
    void hiddenCategories;
    void selected;
    void highlighted;
    void data;
    applyLooks();
  });

  $effect(() => {
    if (grid) grid.visible = showGrid;
  });

  function fitSize() {
    if (!renderer) return;
    const w = Math.max(host.clientWidth, 1);
    const h = Math.max(host.clientHeight, 1);
    renderer.setSize(w, h, false);
    camera.aspect = w / h;
    camera.updateProjectionMatrix();
  }

  function clearWorld() {
    if (world) scene?.remove(world);
    world = null;
    if (grid) {
      scene?.remove(grid);
      grid.geometry.dispose();
      (grid.material as THREE.Material).dispose();
      grid = null;
    }
    for (const d of disposables.splice(0)) d.dispose();
    visuals = new Map();
  }

  function build(d: SceneData) {
    clearWorld();
    world = new THREE.Group();
    scene.add(world);
    const list = d.scene?.actors ?? [];

    // Component hierarchy with the transforms relative to their parents.
    const nodes = new Map<string, THREE.Object3D>();
    for (const a of list) {
      for (const c of a.components) {
        const node = new THREE.Object3D();
        node.position.copy(toThree(c.location));
        node.quaternion.copy(rotatorToQuaternion(c.rotation));
        node.scale.copy(scaleToThree(c.scale));
        nodes.set(c.id, node);
      }
    }
    for (const a of list) {
      for (const c of a.components) {
        const node = nodes.get(c.id)!;
        const parent = c.parent ? nodes.get(c.parent) : undefined;
        (parent && parent !== node ? parent : world).add(node);
      }
    }
    world.updateMatrixWorld(true);

    for (const a of list) {
      const drawn: THREE.Object3D[] = [];
      const boxesWanted = a.category !== "environment" && a.category !== "internal";
      for (const c of a.components) {
        if (!boxesWanted || !c.visible || c.class === "ArrowComponent" || c.class === "BillboardComponent") continue;
        const node = nodes.get(c.id)!;
        if (c.mesh) {
          const b = d.bounds[c.mesh];
          const missing = !b;
          const origin: Vec3 = b?.origin ?? [0, 0, 0];
          const extent: Vec3 = b?.extent ?? [50, 50, 50];
          const shape = view === "proxies" && b ? primitiveFor(c.mesh) : null;
          drawn.push(...(shape ? addPrimitive(node, a, shape, origin, extent) : addBox(node, a, origin, extent, missing)));
        } else if (c.shape) {
          drawn.push(...addShape(node, a, c.shape));
        }
      }
      // Lights and cameras point somewhere: show it.
      const root = a.root ? nodes.get(a.root) : undefined;
      if (root && (a.category === "light" || a.category === "camera")) {
        const rootClass = a.components.find((c) => c.id === a.root)?.class ?? "";
        if (a.category === "camera" || /Directional|Spot|Rect/.test(rootClass)) {
          const pos = new THREE.Vector3();
          const quat = new THREE.Quaternion();
          root.matrixWorld.decompose(pos, quat, new THREE.Vector3());
          const dir = new THREE.Vector3(1, 0, 0).applyQuaternion(quat);
          const arrow = new THREE.ArrowHelper(dir, pos, 120, CATEGORY[a.category].color, 30, 15);
          arrow.userData = { actor: a.id, role: "arrow" };
          world.add(arrow);
          disposables.push({ dispose: () => arrow.dispose() });
          drawn.push(arrow);
        }
      }
      // Anything without a box gets a marker at its position.
      if (!drawn.some((o) => o.userData.role === "fill") && root) {
        const material = new THREE.SpriteMaterial({
          map: markerTexture(a.category),
          sizeAttenuation: false,
          depthTest: false,
          transparent: true,
        });
        disposables.push(material);
        const sprite = new THREE.Sprite(material);
        sprite.position.setFromMatrixPosition(root.matrixWorld);
        sprite.scale.set(0.035, 0.035, 1);
        sprite.renderOrder = 10;
        sprite.userData = { actor: a.id, role: "marker", volume: 0 };
        world.add(sprite);
        drawn.push(sprite);
      }
      visuals.set(a.id, drawn);
    }
    aimSun(list, nodes);
    applyLooks();
  }

  /** Lights the proxies from the level's own directional light, if it has one. */
  function aimSun(list: SceneActor[], nodes: Map<string, THREE.Object3D>) {
    const light = list.find((a) =>
      a.components.some(
        (c) => c.id === a.root && (c.class === "DirectionalLightComponent" || c.class === "Light (Directional)"),
      ),
    );
    const root = light?.root ? nodes.get(light.root) : undefined;
    if (!root) {
      sun.position.set(-0.4, 1, 0.3);
      return;
    }
    const quat = new THREE.Quaternion();
    root.matrixWorld.decompose(new THREE.Vector3(), quat, new THREE.Vector3());
    // The light shines along its forward axis; three's light shines from its position to the origin.
    const dir = new THREE.Vector3(1, 0, 0).applyQuaternion(quat);
    if (dir.y > -0.05) dir.y = -0.05; // a light from below would leave everything dark
    sun.position.copy(dir.normalize().negate());
  }

  function addPrimitive(node: THREE.Object3D, a: SceneActor, shape: Primitive, origin: Vec3, extent: Vec3) {
    const { geometry, edges } = primitive(shape);
    const group = new THREE.Group();
    group.position.copy(toThree(origin));
    group.scale.copy(scaleToThree([extent[0] * 2, extent[1] * 2, extent[2] * 2]).max(new THREE.Vector3(1, 1, 1)));
    const solid = new THREE.Mesh(geometry, solidMaterial("normal"));
    solid.userData = { actor: a.id, role: "fill", solid: true, volume: 0 };
    const lines = new THREE.LineSegments(edges, proxyEdge);
    lines.userData = { actor: a.id, role: "line", proxy: true };
    group.add(solid, lines);
    node.add(group);
    group.updateMatrixWorld(true);
    const size = new THREE.Box3().setFromObject(solid).getSize(new THREE.Vector3());
    solid.userData.volume = size.x * size.y * size.z;
    return [solid, lines];
  }

  function addBox(node: THREE.Object3D, a: SceneActor, origin: Vec3, extent: Vec3, missing: boolean) {
    const group = new THREE.Group();
    group.position.copy(toThree(origin));
    group.scale.copy(scaleToThree([extent[0] * 2, extent[1] * 2, extent[2] * 2]).max(new THREE.Vector3(1, 1, 1)));
    const lines = new THREE.LineSegments(unitEdges, lineMaterial(a.category, missing ? "missing" : "normal"));
    lines.userData = { actor: a.id, role: "line", missing };
    const fill = new THREE.Mesh(unitBox, fillMaterial(a.category, "normal"));
    fill.userData = { actor: a.id, role: "fill", missing, volume: 0 };
    group.add(lines, fill);
    node.add(group);
    group.updateMatrixWorld(true);
    const size = new THREE.Box3().setFromObject(fill).getSize(new THREE.Vector3());
    fill.userData.volume = size.x * size.y * size.z;
    return [lines, fill];
  }

  function addShape(node: THREE.Object3D, a: SceneActor, shape: NonNullable<SceneActor["components"][number]["shape"]>) {
    if (shape.kind === "box") return addBox(node, a, [0, 0, 0], shape.extent, false);
    const geometry =
      shape.kind === "sphere"
        ? new THREE.SphereGeometry(shape.radius, 16, 10)
        : new THREE.CapsuleGeometry(shape.radius, Math.max(shape.halfHeight * 2 - shape.radius * 2, 0), 4, 12);
    const wire = new THREE.WireframeGeometry(geometry);
    disposables.push(geometry, wire);
    const lines = new THREE.LineSegments(wire, lineMaterial(a.category, "normal"));
    lines.userData = { actor: a.id, role: "line", missing: false };
    const fill = new THREE.Mesh(geometry, fillMaterial(a.category, "normal"));
    const r = shape.radius;
    fill.userData = {
      actor: a.id,
      role: "fill",
      missing: false,
      volume: shape.kind === "sphere" ? r ** 3 * 4 : r * r * shape.halfHeight * 4,
    };
    node.add(lines, fill);
    return [lines, fill];
  }

  function applyLooks() {
    for (const [id, objects] of visuals) {
      const a = byId.get(id);
      if (!a) continue;
      const visible = !hiddenCategories.has(a.category);
      const look: Look = id === selected ? "selected" : highlighted.has(id) ? "highlighted" : "normal";
      for (const o of objects) {
        o.visible = visible;
        if (o.userData.role === "line") {
          (o as THREE.LineSegments).material =
            o.userData.proxy && look === "normal"
              ? proxyEdge
              : lineMaterial(a.category, look === "normal" && o.userData.missing ? "missing" : look);
        } else if (o.userData.role === "fill") {
          (o as THREE.Mesh).material = o.userData.solid ? solidMaterial(look) : fillMaterial(a.category, look);
        } else if (o.userData.role === "marker") {
          o.scale.setScalar(look === "normal" ? 0.035 : 0.05);
        }
      }
    }
  }

  /** Box around the given actors' drawn objects (all framing-relevant ones by default). */
  function boundsOf(ids: string[]): THREE.Box3 {
    const box = new THREE.Box3();
    for (const id of ids) {
      for (const o of visuals.get(id) ?? []) {
        if (o.userData.role === "fill") box.expandByObject(o);
        else if (o.userData.role === "marker") box.expandByPoint(o.position);
      }
    }
    return box;
  }

  function frameBox(box: THREE.Box3, minRadius = 100) {
    if (box.isEmpty()) return;
    const center = box.getCenter(new THREE.Vector3());
    const radius = Math.max(box.getBoundingSphere(new THREE.Sphere()).radius, minRadius);
    const dist = radius / Math.sin(THREE.MathUtils.degToRad(camera.fov / 2));
    camera.near = Math.max(dist / 2000, 0.1);
    camera.far = dist * 200;
    camera.position.copy(center).add(new THREE.Vector3(-0.7, 0.55, 0.8).normalize().multiplyScalar(dist * 1.05));
    camera.updateProjectionMatrix();
    controls.target.copy(center);
    controls.update();
  }

  function frameAll() {
    const ids = actors
      .filter((a) => a.inBounds && !hiddenCategories.has(a.category) && a.category !== "environment")
      .map((a) => a.id);
    const box = boundsOf(ids);
    frameBox(box);
    if (!grid && !box.isEmpty()) {
      const size = box.getSize(new THREE.Vector3());
      const span = Math.max(size.x, size.z, 1000) * 2;
      const step = 10 ** Math.ceil(Math.log10(span / 40));
      const divisions = Math.max(Math.round(span / step), 1);
      grid = new THREE.GridHelper(divisions * step, divisions, 0x777777, 0x444444);
      (grid.material as THREE.Material).transparent = true;
      (grid.material as THREE.Material).opacity = 0.35;
      const c = box.getCenter(new THREE.Vector3());
      grid.position.set(Math.round(c.x / step) * step, 0, Math.round(c.z / step) * step);
      grid.visible = showGrid;
      scene.add(grid);
    }
  }

  function focus(id: string) {
    frameBox(boundsOf([id]), 150);
  }

  // Click (without dragging) picks the smallest box or marker under the pointer.
  let down: { x: number; y: number } | null = null;
  function onPointerDown(e: PointerEvent) {
    down = { x: e.clientX, y: e.clientY };
  }
  function onPointerUp(e: PointerEvent) {
    if (!down || e.button !== 0 || Math.hypot(e.clientX - down.x, e.clientY - down.y) > 4) return;
    down = null;
    select(pick(e), true);
  }
  let hoverFrame = 0;
  function onPointerMove(e: PointerEvent) {
    if (e.buttons) {
      hover = null;
      return;
    }
    cancelAnimationFrame(hoverFrame);
    hoverFrame = requestAnimationFrame(() => {
      const id = pick(e);
      const rect = host.getBoundingClientRect();
      hover = id ? { id, x: e.clientX - rect.left, y: e.clientY - rect.top } : null;
    });
  }
  function onDoubleClick(e: MouseEvent) {
    const id = pick(e);
    if (id) focus(id);
  }

  function pick(e: MouseEvent): string | null {
    if (!renderer || !world) return null;
    const rect = renderer.domElement.getBoundingClientRect();
    const pointer = new THREE.Vector2(
      ((e.clientX - rect.left) / rect.width) * 2 - 1,
      -((e.clientY - rect.top) / rect.height) * 2 + 1,
    );
    const ray = new THREE.Raycaster();
    ray.setFromCamera(pointer, camera);
    const targets: THREE.Object3D[] = [];
    for (const objects of visuals.values()) {
      for (const o of objects) if (o.visible && (o.userData.role === "fill" || o.userData.role === "marker")) targets.push(o);
    }
    const hits = ray.intersectObjects(targets, false);
    if (!hits.length) return null;
    hits.sort((a, b) => a.object.userData.volume - b.object.userData.volume);
    return hits[0].object.userData.actor as string;
  }

  function selectAsset(a: UsedAsset) {
    const key = `${a.kind}:${a.path}`;
    selectedAsset = selectedAsset === key ? null : key;
  }
</script>

<div class="scene-view">
  {#if error || data?.error}
    <div class="failed dim">{error ?? data?.error}</div>
  {/if}
    <div class="side">
      <div class="tabs">
        <button class="ghost tiny" class:active={tab === "objects"} onclick={() => (tab = "objects")}>
          Objects<span class="count">{shownCount}</span>
        </button>
        <button class="ghost tiny" class:active={tab === "assets"} onclick={() => (tab = "assets")}>
          Assets<span class="count">{assets.length}</span>
        </button>
      </div>

      {#if tab === "objects"}
        <div class="filters">
          <label class="search">
            <Icon name="search" size={13} />
            <input bind:value={query} placeholder="Filter objects" spellcheck="false" />
          </label>
          <div class="chips" title="Click to show or hide, Alt-click to show only this category">
            {#each presentCategories as c (c.id)}
              <button
                class="chip"
                class:off={hiddenCategories.has(c.id)}
                onclick={(e) => toggleCategory(c.id, e.altKey)}
              >
                <span class="dot" style="background: {c.color}"></span>{c.label}<span class="count">{counts.get(c.id)}</span>
              </button>
            {/each}
          </div>
        </div>
        <div class="list" bind:this={listEl}>
          {#if !data}
            <div class="empty dim">{unity ? "Reading scene…" : "Reading level…"}</div>
          {:else if !tree.length}
            <div class="empty dim">No objects match.</div>
          {:else}
            {@render nodes(tree, 0)}
          {/if}
        </div>
      {:else}
        <div class="list">
          {#each assetGroups as g (g.kind)}
            <h4>{KIND_LABEL[g.kind]} <span class="count">{g.items.length}</span></h4>
            {#each g.items as a (a.kind + a.path)}
              {@const key = `${a.kind}:${a.path}`}
              <button class="row asset" class:active={selectedAsset === key} title={a.path} onclick={() => selectAsset(a)}>
                {@render thumb(thumbOf(a), 26)}
                <span class="name">{assetName(a.path)}</span>
                {#if a.missing}<span class="warn" title="Not read: {a.missing}"><Icon name="alert" size={12} /></span>{/if}
                <span class="dim small path">{packageOf(a.path).split("/").slice(0, -1).join("/")}</span>
                <span class="uses dim">×{a.users.length}</span>
              </button>
              {#if selectedAsset === key}
                <div class="users">
                  {#each a.users as id (id)}
                    {@const u = byId.get(id)}
                    {#if u}
                      <button class="row" class:active={selected === id} onclick={() => select(id)} ondblclick={() => focus(id)}>
                        {@render badge(u.category)}<span class="name">{u.name}</span>
                      </button>
                    {/if}
                  {/each}
                </div>
              {/if}
            {/each}
          {:else}
            <div class="empty dim">
              {data ? `The ${unity ? "scene" : "level"} uses no assets.` : unity ? "Reading scene…" : "Reading level…"}
            </div>
          {/each}
        </div>
      {/if}

      {#if selectedActor}
        <div class="details">
          <div class="d-head">
            {@render badge(selectedActor.category)}
            <strong class="name">{selectedActor.name}</strong>
            <button class="ghost tiny" onclick={() => focus(selectedActor.id)}>Focus</button>
            <button class="ghost tiny" aria-label="Close" onclick={() => select(null)}><Icon name="x" size={11} /></button>
          </div>
          {#if actorThumb(selectedActor)}
            <img class="d-thumb" src={actorThumb(selectedActor)} alt="Thumbnail of {selectedActor.name}" />
          {/if}
          <dl>
            <dt>Type</dt>
            <dd>{CATEGORY[selectedActor.category].label} · <span class="mono">{selectedActor.class}</span></dd>
            {#if selectedActor.blueprint}<dt>{unity ? "Prefab" : "Blueprint"}</dt><dd class="mono" title={selectedActor.blueprint}>{assetName(selectedActor.blueprint)}</dd>{/if}
            {#if selectedActor.folder}<dt>Folder</dt><dd>{selectedActor.folder}</dd>{/if}
            {#if parents.get(selectedActor.id)}
              {@const p = byId.get(parents.get(selectedActor.id)!)}
              <dt>Attached to</dt>
              <dd><button class="link" onclick={() => p && select(p.id, true)}>{p?.name}</button></dd>
            {/if}
            {#if selectedRoot && data?.local?.[selectedRoot.id]}
              {@const t = data.local[selectedRoot.id]}
              <dt>Position</dt><dd class="mono">{fmt(t.position)}</dd>
              <dt>Rotation</dt><dd class="mono">{fmt(t.rotation)}</dd>
              <dt>Scale</dt><dd class="mono">{fmt(t.scale)}</dd>
            {:else if selectedRoot}
              <dt>Location</dt><dd class="mono">{fmt(selectedRoot.location)}</dd>
              <dt>Rotation</dt><dd class="mono">{fmt(selectedRoot.rotation)}</dd>
              <dt>Scale</dt><dd class="mono">{fmt(selectedRoot.scale)}</dd>
            {/if}
            {#if selectedActor.hidden}<dt>Hidden</dt><dd>{unity ? "inactive" : "in game"}</dd>{/if}
          </dl>
          {#if selectedAssets.length}
            <h4>Uses</h4>
            {#each selectedAssets as a (a.kind + a.path)}
              <button class="row asset" title={a.path} onclick={() => ((tab = "assets"), selectAsset(a))}>
                {@render thumb(thumbOf(a), 20)}
                <span class="dim small kind">{a.kind}</span>
                <span class="name">{assetName(a.path)}</span>
                {#if a.missing}<span class="warn" title="Not read: {a.missing}"><Icon name="alert" size={12} /></span>{/if}
              </button>
            {/each}
          {/if}
          <h4>Components <span class="count">{selectedActor.components.length}</span></h4>
          <ul>
            {#each selectedActor.components as c (c.id)}
              <li class:root={c.id === selectedActor.root}>
                <span class="name">{c.name}</span><span class="dim mono small">{c.class}</span>
              </li>
            {/each}
          </ul>
        </div>
      {/if}
    </div>

    <div class="viewport">
      <div class="bar dim small">
        <span>{shownCount} of {actors.length} objects</span>
        {#if missingCount}
          <span class="warn" title={Object.entries(data?.missing ?? {}).map(([p, why]) => `${p}: ${why}`).join("\n")}>
            · {missingCount} {missingCount === 1 ? "asset" : "assets"} not found, shown as grey boxes
          </span>
        {/if}
        <span class="spacer"></span>
        <button
          class="ghost tiny"
          class:active={view === "proxies"}
          title="Draw engine shapes (cube, sphere, cylinder, …) solid"
          onclick={() => (view = "proxies")}>Shapes</button
        >
        <button
          class="ghost tiny"
          class:active={view === "boxes"}
          title="Draw every mesh as its bounding box"
          onclick={() => (view = "boxes")}>Boxes</button
        >
        <span class="sep"></span>
        <button class="ghost tiny" class:active={showGrid} onclick={() => (showGrid = !showGrid)}>Grid</button>
        <button class="ghost tiny" onclick={frameAll} title="Show the whole level">Frame all</button>
      </div>
      <div class="stage" bind:this={host}>
        {#if glError}<div class="overlay dim">{glError}</div>{/if}
        {#if hover && hoverActor}
          {@const t = actorThumb(hoverActor)}
          <div class="tooltip" style="left: {hover.x + 14}px; top: {hover.y + 14}px">
            {#if t}<img src={t} alt="" />{/if}
            <div class="t-text">
              <div class="t-name">{@render badge(hoverActor.category)}<strong>{hoverActor.name}</strong></div>
              <div class="dim small">{CATEGORY[hoverActor.category].label} · {hoverActor.class}</div>
              {#each hoverActor.components.filter((c) => c.mesh) as c (c.id)}
                <div class="dim small mono">{assetName(c.mesh!)}</div>
              {/each}
            </div>
          </div>
        {/if}
      </div>
      <div class="hint dim">
        {view === "proxies" ? "Engine shapes solid, other meshes as bounding boxes" : "Bounding boxes only"} · click to select · double-click to focus · drag to orbit · right-drag to pan
      </div>
    </div>
</div>

{#snippet thumb(src: string | null, size: number)}
  {#if src}
    <img class="thumb" src={src} alt="" style="width: {size}px; height: {size}px" />
  {:else}
    <span class="thumb none" style="width: {size}px; height: {size}px"></span>
  {/if}
{/snippet}

{#snippet badge(category: SceneCategory)}
  <span class="badge" style="background: {CATEGORY[category].color}" title={CATEGORY[category].label}>
    {CATEGORY[category].letter}
  </span>
{/snippet}

{#snippet nodes(list: TreeNode[], depth: number)}
  {#each list as node (node.kind === "folder" ? `f:${node.key}` : node.actor.id)}
    {#if node.kind === "folder"}
      <button class="row folder" style="padding-left: {8 + depth * 14}px" onclick={() => toggleFolder(node.key)}>
        <span class="caret" class:closed={collapsed.has(node.key)}><Icon name="chevron" size={11} /></span>
        <Icon name="folder" size={13} />
        <span class="name">{node.name}</span>
        <span class="dim small">{node.count}</span>
      </button>
      {#if !collapsed.has(node.key)}{@render nodes(node.children, depth + 1)}{/if}
    {:else}
      {@const a = node.actor}
      <button
        class="row"
        class:active={selected === a.id}
        class:lit={highlighted.has(a.id)}
        class:hidden-actor={a.hidden}
        data-actor={a.id}
        style="padding-left: {8 + depth * 14 + 15}px"
        title={a.id}
        onclick={() => select(a.id)}
        ondblclick={() => focus(a.id)}
      >
        {@render badge(a.category)}
        <span class="name">{a.name}</span>
        <span class="cls dim small">{a.blueprint ? assetName(a.blueprint) : a.class}</span>
      </button>
      {@render nodes(node.children, depth + 1)}
    {/if}
  {/each}
{/snippet}

<style>
  .scene-view {
    flex: 1;
    min-height: 0;
    display: flex;
    position: relative;
  }
  .failed {
    position: absolute;
    inset: 0;
    z-index: 1;
    display: grid;
    place-items: center;
    padding: 24px;
    text-align: center;
    background: var(--bg);
  }
  .side {
    width: 320px;
    flex: none;
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--border);
    min-height: 0;
  }
  .tabs {
    display: flex;
    gap: 2px;
    padding: 4px 8px;
    border-bottom: 1px solid var(--border);
  }
  .tabs .active,
  .bar .active {
    color: var(--accent);
    background: var(--accent-soft);
  }
  .count {
    margin-left: 5px;
    color: var(--text-dim);
    font-weight: normal;
  }
  .filters {
    padding: 6px 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
    border-bottom: 1px solid var(--border);
  }
  .search {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 8px;
    border: 1px solid var(--border);
    border-radius: 5px;
    background: var(--bg);
    color: var(--text-dim);
  }
  .search input {
    flex: 1;
    min-width: 0;
    border: none;
    background: transparent;
    padding: 4px 0;
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .chip {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    padding: 1px 7px;
    font-size: 11px;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: transparent;
  }
  .chip .count {
    margin-left: 0;
  }
  .chip.off {
    opacity: 0.4;
  }
  .chip.off .dot {
    background: transparent !important;
    outline: 1px solid var(--text-dim);
  }
  .dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow: auto;
    padding: 4px 0;
  }
  .row {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 2px 8px;
    border: none;
    border-radius: 0;
    background: transparent;
    text-align: left;
    font-size: 12px;
    min-width: 0;
  }
  .row:hover {
    background: var(--accent-soft);
  }
  .row.active {
    background: var(--selection);
  }
  .row.lit {
    box-shadow: inset 2px 0 0 var(--modified);
  }
  .row.hidden-actor .name {
    font-style: italic;
    opacity: 0.7;
  }
  .row.folder {
    color: var(--text-dim);
  }
  .caret {
    display: inline-flex;
    transition: transform 0.1s;
  }
  .caret.closed {
    transform: rotate(-90deg);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }
  .cls,
  .uses {
    margin-left: auto;
    flex: none;
    padding-left: 8px;
  }
  .path {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
    flex: 1;
  }
  .badge {
    flex: none;
    width: 15px;
    height: 15px;
    border-radius: 4px;
    display: inline-grid;
    place-items: center;
    font-size: 9px;
    font-weight: 700;
    color: #111;
  }
  .warn {
    color: var(--modified);
    display: inline-flex;
    flex: none;
  }
  .users {
    padding-left: 16px;
    border-left: 1px solid var(--border);
    margin-left: 12px;
  }
  .kind {
    width: 52px;
    flex: none;
  }
  h4 {
    margin: 0;
    padding: 6px 8px 2px;
    font-size: 11px;
    font-weight: 600;
    text-transform: uppercase;
    letter-spacing: 0.04em;
    color: var(--text-dim);
  }
  .details {
    max-height: 45%;
    overflow: auto;
    border-top: 1px solid var(--border);
    background: var(--bg-2);
    padding-bottom: 6px;
  }
  .d-head {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 6px 8px;
    font-size: 12px;
  }
  .d-head .name {
    flex: 1;
  }
  dl {
    margin: 0;
    padding: 0 8px;
    display: grid;
    grid-template-columns: auto 1fr;
    gap: 2px 10px;
    font-size: 12px;
  }
  dt {
    color: var(--text-dim);
  }
  dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .link {
    border: none;
    background: none;
    padding: 0;
    text-decoration: underline;
    font-size: 12px;
  }
  ul {
    list-style: none;
    margin: 0;
    padding: 0 8px;
    font-size: 12px;
  }
  li {
    display: flex;
    gap: 8px;
    justify-content: space-between;
    padding: 1px 0;
  }
  li.root .name {
    font-weight: 600;
  }
  .mono {
    font-family: var(--mono);
  }
  .small {
    font-size: 11px;
  }
  .viewport {
    flex: 1;
    min-width: 0;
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
  .spacer {
    flex: 1;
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
  .empty {
    padding: 24px;
    text-align: center;
  }
  .sep {
    width: 1px;
    height: 14px;
    background: var(--border);
    margin: 0 4px;
  }
  .thumb {
    flex: none;
    border-radius: 3px;
    object-fit: cover;
    background: var(--bg-2);
  }
  .thumb.none {
    border: 1px dashed var(--border);
  }
  .d-thumb {
    display: block;
    width: 96px;
    height: 96px;
    margin: 0 8px 6px;
    border-radius: 4px;
    border: 1px solid var(--border);
    object-fit: cover;
  }
  .tooltip {
    position: absolute;
    z-index: 2;
    display: flex;
    gap: 8px;
    align-items: flex-start;
    max-width: 320px;
    padding: 6px;
    border: 1px solid var(--border);
    border-radius: 6px;
    background: var(--bg-2);
    box-shadow: 0 4px 16px rgba(0, 0, 0, 0.35);
    pointer-events: none;
    font-size: 12px;
  }
  .tooltip img {
    width: 72px;
    height: 72px;
    border-radius: 4px;
    object-fit: cover;
    flex: none;
  }
  .t-name {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-bottom: 2px;
  }
  .t-text {
    min-width: 0;
  }
</style>
