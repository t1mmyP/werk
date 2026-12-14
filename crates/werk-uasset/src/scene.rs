//! The actors placed in a level (`.umap`): what they are, where they are and
//! which assets they use. Enough for an outliner-like list and a bounding-box
//! view; mesh geometry is not read, only the bounds stored in mesh assets.
//!
//! Unreal only saves values that differ from the class defaults, so a missing
//! transform means identity, and components of Blueprint actors may have to
//! take their mesh from the Blueprint (see [`Scene::apply_blueprint`]).

use serde::Serialize;

use crate::props::{Property, Value};
use crate::{AssetInfo, Object};

/// What kind of thing an actor is, for grouping and filtering.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Category {
    Geometry,
    Character,
    Light,
    Camera,
    Effect,
    Audio,
    Volume,
    Gameplay,
    Environment,
    Brush,
    Group,
    Other,
    /// Level bookkeeping the editor's outliner does not show (WorldSettings, …).
    Internal,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Scene {
    pub actors: Vec<Actor>,
    /// Blueprint packages the actors are instances of, sorted.
    pub blueprints: Vec<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Actor {
    /// Object path in the level, e.g. `Main:PersistentLevel.Floor_0`.
    pub id: String,
    /// Name as the outliner shows it (`ActorLabel`), else the object name.
    pub name: String,
    pub class: String,
    /// Package of the Blueprint this actor is an instance of.
    pub blueprint: Option<String>,
    pub category: Category,
    /// Outliner folder, e.g. `Lighting/Sky`.
    pub folder: Option<String>,
    /// Hidden in the editor.
    pub hidden: bool,
    /// Counted for the level's bounds; false for sky spheres and the like.
    pub in_bounds: bool,
    /// Id of the root component.
    pub root: Option<String>,
    pub components: Vec<Component>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Component {
    /// Object path, e.g. `Main:PersistentLevel.Floor_0.StaticMeshComponent0`.
    pub id: String,
    pub name: String,
    pub class: String,
    /// Component this one is attached to; `None` for the root.
    pub parent: Option<String>,
    /// Relative to the parent, in Unreal units (cm, Z up).
    pub location: [f64; 3],
    /// Pitch, yaw, roll in degrees.
    pub rotation: [f64; 3],
    pub scale: [f64; 3],
    /// Static or skeletal mesh, as object path (`/Game/Props/SM_Chair.SM_Chair`).
    pub mesh: Option<String>,
    /// Override materials, by slot; `None` where the mesh's own material is used.
    pub materials: Vec<Option<String>>,
    /// Size of shape components, brushes and volumes.
    pub shape: Option<Shape>,
    pub visible: bool,
    /// Which fields this level saved itself; the rest come from class defaults.
    #[serde(skip)]
    set: Set,
}

#[derive(Debug, Clone, Copy, Default)]
struct Set {
    location: bool,
    rotation: bool,
    scale: bool,
    parent: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(tag = "kind", rename_all = "lowercase", rename_all_fields = "camelCase")]
pub enum Shape {
    Box { extent: [f64; 3] },
    Sphere { radius: f64 },
    Capsule { radius: f64, half_height: f64 },
}

/// Axis-aligned bounds of a mesh, in its own space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bounds {
    pub origin: [f64; 3],
    pub extent: [f64; 3],
}

impl Component {
    /// A component placed by someone else's reader (Unity scenes): every
    /// transform value counts as set, nothing comes from class defaults.
    #[allow(clippy::too_many_arguments)]
    pub fn placed(
        id: String,
        name: String,
        class: String,
        parent: Option<String>,
        location: [f64; 3],
        rotation: [f64; 3],
        scale: [f64; 3],
    ) -> Component {
        Component {
            id,
            name,
            class,
            parent,
            location,
            rotation,
            scale,
            mesh: None,
            materials: Vec::new(),
            shape: None,
            visible: true,
            set: Set { location: true, rotation: true, scale: true, parent: true },
        }
    }
}

impl Scene {
    /// Reads the actors of a level. `None` when the package is not a level.
    pub fn read(info: &AssetInfo) -> Option<Scene> {
        let levels: Vec<&str> = info.objects.iter().filter(|o| o.class == "Level").map(|o| o.path.as_str()).collect();
        if levels.is_empty() {
            return None;
        }
        let mut actors = Vec::new();
        for o in &info.objects {
            if !parent_path(&o.path).is_some_and(|p| levels.contains(&p)) {
                continue;
            }
            let children: Vec<&Object> =
                info.objects.iter().filter(|c| parent_path(&c.path) == Some(o.path.as_str())).collect();
            let tree = o.tree.as_deref().unwrap_or(&[]);
            let components: Vec<Component> =
                children.iter().filter(|c| is_component(&c.class)).map(|c| component(c)).collect();
            if components.is_empty() && get(tree, "RootComponent").is_none() && !is_known_actor(&o.class) {
                continue; // Model, Polys, … – level data, not an actor
            }
            let mut actor = Actor {
                id: o.path.clone(),
                name: match get(tree, "ActorLabel") {
                    Some(Value::Str(s)) if !s.is_empty() => s.clone(),
                    _ => last_segment(&o.path).to_string(),
                },
                class: o.class.clone(),
                blueprint: blueprint_package(&o.class_path),
                category: Category::Other,
                folder: match get(tree, "FolderPath") {
                    Some(Value::Name(n) | Value::Str(n)) if !n.is_empty() && n != "None" => Some(n.clone()),
                    _ => None,
                },
                hidden: get_bool(tree, "bHidden").unwrap_or(false),
                in_bounds: get_bool(tree, "bRelevantForLevelBounds").unwrap_or(true),
                root: object(tree, "RootComponent"),
                components,
            };
            // Brushes and brush volumes: the builder holds the size.
            if let Some(size) = object(tree, "BrushBuilder").and_then(|b| brush_size(info, &b)) {
                let root = actor.root.clone();
                if let Some(c) =
                    actor.components.iter_mut().find(|c| Some(&c.id) == root.as_ref() || c.class == "BrushComponent")
                {
                    c.shape = Some(Shape::Box { extent: size });
                }
            }
            fix_root(&mut actor);
            actor.category = categorize(&actor);
            actors.push(actor);
        }
        actors.sort_by(|a, b| natural_cmp(&a.name, &b.name));
        let mut blueprints: Vec<String> = actors.iter().filter_map(|a| a.blueprint.clone()).collect();
        blueprints.sort();
        blueprints.dedup();
        Some(Scene { actors, blueprints })
    }

    /// Fills in what instances of a Blueprint did not save themselves: meshes,
    /// materials and transforms of the components the Blueprint adds, from its
    /// component templates. Call with the Blueprint package read by [`crate::read`].
    pub fn apply_blueprint(&mut self, package: &str, info: &AssetInfo) {
        let templates: Vec<Component> = info.objects.iter().filter(|o| is_component(&o.class)).map(component).collect();
        if templates.is_empty() {
            return;
        }
        for actor in self.actors.iter_mut().filter(|a| a.blueprint.as_deref() == Some(package)) {
            for c in &mut actor.components {
                // Components added in the Blueprint editor are saved as
                // `<Name>_GEN_VARIABLE`, inherited native ones below the CDO.
                let gen = format!("{}_GEN_VARIABLE", c.name);
                let Some(t) = templates
                    .iter()
                    .find(|t| t.name == gen)
                    .or_else(|| templates.iter().find(|t| t.name == c.name && t.id.contains("Default__")))
                else {
                    continue;
                };
                if c.mesh.is_none() {
                    c.mesh = t.mesh.clone();
                }
                if c.materials.is_empty() {
                    c.materials = t.materials.clone();
                }
                if c.shape.is_none() {
                    c.shape = t.shape;
                }
                if !c.set.location {
                    c.location = t.location;
                }
                if !c.set.rotation {
                    c.rotation = t.rotation;
                }
                if !c.set.scale {
                    c.scale = t.scale;
                }
            }
            actor.category = categorize(actor);
        }
    }

    /// Override material object paths used by any actor, sorted.
    pub fn materials(&self) -> Vec<String> {
        let mut out: Vec<String> = self
            .actors
            .iter()
            .flat_map(|a| a.components.iter().flat_map(|c| c.materials.iter().flatten().cloned()))
            .collect();
        out.sort();
        out.dedup();
        out
    }

    /// Mesh object paths used by any actor, sorted.
    pub fn meshes(&self) -> Vec<String> {
        let mut out: Vec<String> =
            self.actors.iter().flat_map(|a| a.components.iter().filter_map(|c| c.mesh.clone())).collect();
        out.sort();
        out.dedup();
        out
    }
}

/// Bounds of a static or skeletal mesh asset, as stored by the editor.
pub fn mesh_bounds(info: &AssetInfo) -> Option<Bounds> {
    let mesh = info.objects.iter().find(|o| matches!(o.class.as_str(), "StaticMesh" | "SkeletalMesh"))?;
    let tree = mesh.tree.as_deref()?;
    let bounds = ["ExtendedBounds", "ImportedBounds"].iter().find_map(|n| match get(tree, n) {
        Some(Value::Struct(f)) => Some(f.as_slice()),
        _ => None,
    })?;
    let extent = get(bounds, "BoxExtent").and_then(|v| triple(v, ["X", "Y", "Z"]))?;
    let origin = get(bounds, "Origin").and_then(|v| triple(v, ["X", "Y", "Z"])).unwrap_or([0.0; 3]);
    Some(Bounds { origin, extent })
}

fn component(o: &Object) -> Component {
    let tree = o.tree.as_deref().unwrap_or(&[]);
    let location = get(tree, "RelativeLocation").and_then(|v| triple(v, ["X", "Y", "Z"]));
    let rotation = get(tree, "RelativeRotation").and_then(|v| triple(v, ["Pitch", "Yaw", "Roll"]));
    let scale = get(tree, "RelativeScale3D").and_then(|v| triple(v, ["X", "Y", "Z"]));
    let parent = object(tree, "AttachParent");
    let mesh = object(tree, "StaticMesh")
        .or_else(|| object(tree, "SkeletalMeshAsset"))
        .or_else(|| object(tree, "SkeletalMesh"));
    let materials = match get(tree, "OverrideMaterials") {
        Some(Value::Array(items)) => items
            .iter()
            .map(|v| match v {
                Value::Object(p) => p.clone(),
                _ => None,
            })
            .collect(),
        _ => Vec::new(),
    };
    Component {
        id: o.path.clone(),
        name: last_segment(&o.path).to_string(),
        class: o.class.clone(),
        set: Set {
            location: location.is_some(),
            rotation: rotation.is_some(),
            scale: scale.is_some(),
            parent: parent.is_some(),
        },
        parent,
        location: location.unwrap_or([0.0; 3]),
        rotation: rotation.unwrap_or([0.0; 3]),
        scale: scale.unwrap_or([1.0; 3]),
        mesh,
        materials,
        shape: shape(&o.class, tree),
        visible: get_bool(tree, "bVisible").unwrap_or(true),
    }
}

/// Sizes of the engine's shape components, with their class defaults.
fn shape(class: &str, tree: &[Property]) -> Option<Shape> {
    let f = |name: &str, default: f64| match get(tree, name) {
        Some(Value::Float(v)) => *v,
        _ => default,
    };
    match class {
        "BoxComponent" => Some(Shape::Box {
            extent: get(tree, "BoxExtent").and_then(|v| triple(v, ["X", "Y", "Z"])).unwrap_or([32.0; 3]),
        }),
        "SphereComponent" => Some(Shape::Sphere { radius: f("SphereRadius", 32.0) }),
        "CapsuleComponent" => {
            Some(Shape::Capsule { radius: f("CapsuleRadius", 22.0), half_height: f("CapsuleHalfHeight", 44.0) })
        }
        _ => None,
    }
}

/// Half size of a cube brush (`CubeBuilder`, default 200 × 200 × 200).
fn brush_size(info: &AssetInfo, builder: &str) -> Option<[f64; 3]> {
    let o = info.objects.iter().find(|o| o.path == builder)?;
    if o.class != "CubeBuilder" {
        return None;
    }
    let tree = o.tree.as_deref().unwrap_or(&[]);
    let f = |name: &str| match get(tree, name) {
        Some(Value::Float(v)) => *v,
        _ => 200.0,
    };
    Some([f("X") / 2.0, f("Y") / 2.0, f("Z") / 2.0])
}

/// The root may not be saved (set by the constructor); then it is the scene
/// component nothing else in the actor is attached below.
fn fix_root(actor: &mut Actor) {
    if actor.root.as_ref().is_some_and(|r| actor.components.iter().any(|c| &c.id == r)) {
        return;
    }
    actor.root = actor.components.iter().find(|c| !c.set.parent && is_scene_component(&c.class)).map(|c| c.id.clone());
}

fn categorize(actor: &Actor) -> Category {
    let class = actor.class.as_str();
    let has = |pred: &dyn Fn(&str) -> bool| actor.components.iter().any(|c| pred(&c.class));
    let mesh_count = actor.components.iter().filter(|c| c.mesh.is_some()).count();

    if INTERNAL.contains(&class) {
        return Category::Internal;
    }
    if class.contains("Light") && !class.contains("Lightmass") || has(&|c| c.ends_with("LightComponent")) {
        return Category::Light;
    }
    if class.contains("Camera") || has(&|c| c.contains("CameraComponent")) {
        return Category::Camera;
    }
    if class.ends_with("Volume") || class.starts_with("Trigger") || class == "NavModifierVolume" {
        return Category::Volume;
    }
    if class == "Brush" {
        return Category::Brush;
    }
    if ENVIRONMENT.iter().any(|e| class.starts_with(e)) || has(&|c| c.starts_with("Landscape")) {
        return Category::Environment;
    }
    if class.contains("Niagara")
        || class.contains("Emitter")
        || class.contains("Decal")
        || has(&|c| c.starts_with("Niagara") || c == "ParticleSystemComponent" || c == "DecalComponent")
    {
        return Category::Effect;
    }
    if class == "AmbientSound" || has(&|c| c == "AudioComponent") && mesh_count == 0 {
        return Category::Audio;
    }
    if class.contains("Character")
        || class.contains("Pawn")
        || class == "SkeletalMeshActor"
        || has(&|c| c == "SkeletalMeshComponent" || c.contains("CharacterMovement"))
    {
        return Category::Character;
    }
    if mesh_count > 0 || has(&|c| c.ends_with("StaticMeshComponent")) {
        // A mesh left out of the level bounds is a sky sphere or backdrop.
        return if actor.in_bounds { Category::Geometry } else { Category::Environment };
    }
    if GAMEPLAY.contains(&class) || actor.blueprint.is_some() {
        return Category::Gameplay;
    }
    if class == "GroupActor" || class == "Actor" || class == "LevelInstance" {
        return Category::Group;
    }
    Category::Other
}

const INTERNAL: &[&str] = &[
    "WorldSettings",
    "LevelScriptActor",
    "DefaultPhysicsVolume",
    "GameplayDebuggerPlayerManager",
    "LevelBounds",
    "AbstractNavData",
    "WorldDataLayers",
    "WorldPartitionMiniMap",
    "ChaosDebugDrawActor",
];
const ENVIRONMENT: &[&str] = &[
    "SkyAtmosphere",
    "ExponentialHeightFog",
    "AtmosphericFog",
    "VolumetricCloud",
    "Landscape",
    "InstancedFoliageActor",
    "WaterBody",
    "HDRIBackdrop",
    "SunSky",
];
const GAMEPLAY: &[&str] =
    &["PlayerStart", "TargetPoint", "Note", "LevelSequenceActor", "NavigationData", "RecastNavMesh"];

fn is_known_actor(class: &str) -> bool {
    INTERNAL.contains(&class) || GAMEPLAY.contains(&class) || class.ends_with("Actor")
}

fn is_component(class: &str) -> bool {
    class.ends_with("Component") || class.ends_with("Component_C")
}

fn is_scene_component(class: &str) -> bool {
    !matches!(class, "CharacterMovementComponent" | "FloatingPawnMovement" | "InputComponent")
        && !class.ends_with("MovementComponent")
}

/// `/Game/BP_Door.BP_Door_C` → `/Game/BP_Door`; `None` for native classes.
fn blueprint_package(class_path: &str) -> Option<String> {
    if class_path.starts_with("/Script/") || !class_path.ends_with("_C") {
        return None;
    }
    class_path.split('.').next().filter(|p| p.starts_with('/')).map(str::to_string)
}

/// `Main:PersistentLevel.Floor_0` → `Main:PersistentLevel`.
fn parent_path(path: &str) -> Option<&str> {
    path.rfind(['.', ':']).map(|i| &path[..i])
}

fn last_segment(path: &str) -> &str {
    path.rsplit(['.', ':']).next().unwrap_or(path)
}

fn get<'a>(tree: &'a [Property], name: &str) -> Option<&'a Value> {
    tree.iter().find(|p| p.name == name && p.index == 0).map(|p| &p.value)
}

fn get_bool(tree: &[Property], name: &str) -> Option<bool> {
    match get(tree, name) {
        Some(Value::Bool(b)) => Some(*b),
        _ => None,
    }
}

fn object(tree: &[Property], name: &str) -> Option<String> {
    match get(tree, name) {
        Some(Value::Object(p)) => p.clone(),
        Some(Value::Native(p) | Value::Str(p)) if p.starts_with('/') => Some(p.clone()),
        _ => None,
    }
}

/// Reads `(X=1,Y=2,Z=3)` as written for native vector and rotator structs.
fn triple(v: &Value, keys: [&str; 3]) -> Option<[f64; 3]> {
    let s = match v {
        Value::Native(s) => s.as_str(),
        Value::Struct(fields) => {
            let mut out = [0.0; 3];
            for (i, k) in keys.iter().enumerate() {
                out[i] = match get(fields, k)? {
                    Value::Float(f) => *f,
                    _ => return None,
                };
            }
            return Some(out);
        }
        _ => return None,
    };
    let inner = s.strip_prefix('(')?.strip_suffix(')')?;
    let mut out = [0.0; 3];
    let mut found = 0;
    for part in inner.split(',') {
        let (k, val) = part.split_once('=')?;
        if let Some(i) = keys.iter().position(|key| *key == k.trim()) {
            out[i] = val.trim().parse().ok()?;
            found += 1;
        }
    }
    (found == 3).then_some(out)
}

/// Compares names so that `Sphere2` sorts before `Sphere10`.
fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let key = |s: &str| {
        let digits = s.len() - s.trim_end_matches(|c: char| c.is_ascii_digit()).len();
        let (head, num) = s.split_at(s.len() - digits);
        (head.to_lowercase(), num.parse::<u64>().unwrap_or(0))
    };
    key(a).cmp(&key(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_vectors() {
        let v = Value::Native("(X=-90,Y=110.5,Z=20)".into());
        assert_eq!(triple(&v, ["X", "Y", "Z"]), Some([-90.0, 110.5, 20.0]));
        let r = Value::Native("(Pitch=-49.5,Yaw=-10,Roll=112)".into());
        assert_eq!(triple(&r, ["Pitch", "Yaw", "Roll"]), Some([-49.5, -10.0, 112.0]));
        assert_eq!(triple(&v, ["Pitch", "Yaw", "Roll"]), None);
    }

    #[test]
    fn blueprint_packages() {
        assert_eq!(blueprint_package("/Game/BP_Door.BP_Door_C").as_deref(), Some("/Game/BP_Door"));
        assert_eq!(blueprint_package("/Script/Engine.StaticMeshActor"), None);
    }

    #[test]
    fn sorts_naturally() {
        let mut v = vec!["Sphere10", "Sphere2", "sphere", "Cube"];
        v.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(v, ["Cube", "sphere", "Sphere2", "Sphere10"]);
    }
}
