//! Reads Unreal Engine editor packages (`.uasset` / `.umap`) without the engine.
//!
//! Stage 1 of `docs/plans/unreal-asset-diff.md`: the package header, the
//! objects it contains, the packages it references and the embedded editor
//! thumbnail. Everything here only reads; unknown or broken files produce an
//! [`Error`] (or a warning on [`AssetInfo`]) and never panic.

mod diff;
mod objects;
mod package;
mod reader;
mod thumbnail;

use serde::Serialize;

pub use diff::{compare, AssetDiff, Change, ChangeStatus};
pub use package::Summary;
pub use thumbnail::{ImageFormat, Thumbnail};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not an Unreal package")]
    NotAPackage,
    #[error("unsupported package: {0}")]
    Unsupported(String),
    #[error("damaged package: {0}")]
    Malformed(String),
    #[error("damaged package: unexpected end of file")]
    Truncated,
}

pub type Result<T> = std::result::Result<T, Error>;

/// One object stored in the package (an export).
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Object {
    /// Path below the package, e.g. `BP_Door:EventGraph.K2Node_CallFunction_3`.
    pub path: String,
    /// Class name without package, e.g. `K2Node_CallFunction`.
    pub class: String,
}

/// Everything stage 1 reads from a package.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AssetInfo {
    /// Class of the main asset (`Blueprint`, `Material`, `World`, …), if found.
    pub asset_class: Option<String>,
    pub asset_name: Option<String>,
    /// Engine build that saved the file, e.g. `5.3.2-29314046+++UE5+Release-5.3`.
    pub saved_by: Option<String>,
    pub file_version_ue4: i32,
    /// 0 for packages saved before UE5.
    pub file_version_ue5: i32,
    pub objects: Vec<Object>,
    /// Other packages this one references (`/Game/…`, `/Script/Engine`, …), sorted.
    pub references: Vec<String>,
    #[serde(skip)]
    pub thumbnail: Option<Thumbnail>,
    /// Parts that could not be read; what is present is still valid.
    pub warnings: Vec<String>,
}

/// Reads a package. Fails only if the header itself cannot be read; later
/// sections that fail are reported in [`AssetInfo::warnings`].
pub fn read(data: &[u8]) -> Result<AssetInfo> {
    let summary = Summary::read(data)?;
    let mut warnings = Vec::new();

    let thumbnails = thumbnail::read(data, summary.thumbnail_offset).unwrap_or_else(|e| {
        warnings.push(format!("thumbnail: {e}"));
        Vec::new()
    });

    let tables = objects::Names::read(data, &summary).and_then(|names| {
        let imports = objects::read_imports(data, &summary, &names)?;
        let exports = objects::read_exports(data, &summary, &names)?;
        Ok((imports, exports))
    });
    let (imports, exports) = tables.unwrap_or_else(|e| {
        warnings.push(format!("object tables: {e}"));
        (Vec::new(), Vec::new())
    });

    let res = objects::Resolver { imports: &imports, exports: &exports };
    let objects: Vec<Object> = exports
        .iter()
        .enumerate()
        .map(|(i, e)| Object {
            path: res.path(i as i32 + 1),
            class: res.name(e.class).unwrap_or("Class").to_string(),
        })
        .collect();

    let main = main_export(&exports);
    let asset_class = main.map(|i| objects[i].class.clone());
    let asset_name = main.map(|i| exports[i].name.clone());

    let mut references: Vec<String> = imports
        .iter()
        .filter(|i| i.outer == 0 && i.class_name == "Package")
        .map(|i| i.name.clone())
        .collect();
    references.sort();
    references.dedup();

    // Prefer the thumbnail of the main asset; packages rarely have more than one.
    let thumbnail = match &asset_name {
        Some(name) => thumbnails.iter().position(|t| &t.object_path == name).unwrap_or(0),
        None => 0,
    };
    let thumbnail = thumbnails.into_iter().nth(thumbnail);

    Ok(AssetInfo {
        asset_class,
        asset_name,
        saved_by: summary.saved_by,
        file_version_ue4: summary.ue4,
        file_version_ue5: summary.ue5,
        objects,
        references,
        thumbnail,
        warnings,
    })
}

/// The export that is "the asset": flagged `bIsAsset`, else the first top-level object
/// that is not a class default object or generated class.
fn main_export(exports: &[objects::Export]) -> Option<usize> {
    exports.iter().position(|e| e.is_asset).or_else(|| {
        exports
            .iter()
            .position(|e| e.outer == 0 && !e.name.starts_with("Default__") && e.serial_size > 0)
    })
}
