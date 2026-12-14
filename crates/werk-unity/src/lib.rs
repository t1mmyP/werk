//! Reads Unity project files without the editor.
//!
//! Unity gives every file a GUID, stored next to it in `<file>.meta`. Text
//! assets (scenes, prefabs, materials, animator controllers, …) are YAML
//! documents that point at other files as `{fileID: …, guid: …, type: …}`.
//! That is enough to know what a file uses, without a full YAML parser:
//!
//! - [`yaml`]: the GUID of a `.meta` file, the references in a text asset and
//!   its YAML documents (`--- !u!<class> &<fileID>`).
//! - [`index`]: Unity projects in a folder and a GUID → file index over their
//!   `.meta` files (`Assets/`, local `Packages/`, and the downloaded packages
//!   in `Library/PackageCache`).
//! - [`scene`]: the objects of a scene or prefab, prefab instances expanded,
//!   and the conversion to Unreal's axes and units.
//!
//! Everything here only reads; unreadable files are skipped, never a panic.

pub mod index;
pub mod scene;
pub mod yaml;

pub use index::{find_projects, GuidIndex, Location};
pub use yaml::{documents, is_builtin, is_text, meta_guid, references, Document, Reference};

/// Extensions of the text assets Unity writes as YAML (with "Asset
/// Serialization: Force Text", the default) or as JSON that names GUIDs
/// (Shader Graph, VFX Graph, assembly definitions). Lowercase.
pub const TEXT_ASSET_EXTS: &[&str] = &[
    "unity",
    "prefab",
    "mat",
    "asset",
    "controller",
    "overridecontroller",
    "anim",
    "mask",
    "physicmaterial",
    "physicsmaterial2d",
    "rendertexture",
    "lighting",
    "spriteatlas",
    "spriteatlasv2",
    "playable",
    "signal",
    "terrainlayer",
    "mixer",
    "flare",
    "guiskin",
    "fontsettings",
    "cubemap",
    "brush",
    "preset",
    "giparams",
    "shadergraph",
    "shadersubgraph",
    "vfx",
    "vfxoperator",
    "vfxblock",
    "asmdef",
    "asmref",
];

fn ext_of(path: &str) -> String {
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

/// A Unity text asset whose references can be read, by its extension.
pub fn is_text_asset(path: &str) -> bool {
    TEXT_ASSET_EXTS.contains(&ext_of(path).as_str())
}

/// A `.meta` file; it holds the import settings of the file next to it, which
/// can reference other files too (a model's remapped materials, for example).
pub fn is_meta(path: &str) -> bool {
    ext_of(path) == "meta"
}

/// The file a `.meta` file belongs to: `Rock.fbx.meta` → `Rock.fbx`.
pub fn meta_target(path: &str) -> Option<&str> {
    path.strip_suffix(".meta").filter(|p| !p.is_empty() && !p.ends_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn kinds() {
        assert!(is_text_asset("Assets/Scenes/Main.unity"));
        assert!(is_text_asset("Assets/M_Rock.MAT"));
        assert!(!is_text_asset("Assets/Rock.fbx"));
        assert!(is_meta("Assets/Rock.fbx.meta"));
        assert_eq!(meta_target("Assets/Rock.fbx.meta"), Some("Assets/Rock.fbx"));
        assert_eq!(meta_target(".meta"), None);
    }
}
