//! Unity scene previews: reads a `.unity` scene or `.prefab` with `werk-unity`
//! and hands it to the scene view in the same shape as an Unreal level
//! (`werk_uasset::Scene`: Unreal axes and centimetres), plus the Unity values
//! for the details panel.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use serde::Serialize;
use tauri::State;
use werk_git::Repo;
use werk_uasset::{Actor, Bounds, Category, Component, Scene, Shape};
use werk_unity::scene::{self, to_unreal, Collider, Object, ObjectRef};
use werk_unity::{GuidIndex, Location};

use crate::unreal::AssetSource;
use crate::{with_repo_at, AppState, CmdResult};

/// Model formats Unity imports; their bounds are measured in the UI, which can load them.
const MODEL_EXTS: &[&str] = &["fbx", "obj", "dae", "gltf", "glb", "blend", "3ds", "max", "ma", "mb"];

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UnitySceneData {
    engine: &'static str,
    scene: Option<Scene>,
    /// Bounds of the meshes, by path, in Unreal space (see `werk_uasset::Bounds`).
    bounds: BTreeMap<String, Bounds>,
    /// Always empty: Unity keeps no thumbnails in the files.
    thumbnails: BTreeMap<String, String>,
    /// Meshes, prefabs and materials that could not be found, with the reason.
    missing: BTreeMap<String, String>,
    error: Option<String>,
    /// Model files the meshes come from, with their import scale (from the `.meta`).
    models: BTreeMap<String, ModelImport>,
    /// Unity's own transform values, by component id, for the details panel.
    local: BTreeMap<String, LocalTransform>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ModelImport {
    global_scale: f64,
    use_file_scale: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTransform {
    position: [f64; 3],
    rotation: [f64; 3],
    scale: [f64; 3],
}

/// Reads the objects of a Unity scene or prefab. Prefabs, mesh assets and
/// `.meta` files are read from the same version as the scene; GUIDs are looked
/// up in the working copy's `.meta` files.
#[tauri::command]
pub async fn unity_scene(state: State<'_, AppState>, source: AssetSource, repo: Option<String>) -> CmdResult<UnitySceneData> {
    with_repo_at(state, repo, move |repo| Ok(read_scene(repo, &source))).await
}

fn read_scene(repo: &Repo, source: &AssetSource) -> UnitySceneData {
    let mut data = UnitySceneData {
        engine: "unity",
        scene: None,
        bounds: BTreeMap::new(),
        thumbnails: BTreeMap::new(),
        missing: BTreeMap::new(),
        error: None,
        models: BTreeMap::new(),
        local: BTreeMap::new(),
    };
    let text = match source.read(repo).map_err(|e| e.to_string()).and_then(|b| text_of(&b)) {
        Ok(t) => t,
        Err(e) => {
            data.error = Some(e);
            return data;
        }
    };
    let root = repo.workdir().to_path_buf();
    let index = GuidIndex::build(&root, &werk_unity::find_projects(&root, 3));

    let mut prefabs: HashMap<String, Option<String>> = HashMap::new();
    let mut load = |guid: &str| -> Option<String> {
        prefabs
            .entry(guid.to_string())
            .or_insert_with(|| match index.get(guid) {
                Some(Location::Project(path)) if path.to_ascii_lowercase().ends_with(".prefab") => {
                    source.read_other(repo, path).ok().and_then(|b| text_of(&b).ok())
                }
                _ => None,
            })
            .clone()
    };
    let unity = scene::read(&text, &mut load);
    if unity.objects.is_empty() {
        data.error = Some("No objects found in this file.".into());
        return data;
    }

    let mut names = Names { index: &index, missing: &mut data.missing };
    let mut meshes: BTreeSet<String> = BTreeSet::new();
    let mut skinned: BTreeMap<String, ([f64; 3], [f64; 3])> = BTreeMap::new();
    let mut blueprints: BTreeSet<String> = BTreeSet::new();

    // Objects of a prefab instance become one actor, like a Blueprint actor in Unreal.
    let mut actor_of: Vec<(String, Vec<&Object>)> = Vec::new();
    let mut slot: HashMap<&str, usize> = HashMap::new();
    for o in &unity.objects {
        let key = o.instance.as_deref().unwrap_or(&o.id);
        let i = *slot.entry(key).or_insert_with(|| {
            actor_of.push((key.to_string(), Vec::new()));
            actor_of.len() - 1
        });
        actor_of[i].1.push(o);
    }
    let has_children: BTreeSet<&str> = unity.objects.iter().filter_map(|o| o.parent.as_deref()).collect();

    let mut actors = Vec::new();
    for (root_id, objects) in &actor_of {
        let Some(root) = objects.iter().find(|o| o.id == *root_id).or(objects.first()) else { continue };
        let prefab_path = root.prefab.as_ref().map(|p| names.path(&ObjectRef { file_id: 0, guid: p.guid.clone() }));
        let model = prefab_path.as_deref().filter(|p| is_model(p)).map(str::to_string);
        let mut components = Vec::new();
        for o in objects {
            let id = comp_id(&o.id);
            let class = match o.light {
                Some(t) => format!("Light ({})", light_name(t)),
                None => "Transform".to_string(),
            };
            let mut c = Component::placed(
                id.clone(),
                o.name.clone(),
                class,
                o.parent.as_deref().map(comp_id),
                to_unreal::position(o.position),
                to_unreal::rotation(o.rotation),
                to_unreal::scale(o.scale),
            );
            c.visible = o.active;
            let unexpanded = o.prefab.as_ref().is_some_and(|p| !p.expanded);
            c.mesh = if unexpanded { model.clone() } else { o.mesh.as_ref().map(|m| names.mesh(m)) };
            c.materials = o.materials.iter().map(|m| Some(names.path(m))).collect();
            if let Some(mesh) = &c.mesh {
                meshes.insert(mesh.clone());
                if let Some(b) = o.bounds {
                    skinned.entry(mesh.clone()).or_insert(b);
                }
            }
            data_local(&mut data.local, &id, o);
            let has_mesh = c.mesh.is_some();
            components.push(c);
            // Colliders are drawn only for objects without a mesh (triggers, invisible walls).
            if !has_mesh {
                for (n, collider) in o.colliders.iter().enumerate() {
                    components.push(collider_component(&id, n, collider));
                }
            }
        }
        if let Some(p) = &prefab_path {
            blueprints.insert(p.clone());
        }
        let name = if root.name.is_empty() {
            prefab_path.as_deref().map(stem).unwrap_or("GameObject").to_string()
        } else {
            root.name.clone()
        };
        let category = category(objects, model.is_some(), root.prefab.is_some(), has_children.contains(root.id.as_str()));
        actors.push(Actor {
            id: root.id.clone(),
            name,
            class: main_class(root, model.is_some(), root.prefab.is_some()),
            blueprint: prefab_path,
            category,
            folder: None,
            hidden: !root.active,
            in_bounds: category != Category::Environment,
            root: Some(comp_id(&root.id)),
            components,
        });
    }

    // ---- mesh bounds
    for mesh in &meshes {
        if let Some(b) = builtin_bounds(mesh) {
            data.bounds.insert(mesh.clone(), b);
        } else if let Some(&(center, extent)) = skinned.get(mesh) {
            data.bounds.insert(mesh.clone(), bounds(center, extent));
        } else if is_model(mesh) {
            let meta = source.read_other(repo, &format!("{mesh}.meta")).ok().and_then(|b| text_of(&b).ok()).unwrap_or_default();
            let num = |key: &str| meta.lines().find_map(|l| l.trim().strip_prefix(key)?.trim().parse::<f64>().ok());
            data.models.insert(
                mesh.clone(),
                ModelImport { global_scale: num("globalScale:").unwrap_or(1.0), use_file_scale: num("useFileScale:").is_none_or(|v| v != 0.0) },
            );
        } else if matches!(ext(mesh).as_str(), "asset" | "mesh") {
            match source.read_other(repo, mesh).map_err(|e| e.to_string()).and_then(|b| text_of(&b)).and_then(|t| mesh_aabb(&t)) {
                Ok((center, extent)) => {
                    data.bounds.insert(mesh.clone(), bounds(center, extent));
                }
                Err(e) => {
                    data.missing.entry(mesh.clone()).or_insert(e);
                }
            }
        } else if !data.missing.contains_key(mesh) {
            data.missing.insert(mesh.clone(), "no bounds known for this mesh".into());
        }
    }

    data.scene = Some(Scene { actors, blueprints: blueprints.into_iter().collect() });
    data
}

fn data_local(local: &mut BTreeMap<String, LocalTransform>, id: &str, o: &Object) {
    local.insert(id.to_string(), LocalTransform { position: o.position, rotation: o.euler, scale: o.scale });
}

fn comp_id(object: &str) -> String {
    format!("c:{object}")
}

fn text_of(bytes: &[u8]) -> Result<String, String> {
    if bytes.starts_with(b"version https://git-lfs") {
        return Err("Stored in Git LFS and not downloaded.".into());
    }
    if !werk_unity::is_text(bytes) {
        return Err("Saved as binary. Unity can only be read from text: Project Settings › Editor › Asset Serialization › Force Text.".into());
    }
    Ok(String::from_utf8_lossy(bytes).into_owned())
}

fn ext(path: &str) -> String {
    path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

fn is_model(path: &str) -> bool {
    MODEL_EXTS.contains(&ext(path).as_str())
}

fn stem(path: &str) -> &str {
    let name = path.rsplit('/').next().unwrap_or(path);
    name.rsplit_once('.').map(|(s, _)| s).unwrap_or(name)
}

/// GUIDs to the names the scene view shows: repository paths, `Packages/…`,
/// `Built-in/…`; unknown ones are recorded as missing.
struct Names<'a> {
    index: &'a GuidIndex,
    missing: &'a mut BTreeMap<String, String>,
}

impl Names<'_> {
    fn path(&mut self, r: &ObjectRef) -> String {
        if werk_unity::is_builtin(&r.guid) {
            return format!("Built-in/{}", builtin_name(r.file_id));
        }
        match self.index.get(&r.guid) {
            Some(Location::Project(p)) => p.clone(),
            Some(Location::Package(p)) => format!("Packages/{p}"),
            None => {
                let name = format!("GUID {}", r.guid);
                self.missing.insert(name.clone(), "no file with this GUID in the project".into());
                name
            }
        }
    }

    fn mesh(&mut self, r: &ObjectRef) -> String {
        let p = self.path(r);
        if p.starts_with("Packages/") {
            self.missing.insert(p.clone(), "in a package; its bounds are not read".into());
        }
        p
    }
}

/// Unity's built-in resources by fileID.
fn builtin_name(file_id: i64) -> String {
    match file_id {
        10202 => "Cube".into(),
        10206 => "Cylinder".into(),
        10207 => "Sphere".into(),
        10208 => "Capsule".into(),
        10209 => "Plane".into(),
        10210 => "Quad".into(),
        10302 => "Default-Diffuse".into(),
        10303 => "Default-Material".into(),
        10308 => "Default-Line".into(),
        10754 => "Sprites-Default".into(),
        other => format!("#{other}"),
    }
}

/// Bounds of the built-in meshes, in Unreal space (cm).
fn builtin_bounds(mesh: &str) -> Option<Bounds> {
    let unity_extent = match mesh.strip_prefix("Built-in/")? {
        "Cube" | "Sphere" => [0.5, 0.5, 0.5],
        "Cylinder" | "Capsule" => [0.5, 1.0, 0.5],
        "Plane" => [5.0, 0.0, 5.0],
        "Quad" => [0.5, 0.5, 0.0],
        _ => return None,
    };
    Some(bounds([0.0; 3], unity_extent))
}

/// Unity bounds (centre, extent in metres) in Unreal space.
fn bounds(center: [f64; 3], extent: [f64; 3]) -> Bounds {
    Bounds { origin: to_unreal::position(center), extent: to_unreal::position(extent).map(f64::abs) }
}

/// `m_LocalAABB` of a Mesh asset.
fn mesh_aabb(text: &str) -> Result<([f64; 3], [f64; 3]), String> {
    let doc = werk_unity::documents(text).into_iter().find(|d| d.type_name == "Mesh").ok_or("not a mesh asset")?;
    let aabb = &doc.body[doc.body.find("m_LocalAABB:").ok_or("the mesh stores no bounds")?..];
    let vec = |key: &str| -> Option<[f64; 3]> {
        let line = aabb.lines().find_map(|l| l.trim().strip_prefix(key))?;
        let inner = line.trim().strip_prefix('{')?.strip_suffix('}')?;
        let mut out = [0.0; 3];
        for part in inner.split(',') {
            let (k, v) = part.split_once(':')?;
            let i = ["x", "y", "z"].iter().position(|a| *a == k.trim())?;
            out[i] = v.trim().parse().ok()?;
        }
        Some(out)
    };
    Ok((vec("m_Center:").ok_or("the mesh stores no bounds")?, vec("m_Extent:").ok_or("the mesh stores no bounds")?))
}

fn light_name(kind: u32) -> &'static str {
    match kind {
        0 => "Spot",
        1 => "Directional",
        2 => "Point",
        3 => "Rectangle",
        4 => "Disc",
        _ => "Light",
    }
}

fn collider_component(parent: &str, n: usize, collider: &Collider) -> Component {
    let (class, center, rotation, shape) = match *collider {
        Collider::Box { center, size, .. } => {
            ("BoxCollider", center, [0.0; 3], Shape::Box { extent: to_unreal::position(size).map(|v| v.abs() / 2.0) })
        }
        Collider::Sphere { center, radius, .. } => ("SphereCollider", center, [0.0; 3], Shape::Sphere { radius: radius * 100.0 }),
        Collider::Capsule { center, radius, height, direction, .. } => {
            // Unreal capsules stand along Z (Unity's Y); turn them for X (Unreal Y) and Z (Unreal X).
            let rotation = match direction {
                0 => [0.0, 0.0, 90.0],
                2 => [90.0, 0.0, 0.0],
                _ => [0.0; 3],
            };
            ("CapsuleCollider", center, rotation, Shape::Capsule { radius: radius * 100.0, half_height: (height * 50.0).max(radius * 100.0) })
        }
    };
    let mut c = Component::placed(
        format!("{parent}#{n}"),
        class.to_string(),
        class.to_string(),
        Some(parent.to_string()),
        to_unreal::position(center),
        rotation,
        [1.0; 3],
    );
    c.shape = Some(shape);
    c
}

/// The component that says best what an object is.
fn main_class(o: &Object, model: bool, prefab: bool) -> String {
    const ORDER: &[&str] = &[
        "Light",
        "Camera",
        "SkinnedMeshRenderer",
        "MeshRenderer",
        "ParticleSystem",
        "AudioSource",
        "Terrain",
        "ReflectionProbe",
        "LightProbeGroup",
        "SpriteRenderer",
        "Canvas",
    ];
    if let Some(c) = ORDER.iter().find(|c| o.components.iter().any(|n| n == *c)) {
        return c.to_string();
    }
    if model {
        "Model".into()
    } else if prefab {
        "Prefab".into()
    } else {
        o.components.first().cloned().unwrap_or_else(|| "GameObject".into())
    }
}

fn category(objects: &[&Object], model: bool, prefab: bool, has_children: bool) -> Category {
    let has = |name: &str| objects.iter().any(|o| o.components.iter().any(|c| c == name));
    let meshes = has("MeshRenderer") || has("SkinnedMeshRenderer") || model;
    if has("SkinnedMeshRenderer") || has("CharacterController") {
        Category::Character
    } else if has("Camera") && !meshes {
        Category::Camera
    } else if has("Light") && !meshes {
        Category::Light
    } else if meshes || has("SpriteRenderer") {
        Category::Geometry
    } else if has("ParticleSystem") || has("VisualEffect") {
        Category::Effect
    } else if has("AudioSource") || has("AudioReverbZone") {
        Category::Audio
    } else if has("Terrain") || has("ReflectionProbe") || has("LightProbeGroup") {
        Category::Environment
    } else if objects.iter().any(|o| !o.colliders.is_empty()) {
        Category::Volume
    } else if has("MonoBehaviour") {
        Category::Gameplay
    } else if !prefab && (has_children || objects.len() > 1) {
        Category::Group
    } else {
        Category::Other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtins() {
        let cube = builtin_bounds("Built-in/Cube").unwrap();
        assert_eq!(cube.extent, [50.0, 50.0, 50.0]);
        // Unity's cylinder is 2 m tall along Y, Unreal's Z.
        assert_eq!(builtin_bounds("Built-in/Cylinder").unwrap().extent, [50.0, 50.0, 100.0]);
        assert_eq!(builtin_name(10209), "Plane");
        assert!(builtin_bounds("Built-in/#123").is_none());
    }

    #[test]
    fn mesh_asset_bounds() {
        let text = "%YAML 1.1\n--- !u!43 &4300000\nMesh:\n  m_Name: Ramp\n  m_LocalAABB:\n    m_Center: {x: 0, y: 0.5, z: 0}\n    m_Extent: {x: 1, y: 0.5, z: 2}\n";
        assert_eq!(mesh_aabb(text).unwrap(), ([0.0, 0.5, 0.0], [1.0, 0.5, 2.0]));
        let b = bounds([0.0, 0.5, 0.0], [1.0, 0.5, 2.0]);
        assert_eq!(b.origin, [0.0, 0.0, 50.0]);
        assert_eq!(b.extent, [200.0, 100.0, 50.0]);
    }
}

