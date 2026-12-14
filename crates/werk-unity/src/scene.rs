//! The objects of a Unity scene (`.unity`) or prefab (`.prefab`): their
//! hierarchy, transforms and what they show (meshes, lights, cameras,
//! colliders), in Unity's own units (metres, Y up, left-handed).
//!
//! Prefab instances are expanded from the prefab file when it can be read
//! (`load` gives the text of a file by GUID), with the instance's overrides of
//! names, activity and transforms applied. Instances of models (`.fbx`, …) and
//! of prefabs that cannot be read stay a single object at the instance's place.
//! [`to_unreal`] converts positions and rotations to Unreal's convention, which
//! werk.'s scene view uses.

use std::collections::HashMap;

use serde::Serialize;

use crate::yaml::{documents, Document};

/// GameObject, Transform, RectTransform, PrefabInstance.
const GAME_OBJECT: u32 = 1;
const TRANSFORM: u32 = 4;
const RECT_TRANSFORM: u32 = 224;
const PREFAB_INSTANCE: u32 = 1001;
/// Nested prefabs deeper than this are not expanded.
const MAX_DEPTH: usize = 8;

/// A reference to an object in another file (or a built-in one).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ObjectRef {
    pub file_id: i64,
    pub guid: String,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Collider {
    Box { center: [f64; 3], size: [f64; 3], trigger: bool },
    Sphere { center: [f64; 3], radius: f64, trigger: bool },
    /// `direction`: 0 = X, 1 = Y, 2 = Z.
    Capsule { center: [f64; 3], radius: f64, height: f64, direction: u8, trigger: bool },
}

/// Where a prefab instance comes from.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PrefabLink {
    pub guid: String,
    /// The prefab's objects were read; otherwise this object stands for the whole instance.
    pub expanded: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Object {
    /// Unique in the scene: the GameObject's fileID, prefixed with the
    /// instance path for objects of prefabs (`123/456`).
    pub id: String,
    pub name: String,
    /// Parent object id.
    pub parent: Option<String>,
    pub active: bool,
    /// Local transform: metres, quaternion (x, y, z, w), scale.
    pub position: [f64; 3],
    pub rotation: [f64; 4],
    pub scale: [f64; 3],
    /// The rotation as the inspector shows it (Euler angles in degrees).
    pub euler: [f64; 3],
    /// Unity type names of the components (`MeshRenderer`, `Light`, …), without the Transform.
    pub components: Vec<String>,
    pub mesh: Option<ObjectRef>,
    pub materials: Vec<ObjectRef>,
    /// Local bounds a SkinnedMeshRenderer stores: (center, extent).
    pub bounds: Option<([f64; 3], [f64; 3])>,
    /// Light type: 0 spot, 1 directional, 2 point, 3 area, 4 disc.
    pub light: Option<u32>,
    pub colliders: Vec<Collider>,
    /// The root object of a prefab instance.
    pub prefab: Option<PrefabLink>,
    /// The instance root this object belongs to, for objects inside a prefab instance.
    pub instance: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub objects: Vec<Object>,
}

/// Gives the text of the file with this GUID (a prefab), or `None`.
pub type Load<'a> = dyn FnMut(&str) -> Option<String> + 'a;

/// Reads the objects of a scene or prefab.
pub fn read(text: &str, load: &mut Load<'_>) -> Scene {
    let mut ctx = Ctx { load, stack: Vec::new() };
    let file = ctx.read_file(text, "", None);
    Scene { objects: file.objects }
}

/// What one file contributes, with lookups for the instance that expands it.
struct FileObjects {
    objects: Vec<Object>,
    /// GameObject fileID → index in `objects`.
    by_object: HashMap<i64, usize>,
    /// Transform fileID → index in `objects`.
    by_transform: HashMap<i64, usize>,
}

struct Ctx<'a, 'b> {
    load: &'a mut Load<'b>,
    /// GUIDs of the prefabs being expanded, against cycles.
    stack: Vec<String>,
}

impl Ctx<'_, '_> {
    /// Objects of one file; ids get `prefix`, all are grouped under `instance` if given.
    fn read_file(&mut self, text: &str, prefix: &str, instance: Option<&str>) -> FileObjects {
        let docs = documents(text);
        let by_id: HashMap<i64, &Document> = docs.iter().map(|d| (d.file_id, d)).collect();
        let id_of = |file_id: i64| format!("{prefix}{file_id}");

        let mut objects: Vec<Object> = Vec::new();
        let mut by_object = HashMap::new();
        let mut by_transform = HashMap::new();
        // Transform fileID → object id, including stripped transforms of prefab instances.
        let mut transform_owner: HashMap<i64, String> = HashMap::new();
        // Parent transform fileID per object index, resolved at the end.
        let mut parents: Vec<(usize, i64)> = Vec::new();

        // ---- prefab instances first, so stripped transforms can be resolved
        for doc in docs.iter().filter(|d| d.class_id == PREFAB_INSTANCE && !d.stripped) {
            let source = field(doc.body, "m_SourcePrefab").and_then(file_ref);
            let Some(ObjectRef { guid, .. }) = source else { continue };
            let inst_prefix = format!("{prefix}{}/", doc.file_id);
            let inst_id = id_of(doc.file_id);
            let group = instance.map(str::to_string).unwrap_or_else(|| inst_id.clone());
            let mods = modifications(doc.body);
            let parent_tr = field(doc.body, "m_TransformParent").and_then(file_ref_local).unwrap_or(0);

            let inner = if self.stack.len() < MAX_DEPTH && !self.stack.contains(&guid) {
                (self.load)(&guid).filter(|t| t.contains("--- !u!")).map(|t| {
                    self.stack.push(guid.clone());
                    let inner = self.read_file(&t, &inst_prefix, Some(&group));
                    self.stack.pop();
                    inner
                })
            } else {
                None
            };

            match inner.filter(|i| i.objects.iter().any(|o| o.parent.is_none())) {
                Some(mut inner) => {
                    for m in &mods {
                        let target = inner.by_object.get(&m.target).or_else(|| inner.by_transform.get(&m.target));
                        if let Some(&i) = target {
                            apply(&mut inner.objects[i], &m.path, &m.value);
                        }
                    }
                    let start = objects.len();
                    let root = inner.objects.iter().position(|o| o.parent.is_none()).unwrap_or(0);
                    // Stripped transforms in this file stand for the instance's transforms.
                    for d in docs.iter().filter(|d| d.stripped && is_transform(d.class_id)) {
                        if field(d.body, "m_PrefabInstance").and_then(file_ref_local) == Some(doc.file_id) {
                            let source = field(d.body, "m_CorrespondingSourceObject").and_then(file_ref_local);
                            let i = source.and_then(|s| inner.by_transform.get(&s)).copied().unwrap_or(root);
                            transform_owner.insert(d.file_id, inner.objects[i].id.clone());
                        }
                    }
                    if instance.is_none() {
                        let root_id = inner.objects[root].id.clone();
                        for o in &mut inner.objects {
                            o.instance = Some(root_id.clone());
                        }
                    }
                    inner.objects[root].prefab = Some(PrefabLink { guid: guid.clone(), expanded: true });
                    let root_index = start + root;
                    objects.extend(inner.objects);
                    if parent_tr != 0 {
                        parents.push((root_index, parent_tr));
                    }
                }
                None => {
                    let mut o = Object::new(inst_id.clone());
                    o.prefab = Some(PrefabLink { guid: guid.clone(), expanded: false });
                    o.mesh = Some(ObjectRef { file_id: 0, guid: guid.clone() });
                    o.instance = instance.map(str::to_string);
                    // The root's overrides: the target with the most transform overrides, and its GameObject's name.
                    let mut count: HashMap<i64, usize> = HashMap::new();
                    for m in mods.iter().filter(|m| m.path.starts_with("m_Local")) {
                        *count.entry(m.target).or_default() += 1;
                    }
                    let root_tr = count.iter().max_by_key(|(t, n)| (**n, -**t)).map(|(t, _)| *t);
                    for m in &mods {
                        if Some(m.target) == root_tr || m.path == "m_Name" || m.path == "m_IsActive" {
                            apply(&mut o, &m.path, &m.value);
                        }
                    }
                    for d in docs.iter().filter(|d| d.stripped && is_transform(d.class_id)) {
                        if field(d.body, "m_PrefabInstance").and_then(file_ref_local) == Some(doc.file_id) {
                            transform_owner.insert(d.file_id, inst_id.clone());
                        }
                    }
                    if parent_tr != 0 {
                        parents.push((objects.len(), parent_tr));
                    }
                    objects.push(o);
                }
            }
        }

        // ---- GameObjects of this file
        for doc in docs.iter().filter(|d| d.class_id == GAME_OBJECT && !d.stripped) {
            let mut o = Object::new(id_of(doc.file_id));
            o.name = field(doc.body, "m_Name").map(unquote).unwrap_or_default();
            o.active = field(doc.body, "m_IsActive").is_none_or(|v| v.trim() != "0");
            o.instance = instance.map(str::to_string);
            let mut transform = None;
            for c in items(doc.body, "m_Component").iter().filter_map(|i| file_ref_local(i)) {
                let Some(comp) = by_id.get(&c) else { continue };
                if is_transform(comp.class_id) {
                    transform = Some(*comp);
                    continue;
                }
                read_component(&mut o, comp);
            }
            let index = objects.len();
            by_object.insert(doc.file_id, index);
            if let Some(t) = transform {
                o.position = field(t.body, "m_LocalPosition").and_then(vec3).unwrap_or([0.0; 3]);
                o.rotation = field(t.body, "m_LocalRotation").and_then(quat).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                o.scale = field(t.body, "m_LocalScale").and_then(vec3).unwrap_or([1.0; 3]);
                o.euler = field(t.body, "m_LocalEulerAnglesHint").and_then(vec3).unwrap_or([0.0; 3]);
                by_transform.insert(t.file_id, index);
                transform_owner.insert(t.file_id, o.id.clone());
                if let Some(father) = field(t.body, "m_Father").and_then(file_ref_local).filter(|f| *f != 0) {
                    parents.push((index, father));
                }
            }
            objects.push(o);
        }

        for (index, tr) in parents {
            if let Some(owner) = transform_owner.get(&tr) {
                if *owner != objects[index].id {
                    objects[index].parent = Some(owner.clone());
                }
            }
        }
        FileObjects { objects, by_object, by_transform }
    }
}

impl Object {
    fn new(id: String) -> Object {
        Object {
            id,
            name: String::new(),
            parent: None,
            active: true,
            position: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0; 3],
            euler: [0.0; 3],
            components: Vec::new(),
            mesh: None,
            materials: Vec::new(),
            bounds: None,
            light: None,
            colliders: Vec::new(),
            prefab: None,
            instance: None,
        }
    }
}

fn is_transform(class_id: u32) -> bool {
    class_id == TRANSFORM || class_id == RECT_TRANSFORM
}

fn read_component(o: &mut Object, comp: &Document) {
    let body = comp.body;
    let name = comp.type_name.to_string();
    let trigger = || field(body, "m_IsTrigger").is_some_and(|v| v.trim() == "1");
    let center = || field(body, "m_Center").and_then(vec3).unwrap_or([0.0; 3]);
    match name.as_str() {
        "MeshFilter" => o.mesh = field(body, "m_Mesh").and_then(file_ref),
        "MeshRenderer" => o.materials = items(body, "m_Materials").iter().filter_map(|i| file_ref(i)).collect(),
        "SkinnedMeshRenderer" => {
            o.mesh = field(body, "m_Mesh").and_then(file_ref);
            o.materials = items(body, "m_Materials").iter().filter_map(|i| file_ref(i)).collect();
            if let (Some(c), Some(e)) = (field(body, "m_Center").and_then(vec3), field(body, "m_Extent").and_then(vec3)) {
                o.bounds = Some((c, e));
            }
        }
        "Light" => o.light = field(body, "m_Type").and_then(|v| v.trim().parse().ok()),
        "BoxCollider" => o.colliders.push(Collider::Box {
            center: center(),
            size: field(body, "m_Size").and_then(vec3).unwrap_or([1.0; 3]),
            trigger: trigger(),
        }),
        "SphereCollider" => o.colliders.push(Collider::Sphere { center: center(), radius: num(body, "m_Radius").unwrap_or(0.5), trigger: trigger() }),
        "CapsuleCollider" => o.colliders.push(Collider::Capsule {
            center: center(),
            radius: num(body, "m_Radius").unwrap_or(0.5),
            height: num(body, "m_Height").unwrap_or(2.0),
            direction: num(body, "m_Direction").map(|d| d as u8).unwrap_or(1),
            trigger: trigger(),
        }),
        _ => {}
    }
    if !name.is_empty() && !o.components.contains(&name) {
        o.components.push(name);
    }
}

// ---- prefab overrides -------------------------------------------------------

struct Modification {
    target: i64,
    path: String,
    value: String,
}

fn modifications(body: &str) -> Vec<Modification> {
    items(body, "m_Modifications")
        .iter()
        .filter_map(|item| {
            Some(Modification {
                target: field(item, "target").and_then(file_ref_local)?,
                path: field(item, "propertyPath")?.trim().to_string(),
                value: field(item, "value").map(unquote).unwrap_or_default(),
            })
        })
        .collect()
}

fn apply(o: &mut Object, path: &str, value: &str) {
    let n = || value.trim().parse::<f64>().ok();
    let axis = |s: &str| match s {
        "x" => Some(0),
        "y" => Some(1),
        "z" => Some(2),
        "w" => Some(3),
        _ => None,
    };
    match path.split_once('.') {
        Some((field, a)) => {
            let (Some(i), Some(v)) = (axis(a), n()) else { return };
            match field {
                "m_LocalPosition" if i < 3 => o.position[i] = v,
                "m_LocalRotation" => o.rotation[i] = v,
                "m_LocalScale" if i < 3 => o.scale[i] = v,
                "m_LocalEulerAnglesHint" if i < 3 => o.euler[i] = v,
                _ => {}
            }
        }
        None => match path {
            "m_Name" => o.name = value.to_string(),
            "m_IsActive" => o.active = value.trim() != "0",
            _ => {}
        },
    }
}

// ---- small YAML helpers -----------------------------------------------------

/// The value after `key:` on the first line that starts with it.
fn field<'a>(body: &'a str, key: &str) -> Option<&'a str> {
    body.lines().find_map(|line| {
        let rest = line.trim_start().strip_prefix(key)?.strip_prefix(':')?;
        Some(rest.trim())
    })
}

fn num(body: &str, key: &str) -> Option<f64> {
    field(body, key)?.parse().ok()
}

fn unquote(v: &str) -> String {
    let v = v.trim();
    v.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')).map(|v| v.replace("''", "'")).unwrap_or_else(|| {
        v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v).to_string()
    })
}

/// The items of the block list under `key`, each with its continuation lines.
fn items(body: &str, key: &str) -> Vec<String> {
    let lines: Vec<&str> = body.lines().collect();
    let indent = |l: &str| l.len() - l.trim_start().len();
    let Some(start) = lines.iter().position(|l| l.trim_start().strip_prefix(key).is_some_and(|r| r.starts_with(':'))) else {
        return vec![];
    };
    let key_indent = indent(lines[start]);
    let mut out: Vec<String> = Vec::new();
    let mut dash_indent = None;
    for line in &lines[start + 1..] {
        let i = indent(line);
        let t = line.trim_start();
        if t.starts_with("- ") && i >= key_indent && dash_indent.is_none_or(|d| d == i) {
            dash_indent = Some(i);
            out.push(t[2..].to_string());
        } else if dash_indent.is_some_and(|d| i > d) && !t.is_empty() {
            if let Some(last) = out.last_mut() {
                last.push('\n');
                last.push_str(t);
            }
        } else {
            break;
        }
    }
    out
}

/// `{x: 1, y: 2, z: 3}` → the numbers of the given keys.
fn inline<const N: usize>(s: &str, keys: [&str; N]) -> Option<[f64; N]> {
    let inner = s.trim().strip_prefix('{')?.strip_suffix('}')?;
    let mut out = [0.0; N];
    for part in inner.split(',') {
        let (k, v) = part.split_once(':')?;
        if let Some(i) = keys.iter().position(|key| *key == k.trim()) {
            out[i] = v.trim().parse().ok()?;
        }
    }
    Some(out)
}

fn vec3(s: &str) -> Option<[f64; 3]> {
    inline(s, ["x", "y", "z"])
}

fn quat(s: &str) -> Option<[f64; 4]> {
    inline(s, ["x", "y", "z", "w"])
}

/// `{fileID: 4300000, guid: …, type: 3}` with a GUID.
fn file_ref(s: &str) -> Option<ObjectRef> {
    let file_id = file_ref_local(s)?;
    let rest = &s[s.find("guid:")? + 5..];
    let guid: String = rest.trim_start().chars().take_while(|c| c.is_ascii_hexdigit()).collect();
    (guid.len() == 32 && guid.bytes().any(|b| b != b'0')).then(|| ObjectRef { file_id, guid: guid.to_ascii_lowercase() })
}

/// The `fileID` of a reference inside the same file.
fn file_ref_local(s: &str) -> Option<i64> {
    let rest = &s[s.find("fileID:")? + 7..];
    let rest = rest.trim_start();
    let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '-')).unwrap_or(rest.len());
    rest[..end].parse().ok()
}

// ---- Unity → Unreal ---------------------------------------------------------
//
// Both are left-handed. Unity: X right, Y up, Z forward, metres. Unreal:
// X forward, Y right, Z up, centimetres. Unreal (X, Y, Z) = Unity (Z, X, Y):
// a cyclic swap of the axes, so a rotation, not a mirror.

pub mod to_unreal {
    /// A position (metres) as Unreal centimetres.
    pub fn position(p: [f64; 3]) -> [f64; 3] {
        [p[2] * 100.0, p[0] * 100.0, p[1] * 100.0]
    }

    /// A scale, with the axes swapped like a position.
    pub fn scale(s: [f64; 3]) -> [f64; 3] {
        [s[2], s[0], s[1]]
    }

    /// A quaternion (x, y, z, w) as Unreal's rotator: pitch, yaw, roll in degrees.
    pub fn rotation(q: [f64; 4]) -> [f64; 3] {
        let len = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
        let (x, y, z, w) = if len > 1e-9 { (q[2] / len, q[0] / len, q[1] / len, q[3] / len) } else { (0.0, 0.0, 0.0, 1.0) };
        // FQuat::Rotator
        let singularity = z * x - w * y;
        let yaw_y = 2.0 * (w * z + x * y);
        let yaw_x = 1.0 - 2.0 * (y * y + z * z);
        const THRESHOLD: f64 = 0.4999995;
        let yaw = yaw_y.atan2(yaw_x).to_degrees();
        let (pitch, roll) = if singularity < -THRESHOLD {
            (-90.0, normalize(-yaw - 2.0 * x.atan2(w).to_degrees()))
        } else if singularity > THRESHOLD {
            (90.0, normalize(yaw - 2.0 * x.atan2(w).to_degrees()))
        } else {
            ((2.0 * singularity).asin().to_degrees(), (-2.0 * (w * x + y * z)).atan2(1.0 - 2.0 * (x * x + y * y)).to_degrees())
        };
        [pitch, yaw, roll]
    }

    fn normalize(a: f64) -> f64 {
        let a = a.rem_euclid(360.0);
        if a > 180.0 {
            a - 360.0
        } else {
            a
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn no_load(_: &str) -> Option<String> {
        None
    }

    const SCENE: &str = "%YAML 1.1
%TAG !u! tag:unity3d.com,2011:
--- !u!29 &1
OcclusionCullingSettings:
  m_ObjectHideFlags: 0
--- !u!1 &100
GameObject:
  m_ObjectHideFlags: 0
  serializedVersion: 6
  m_Component:
  - component: {fileID: 101}
  - component: {fileID: 102}
  - component: {fileID: 103}
  - component: {fileID: 104}
  m_Layer: 0
  m_Name: Floor
  m_IsActive: 1
--- !u!4 &101
Transform:
  m_GameObject: {fileID: 100}
  serializedVersion: 2
  m_LocalRotation: {x: 0, y: 0.7071068, z: 0, w: 0.7071068}
  m_LocalPosition: {x: 1, y: 2, z: 3}
  m_LocalScale: {x: 10, y: 1, z: 10}
  m_Children:
  - {fileID: 201}
  m_Father: {fileID: 0}
  m_LocalEulerAnglesHint: {x: 0, y: 90, z: 0}
--- !u!33 &102
MeshFilter:
  m_GameObject: {fileID: 100}
  m_Mesh: {fileID: 10202, guid: 0000000000000000e000000000000000, type: 0}
--- !u!23 &103
MeshRenderer:
  m_GameObject: {fileID: 100}
  m_Materials:
  - {fileID: 2100000, guid: bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb, type: 2}
--- !u!65 &104
BoxCollider:
  m_GameObject: {fileID: 100}
  m_IsTrigger: 0
  serializedVersion: 3
  m_Size: {x: 1, y: 1, z: 1}
  m_Center: {x: 0, y: 0, z: 0}
--- !u!1 &200
GameObject:
  m_Component:
  - component: {fileID: 201}
  - component: {fileID: 202}
  m_Name: Sun
  m_IsActive: 0
--- !u!4 &201
Transform:
  m_GameObject: {fileID: 200}
  m_LocalRotation: {x: 0.40821788, y: -0.23456968, z: 0.10938163, w: 0.8754261}
  m_LocalPosition: {x: 0, y: 3, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Father: {fileID: 101}
--- !u!108 &202
Light:
  m_GameObject: {fileID: 200}
  serializedVersion: 10
  m_Type: 1
--- !u!1001 &300
PrefabInstance:
  m_ObjectHideFlags: 0
  serializedVersion: 2
  m_Modification:
    serializedVersion: 3
    m_TransformParent: {fileID: 101}
    m_Modifications:
    - target: {fileID: 9001, guid: dddddddddddddddddddddddddddddddd, type: 3}
      propertyPath: m_LocalPosition.x
      value: 5
      objectReference: {fileID: 0}
    - target: {fileID: 9000, guid: dddddddddddddddddddddddddddddddd, type: 3}
      propertyPath: m_Name
      value: Rock (1)
      objectReference: {fileID: 0}
    m_RemovedComponents: []
  m_SourcePrefab: {fileID: 100100000, guid: dddddddddddddddddddddddddddddddd, type: 3}
--- !u!4 &301 stripped
Transform:
  m_CorrespondingSourceObject: {fileID: 9003, guid: dddddddddddddddddddddddddddddddd, type: 3}
  m_PrefabInstance: {fileID: 300}
--- !u!1 &400
GameObject:
  m_Component:
  - component: {fileID: 401}
  m_Name: Added To Prefab
--- !u!4 &401
Transform:
  m_GameObject: {fileID: 400}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Father: {fileID: 301}
--- !u!1001 &500
PrefabInstance:
  m_Modification:
    m_TransformParent: {fileID: 0}
    m_Modifications:
    - target: {fileID: -8679921383154817045, guid: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, type: 3}
      propertyPath: m_LocalPosition.z
      value: -4
      objectReference: {fileID: 0}
    - target: {fileID: -8679921383154817045, guid: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, type: 3}
      propertyPath: m_LocalRotation.w
      value: 1
      objectReference: {fileID: 0}
    - target: {fileID: 919132149155446097, guid: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, type: 3}
      propertyPath: m_Name
      value: Tree
      objectReference: {fileID: 0}
  m_SourcePrefab: {fileID: 100100000, guid: aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa, type: 3}
";

    const ROCK_PREFAB: &str = "%YAML 1.1
--- !u!1 &9000
GameObject:
  m_Component:
  - component: {fileID: 9001}
  m_Name: Rock
  m_IsActive: 1
--- !u!4 &9001
Transform:
  m_GameObject: {fileID: 9000}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Father: {fileID: 0}
--- !u!1 &9002
GameObject:
  m_Component:
  - component: {fileID: 9003}
  - component: {fileID: 9004}
  m_Name: Mesh
--- !u!4 &9003
Transform:
  m_GameObject: {fileID: 9002}
  m_LocalRotation: {x: 0, y: 0, z: 0, w: 1}
  m_LocalPosition: {x: 0, y: 0.5, z: 0}
  m_LocalScale: {x: 1, y: 1, z: 1}
  m_Father: {fileID: 9001}
--- !u!33 &9004
MeshFilter:
  m_GameObject: {fileID: 9002}
  m_Mesh: {fileID: 4300000, guid: cccccccccccccccccccccccccccccccc, type: 3}
";

    fn find<'a>(s: &'a Scene, name: &str) -> &'a Object {
        s.objects.iter().find(|o| o.name == name).unwrap_or_else(|| panic!("{name} in {:#?}", s.objects))
    }

    #[test]
    fn objects_and_hierarchy() {
        let s = read(SCENE, &mut no_load);
        let floor = find(&s, "Floor");
        assert_eq!(floor.id, "100");
        assert_eq!(floor.parent, None);
        assert_eq!(floor.position, [1.0, 2.0, 3.0]);
        assert_eq!(floor.scale, [10.0, 1.0, 10.0]);
        assert_eq!(floor.euler, [0.0, 90.0, 0.0]);
        assert_eq!(floor.mesh, Some(ObjectRef { file_id: 10202, guid: "0000000000000000e000000000000000".into() }));
        assert_eq!(floor.materials.len(), 1);
        assert_eq!(floor.components, ["MeshFilter", "MeshRenderer", "BoxCollider"]);
        assert!(matches!(floor.colliders[0], Collider::Box { size: [1.0, 1.0, 1.0], trigger: false, .. }));

        let sun = find(&s, "Sun");
        assert_eq!(sun.parent.as_deref(), Some("100"));
        assert_eq!(sun.light, Some(1));
        assert!(!sun.active);
    }

    #[test]
    fn prefab_instances() {
        // Not readable: one object standing for the instance, with the root's overrides.
        let s = read(SCENE, &mut no_load);
        let rock = find(&s, "Rock (1)");
        assert_eq!(rock.id, "300");
        assert_eq!(rock.parent.as_deref(), Some("100"));
        assert_eq!(rock.prefab, Some(PrefabLink { guid: "d".repeat(32), expanded: false }));
        assert_eq!(rock.position, [5.0, 0.0, 0.0]);
        assert_eq!(find(&s, "Added To Prefab").parent.as_deref(), Some("300"));
        let tree = find(&s, "Tree");
        assert_eq!(tree.position, [0.0, 0.0, -4.0]);
        assert_eq!(tree.mesh.as_ref().unwrap().guid, "a".repeat(32));

        // Readable: its objects, grouped under the instance root.
        let mut load = |guid: &str| (guid == "d".repeat(32)).then(|| ROCK_PREFAB.to_string());
        let s = read(SCENE, &mut load);
        let rock = find(&s, "Rock (1)");
        assert_eq!(rock.id, "300/9000");
        assert_eq!(rock.parent.as_deref(), Some("100"));
        assert_eq!(rock.position, [5.0, 0.0, 0.0]);
        assert_eq!(rock.prefab, Some(PrefabLink { guid: "d".repeat(32), expanded: true }));
        assert_eq!(rock.instance.as_deref(), Some("300/9000"));
        let mesh = find(&s, "Mesh");
        assert_eq!(mesh.parent.as_deref(), Some("300/9000"));
        assert_eq!(mesh.instance.as_deref(), Some("300/9000"));
        assert_eq!(mesh.mesh.as_ref().unwrap().guid, "c".repeat(32));
        // Added below the prefab's "Mesh" transform (stripped 301 → source 9003).
        assert_eq!(find(&s, "Added To Prefab").parent.as_deref(), Some("300/9002"));
    }

    #[test]
    fn prefab_cycles_stop() {
        let looping = format!(
            "--- !u!1001 &1\nPrefabInstance:\n  m_Modification:\n    m_TransformParent: {{fileID: 0}}\n    m_Modifications: []\n  m_SourcePrefab: {{fileID: 100100000, guid: {g}, type: 3}}\n",
            g = "e".repeat(32)
        );
        let text = looping.clone();
        let s = read(&looping, &mut |_| Some(text.clone()));
        assert!(!s.objects.is_empty());
    }

    /// Rows of Unreal's FRotationMatrix for a rotator: where local X, Y, Z end up.
    fn rotator_axes([pitch, yaw, roll]: [f64; 3]) -> [[f64; 3]; 3] {
        let (sp, cp) = pitch.to_radians().sin_cos();
        let (sy, cy) = yaw.to_radians().sin_cos();
        let (sr, cr) = roll.to_radians().sin_cos();
        [
            [cp * cy, cp * sy, sp],
            [sr * sp * cy - cr * sy, sr * sp * sy + cr * cy, -sr * cp],
            [-(cr * sp * cy + sr * sy), cy * sr - cr * sp * sy, cr * cp],
        ]
    }

    fn rotate(q: [f64; 4], v: [f64; 3]) -> [f64; 3] {
        let [x, y, z, w] = q;
        let u = [x, y, z];
        let cross = |a: [f64; 3], b: [f64; 3]| [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]];
        let t = cross(u, v).map(|c| 2.0 * c);
        let c = cross(u, t);
        [v[0] + w * t[0] + c[0], v[1] + w * t[1] + c[1], v[2] + w * t[2] + c[2]]
    }

    #[test]
    fn rotation_matches_unreal_axes() {
        let samples = [
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 0.7071068, 0.0, 0.7071068],
            [0.40821788, -0.23456968, 0.10938163, 0.8754261],
            [0.7071068, 0.0, 0.0, 0.7071068],
            [0.1, 0.2, 0.3, 0.927],
            [-0.5, 0.5, 0.5, 0.5],
        ];
        for q in samples {
            let len = q.iter().map(|v| v * v).sum::<f64>().sqrt();
            let q = q.map(|v| v / len);
            let axes = rotator_axes(to_unreal::rotation(q));
            // Unreal's X, Y, Z are Unity's Z, X, Y; positions map the same way.
            let unity_axes = [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]];
            for (axis, unity) in axes.iter().zip(unity_axes) {
                let expected = to_unreal::position(rotate(q, unity)).map(|v| v / 100.0);
                for i in 0..3 {
                    assert!((axis[i] - expected[i]).abs() < 1e-4, "q {q:?}: {axis:?} vs {expected:?}");
                }
            }
        }
    }

    #[test]
    fn yaml_helpers() {
        assert_eq!(unquote("'It''s'"), "It's");
        assert_eq!(items("  m_Materials: []\n", "m_Materials"), Vec::<String>::new());
        assert_eq!(file_ref("{fileID: 0}"), None);
        assert_eq!(file_ref_local("{fileID: -5}"), Some(-5));
    }
}
