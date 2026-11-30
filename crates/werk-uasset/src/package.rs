//! `FPackageFileSummary` — the header at the start of every package.
//!
//! Field order follows the engine's `PackageFileSummary.cpp`; version gates use
//! the object versions stored in the file itself, not the project's engine version.

use crate::reader::Reader;
use crate::{Error, Result};

pub const PACKAGE_TAG: u32 = 0x9E2A83C1;
const PACKAGE_TAG_SWAPPED: u32 = 0xC1832A9E;

/// `PKG_FilterEditorOnly`: set on cooked packages (editor-only data stripped).
pub const PKG_FILTER_EDITOR_ONLY: u32 = 0x8000_0000;
/// `PKG_UnversionedProperties`: properties are stored without tags (cooked only).
pub const PKG_UNVERSIONED_PROPERTIES: u32 = 0x0000_2000;

/// `EUnrealEngineObjectUE4Version` values we branch on.
pub mod ue4 {
    pub const OLDEST_LOADABLE: i32 = 214;
    pub const ENGINE_VERSION_OBJECT: i32 = 336;
    pub const LOAD_FOR_EDITOR_GAME: i32 = 365;
    pub const ADD_STRING_ASSET_REFERENCES_MAP: i32 = 384;
    pub const PACKAGE_SUMMARY_HAS_COMPATIBLE_ENGINE_VERSION: i32 = 444;
    pub const SERIALIZE_TEXT_IN_PACKAGES: i32 = 459;
    pub const COOKED_ASSETS_IN_EDITOR_SUPPORT: i32 = 485;
    pub const NAME_HASHES_SERIALIZED: i32 = 504;
    pub const PRELOAD_DEPENDENCIES_IN_COOKED_EXPORTS: i32 = 507;
    pub const TEMPLATE_INDEX_IN_COOKED_EXPORTS: i32 = 508;
    pub const ADDED_SEARCHABLE_NAMES: i32 = 510;
    pub const EXPORTMAP_64BIT_SERIALSIZES: i32 = 511;
    pub const ADDED_PACKAGE_SUMMARY_LOCALIZATION_ID: i32 = 516;
    pub const ADDED_PACKAGE_OWNER: i32 = 518;
    pub const NON_OUTER_PACKAGE_IMPORT: i32 = 520;
}

/// `EUnrealEngineObjectUE5Version` values we branch on.
pub mod ue5 {
    pub const OPTIONAL_RESOURCES: i32 = 1003;
    pub const REMOVE_OBJECT_EXPORT_PACKAGE_GUID: i32 = 1005;
    pub const TRACK_OBJECT_EXPORT_IS_INHERITED: i32 = 1006;
    pub const FSOFTOBJECTPATH_REMOVE_ASSET_PATH_FNAMES: i32 = 1007;
    pub const ADD_SOFTOBJECTPATH_LIST: i32 = 1008;
    pub const SCRIPT_SERIALIZATION_OFFSET: i32 = 1010;
    pub const PROPERTY_TAG_EXTENSION_AND_OVERRIDABLE_SERIALIZATION: i32 = 1011;
    pub const PROPERTY_TAG_COMPLETE_TYPE_NAME: i32 = 1012;
    pub const METADATA_SERIALIZATION_OFFSET: i32 = 1014;
    pub const VERSE_CELLS: i32 = 1015;
    pub const PACKAGE_SAVED_HASH: i32 = 1016;
    pub const IMPORT_TYPE_HIERARCHIES: i32 = 1018;
    /// Newest version this reader knows about.
    pub const LATEST_KNOWN: i32 = IMPORT_TYPE_HIERARCHIES;
}

/// Newest `LegacyFileVersion` this reader knows about (UE 5.6+ writes -9).
const LATEST_LEGACY_VERSION: i32 = -9;

#[derive(Debug, Clone)]
pub struct Summary {
    pub legacy_version: i32,
    pub ue4: i32,
    /// 0 for packages saved before UE5.
    pub ue5: i32,
    pub licensee: i32,
    pub package_name: String,
    pub flags: u32,
    pub name_count: usize,
    pub name_offset: i32,
    pub export_count: usize,
    pub export_offset: i32,
    pub import_count: usize,
    pub import_offset: i32,
    pub thumbnail_offset: i32,
    /// Soft object path list (UE5 1008+); soft references in properties index into it.
    pub soft_paths_count: usize,
    pub soft_paths_offset: i32,
    /// e.g. "5.3.2-29314046+++UE5+Release-5.3"; `None` for very old packages.
    pub saved_by: Option<String>,
}

impl Summary {
    pub fn filter_editor_only(&self) -> bool {
        self.flags & PKG_FILTER_EDITOR_ONLY != 0
    }

    pub fn unversioned_properties(&self) -> bool {
        self.flags & PKG_UNVERSIONED_PROPERTIES != 0
    }

    pub fn read(data: &[u8]) -> Result<Self> {
        let mut r = Reader::new(data);
        match r.u32()? {
            PACKAGE_TAG => {}
            PACKAGE_TAG_SWAPPED => return Err(Error::Unsupported("big-endian package".into())),
            _ => return Err(Error::NotAPackage),
        }

        let legacy_version = r.i32()?;
        if legacy_version >= 0 {
            return Err(Error::Unsupported("Unreal Engine 3 package".into()));
        }
        if legacy_version < LATEST_LEGACY_VERSION {
            return Err(Error::Unsupported(format!(
                "package format {legacy_version} is newer than this version of werk. supports"
            )));
        }
        if legacy_version != -4 {
            r.i32()?; // LegacyUE3Version
        }
        let ue4 = r.i32()?;
        let ue5 = if legacy_version <= -8 { r.i32()? } else { 0 };
        let licensee = r.i32()?;
        if ue4 == 0 && ue5 == 0 && licensee == 0 {
            return Err(Error::Unsupported("unversioned (cooked) package".into()));
        }
        if ue4 < ue4::OLDEST_LOADABLE {
            return Err(Error::Unsupported(format!("package version {ue4} is too old")));
        }
        if ue5 > ue5::LATEST_KNOWN {
            return Err(Error::Unsupported(format!(
                "package version UE5 {ue5} is newer than this version of werk. supports"
            )));
        }

        if ue5 >= ue5::PACKAGE_SAVED_HASH {
            r.skip(20)?; // SavedHash (FIoHash)
            r.i32()?; // TotalHeaderSize
        }
        skip_custom_versions(&mut r, legacy_version)?;
        if ue5 < ue5::PACKAGE_SAVED_HASH {
            r.i32()?; // TotalHeaderSize
        }

        let package_name = r.fstring()?;
        let flags = r.u32()?;
        let name_count = r.i32()?;
        let name_offset = r.i32()?;
        let (soft_paths_count, soft_paths_offset) =
            if ue5 >= ue5::ADD_SOFTOBJECTPATH_LIST { (r.i32()?, r.i32()?) } else { (0, 0) };
        if flags & PKG_FILTER_EDITOR_ONLY == 0 && ue4 >= ue4::ADDED_PACKAGE_SUMMARY_LOCALIZATION_ID {
            r.fstring()?; // LocalizationId
        }
        if ue4 >= ue4::SERIALIZE_TEXT_IN_PACKAGES {
            r.skip(8)?; // GatherableTextDataCount, GatherableTextDataOffset
        }
        let export_count = r.i32()?;
        let export_offset = r.i32()?;
        let import_count = r.i32()?;
        let import_offset = r.i32()?;
        if ue5 >= ue5::VERSE_CELLS {
            r.skip(16)?; // CellExportCount/Offset, CellImportCount/Offset
        }
        if ue5 >= ue5::METADATA_SERIALIZATION_OFFSET {
            r.i32()?; // MetaDataOffset
        }
        r.i32()?; // DependsOffset
        if ue4 >= ue4::ADD_STRING_ASSET_REFERENCES_MAP {
            r.skip(8)?; // SoftPackageReferencesCount, SoftPackageReferencesOffset
        }
        if ue4 >= ue4::ADDED_SEARCHABLE_NAMES {
            r.i32()?; // SearchableNamesOffset
        }
        let thumbnail_offset = r.i32()?;
        if ue5 >= ue5::IMPORT_TYPE_HIERARCHIES {
            r.skip(8)?; // ImportTypeHierarchiesCount, ImportTypeHierarchiesOffset
        }
        if ue5 < ue5::PACKAGE_SAVED_HASH {
            r.guid()?; // Guid
        }
        if flags & PKG_FILTER_EDITOR_ONLY == 0 && ue4 >= ue4::ADDED_PACKAGE_OWNER {
            r.guid()?; // PersistentGuid
            if ue4 < ue4::NON_OUTER_PACKAGE_IMPORT {
                r.guid()?; // OwnerPersistentGuid
            }
        }
        let generations = r.count(8)?;
        r.skip(generations * 8)?; // { ExportCount, NameCount }

        let saved_by = if ue4 >= ue4::ENGINE_VERSION_OBJECT {
            Some(engine_version(&mut r)?)
        } else {
            let changelist = r.i32()?;
            (changelist != 0).then(|| format!("4.0.0-{changelist}"))
        };
        if ue4 >= ue4::PACKAGE_SUMMARY_HAS_COMPATIBLE_ENGINE_VERSION {
            engine_version(&mut r)?; // CompatibleWithEngineVersion
        }
        r.u32()?; // CompressionFlags
        if r.i32()? != 0 {
            return Err(Error::Unsupported("compressed package".into()));
        }
        // PackageSource, AdditionalPackagesToCook and the rest are not needed.

        let count = |n: i32, what: &str| {
            usize::try_from(n).map_err(|_| Error::Malformed(format!("negative {what} count")))
        };
        Ok(Self {
            legacy_version,
            ue4,
            ue5,
            licensee,
            package_name,
            flags,
            name_count: count(name_count, "name")?,
            name_offset,
            export_count: count(export_count, "export")?,
            export_offset,
            import_count: count(import_count, "import")?,
            import_offset,
            thumbnail_offset,
            soft_paths_count: count(soft_paths_count, "soft object path")?,
            soft_paths_offset,
            saved_by,
        })
    }
}

/// `FCustomVersionContainer`; the format depends on the legacy file version.
fn skip_custom_versions(r: &mut Reader, legacy_version: i32) -> Result<()> {
    if legacy_version > -2 {
        return Ok(());
    }
    let n = r.count(8)?;
    for _ in 0..n {
        match legacy_version {
            -2 => r.skip(8)?, // Enums: { Tag, Version }
            -5..=-3 => {
                // Guids: { Key, Version, FriendlyName }
                r.skip(20)?;
                r.fstring()?;
            }
            _ => r.skip(20)?, // Optimized: { Key, Version }
        }
    }
    Ok(())
}

/// `FEngineVersion`: Major, Minor, Patch (u16), Changelist (u32), Branch.
fn engine_version(r: &mut Reader) -> Result<String> {
    let (major, minor, patch) = (r.u16()?, r.u16()?, r.u16()?);
    let changelist = r.u32()? & 0x7fff_ffff; // top bit marks licensee changelists
    let branch = r.fstring()?;
    let mut s = format!("{major}.{minor}.{patch}");
    if changelist != 0 {
        s.push_str(&format!("-{changelist}"));
    }
    if !branch.is_empty() {
        s.push_str(&format!("+{branch}"));
    }
    Ok(s)
}
