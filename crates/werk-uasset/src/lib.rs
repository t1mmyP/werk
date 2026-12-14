//! Reads Unreal Engine editor packages (`.uasset` / `.umap`) without the engine.
//!
//! Stage 1 of `docs/plans/unreal-asset-diff.md`: the package header, the
//! objects it contains, the packages it references and the embedded editor
//! thumbnail. Everything here only reads; unknown or broken files produce an
//! [`Error`] (or a warning on [`AssetInfo`]) and never panic.

mod diff;
mod graph;
mod material;
mod objects;
mod pins;
mod package;
mod props;
mod reader;
mod scene;
mod thumbnail;

use serde::Serialize;

pub use diff::{compare, AssetDiff, Change, ChangeStatus, ObjectPropertyChanges, ParameterChange, PropertyChange};
pub use graph::{DiffLink, DiffNode, Graph, GraphDiff, Link, Node, NodeKind, Pin};
pub use material::{MaterialParameter, ParameterKind};
pub use package::Summary;
pub use scene::{mesh_bounds, Actor, Bounds, Category, Component, Scene, Shape};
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
#[derive(Debug, Clone, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Object {
    /// Path below the package, e.g. `BP_Door:EventGraph.K2Node_CallFunction_3`.
    pub path: String,
    /// Class name without package, e.g. `K2Node_CallFunction`.
    pub class: String,
    /// Full path of the class, e.g. `/Script/Engine.StaticMeshActor` or
    /// `/Game/BP_Door.BP_Door_C` for a Blueprint class.
    #[serde(skip)]
    pub(crate) class_path: String,
    /// Tagged properties flattened to `(path, value)`, e.g.
    /// `("ScalarParameterValues[0].ParameterValue", "0.65")`.
    /// `None` when they could not be read.
    #[serde(skip)]
    pub properties: Option<Vec<(String, String)>>,
    /// The same properties as a typed tree, for building graphs.
    #[serde(skip)]
    pub(crate) tree: Option<Vec<props::Property>>,
    /// Blueprint graph nodes: their pins.
    #[serde(skip)]
    pub(crate) pins: Option<Vec<pins::RawPin>>,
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
    /// For material instances: parent and overridden parameters.
    pub material_parameters: Option<Vec<MaterialParameter>>,
    /// Node graphs: the material graph, or a Blueprint's graphs.
    #[serde(skip)]
    pub graphs: Vec<Graph>,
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
        Ok((names, imports, exports))
    });
    let (names, imports, exports) = match tables {
        Ok((n, i, e)) => (Some(n), i, e),
        Err(e) => {
            warnings.push(format!("object tables: {e}"));
            (None, Vec::new(), Vec::new())
        }
    };

    let res = objects::Resolver { imports: &imports, exports: &exports };
    let soft_paths = match &names {
        Some(n) => props::read_soft_paths(data, &summary, n).unwrap_or_else(|e| {
            warnings.push(format!("soft object paths: {e}"));
            Vec::new()
        }),
        None => Vec::new(),
    };
    let mut unreadable = 0;
    let objects: Vec<Object> = exports
        .iter()
        .enumerate()
        .map(|(i, e)| {
            let read = names.as_ref().and_then(|names| {
                let ctx = props::Ctx { names, res: &res, soft_paths: &soft_paths, ue5: summary.ue5 };
                let class = res.name(e.class).unwrap_or("");
                let read = read_properties(data, e, class, &ctx, summary.filter_editor_only());
                if read.is_none() && !props::fully_native(class) {
                    unreadable += 1;
                }
                read
            });
            let (tree, pins) = match read {
                Some((t, p)) => (Some(t), p),
                None => (None, None),
            };
            let properties = tree.as_ref().map(|t| {
                let mut flat = Vec::new();
                props::flatten(t, "", &mut flat);
                flat
            });
            Object {
                path: res.path(i as i32 + 1),
                class: res.name(e.class).unwrap_or("Class").to_string(),
                class_path: res.path(e.class),
                properties,
                tree,
                pins,
            }
        })
        .collect();
    if unreadable > 0 {
        warnings.push(format!("properties of {unreadable} object(s) could not be read"));
    }

    let main = main_export(&exports);
    let asset_class = main.map(|i| objects[i].class.clone());
    let asset_name = main.map(|i| exports[i].name.clone());

    let material_parameters = asset_class
        .as_deref()
        .filter(|c| material::is_material_instance(c))
        .map(|_| material::parameters(&objects));

    let graphs = match graph::material_graph(asset_class.as_deref(), asset_name.as_deref(), &objects) {
        Some(g) => vec![g],
        None => graph::blueprint_graphs(asset_name.as_deref(), &objects),
    };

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
        material_parameters,
        graphs,
        thumbnail,
        warnings,
    })
}

/// Reads and flattens the tagged properties of one export.
/// Reads the tagged properties of one export, and for graph nodes their pins.
fn read_properties(
    data: &[u8],
    e: &objects::Export,
    class: &str,
    ctx: &props::Ctx,
    filtered: bool,
) -> Option<(Vec<props::Property>, Option<Vec<pins::RawPin>>)> {
    if e.serial_size <= 0 {
        return Some((Vec::new(), None));
    }
    let end = e.serial_offset.checked_add(e.serial_size)?;
    if e.serial_offset < 0 || end as u64 > data.len() as u64 {
        return None;
    }
    let mut r = reader::Reader::new(&data[e.serial_offset as usize..end as usize]);
    let tree = props::read_object_of_class(&mut r, class, ctx).ok()?;
    let pins = if pins::has_pins(class) { pins::read_pins(&r, ctx, filtered) } else { None };
    Some((tree, pins))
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

/// The packages a package depends on, read from its header only (much cheaper
/// than [`read`], which also reads every object's properties).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PackageReferences {
    /// Hard references from the import table (`/Game/…`, `/Script/Engine`, …), sorted.
    pub hard: Vec<String>,
    /// Soft references (`TSoftObjectPtr`, level references), as package names, sorted.
    pub soft: Vec<String>,
}

pub fn references(data: &[u8]) -> Result<PackageReferences> {
    let summary = Summary::read(data)?;
    let names = objects::Names::read(data, &summary)?;
    let imports = objects::read_imports(data, &summary, &names)?;
    let mut hard: Vec<String> =
        imports.iter().filter(|i| i.outer == 0 && i.class_name == "Package").map(|i| i.name.clone()).collect();
    hard.sort();
    hard.dedup();
    let mut soft: Vec<String> = props::read_soft_paths(data, &summary, &names)
        .unwrap_or_default()
        .into_iter()
        .map(|p| p.split(['.', ':']).next().unwrap_or_default().to_string())
        .filter(|p| p.starts_with('/') && !hard.contains(p))
        .collect();
    soft.sort();
    soft.dedup();
    Ok(PackageReferences { hard, soft })
}

/// The editor thumbnails of a package, read from the header only (the
/// thumbnail table lies before the export data, so the first megabytes of a
/// big package are enough).
pub fn thumbnails(data: &[u8]) -> Result<Vec<Thumbnail>> {
    let summary = Summary::read(data)?;
    thumbnail::read(data, summary.thumbnail_offset)
}

/// Debugging aid: names, and every export with its class and raw serialized bytes.
#[doc(hidden)]
pub fn debug_exports(data: &[u8]) -> Result<(Vec<String>, Vec<(String, String, Vec<u8>)>)> {
    let summary = Summary::read(data)?;
    let names = objects::Names::read(data, &summary)?;
    let imports = objects::read_imports(data, &summary, &names)?;
    let exports = objects::read_exports(data, &summary, &names)?;
    let res = objects::Resolver { imports: &imports, exports: &exports };
    let mut out = Vec::new();
    for (i, e) in exports.iter().enumerate() {
        let start = e.serial_offset.max(0) as usize;
        let end = (start + e.serial_size.max(0) as usize).min(data.len());
        out.push((res.path(i as i32 + 1), res.name(e.class).unwrap_or("?").to_string(), data[start.min(end)..end].to_vec()));
    }
    Ok((names.all().to_vec(), out))
}

/// Debugging aid: why the properties of each export could not be read.
#[doc(hidden)]
pub fn debug_property_errors(data: &[u8]) -> Result<Vec<(String, String, String)>> {
    let summary = Summary::read(data)?;
    let names = objects::Names::read(data, &summary)?;
    let imports = objects::read_imports(data, &summary, &names)?;
    let exports = objects::read_exports(data, &summary, &names)?;
    let res = objects::Resolver { imports: &imports, exports: &exports };
    let soft_paths = props::read_soft_paths(data, &summary, &names)?;
    let ctx = props::Ctx { names: &names, res: &res, soft_paths: &soft_paths, ue5: summary.ue5 };
    let mut out = Vec::new();
    for (i, e) in exports.iter().enumerate() {
        if e.serial_size <= 0 {
            continue;
        }
        let start = e.serial_offset as usize;
        let end = start + e.serial_size as usize;
        let Some(bytes) = data.get(start..end) else { continue };
        let class = res.name(e.class).unwrap_or("");
        if props::fully_native(class) {
            continue;
        }
        if let Err(err) = props::read_object_of_class(&mut reader::Reader::new(bytes), class, &ctx) {
            out.push((res.path(i as i32 + 1), res.name(e.class).unwrap_or("?").to_string(), err.to_string()));
        }
    }
    Ok(out)
}

/// Debugging aid: pins of every graph node, `None` where they could not be read.
#[doc(hidden)]
pub fn debug_pins(data: &[u8]) -> Result<(i32, i32, Vec<(String, String, Option<Vec<String>>)>)> {
    let info = read(data)?;
    let out = info
        .objects
        .iter()
        .filter(|o| pins::has_pins(&o.class))
        .map(|o| {
            let pins = o.pins.as_ref().map(|ps| {
                ps.iter()
                    .map(|p| {
                        format!(
                            "{}{} [{}{}{}] {}{}{}{} -> {:?}",
                            if p.output { "OUT " } else { "IN  " },
                            p.name,
                            p.category,
                            if p.sub_category.is_empty() || p.sub_category == "None" { String::new() } else { format!("/{}", p.sub_category) },
                            p.sub_object.as_deref().map(|s| format!(" {s}")).unwrap_or_default(),
                            if p.friendly_name.is_empty() { String::new() } else { format!("\"{}\" ", p.friendly_name) },
                            if p.default_value.is_empty() { String::new() } else { format!("= {} ", p.default_value) },
                            if p.hidden { "hidden " } else { "" },
                            if p.advanced { "advanced " } else { "" },
                            p.linked_to,
                        )
                    })
                    .collect()
            });
            (o.path.clone(), o.class.clone(), pins)
        })
        .collect();
    Ok((info.file_version_ue4, info.file_version_ue5, out))
}
