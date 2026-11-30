//! Name map, import table and export table, and resolving object paths.

use crate::package::{ue4, ue5, Summary};
use crate::reader::Reader;
use crate::{Error, Result};

/// The package's name map: every `FName` in the file is an index into it.
pub(crate) struct Names(Vec<String>);

impl Names {
    pub fn read(data: &[u8], s: &Summary) -> Result<Self> {
        let mut r = Reader::at(data, s.name_offset as i64)?;
        if s.name_count > r.remaining() / 5 {
            return Err(Error::Malformed("name count exceeds the file size".into()));
        }
        let mut names = Vec::with_capacity(s.name_count);
        for _ in 0..s.name_count {
            names.push(r.fstring()?);
            if s.ue4 >= ue4::NAME_HASHES_SERIALIZED {
                r.skip(4)?; // NonCasePreservingHash, CasePreservingHash
            }
        }
        Ok(Self(names))
    }

    pub fn all(&self) -> &[String] {
        &self.0
    }

    /// Reads an `FName` (index + number) and returns its display form.
    pub fn read_fname(&self, r: &mut Reader) -> Result<String> {
        let index = r.i32()?;
        let number = r.i32()?;
        let base = usize::try_from(index)
            .ok()
            .and_then(|i| self.0.get(i))
            .ok_or_else(|| Error::Malformed(format!("name index {index} out of range")))?;
        // Number 0 means "no suffix"; otherwise the suffix is number - 1.
        Ok(if number > 0 { format!("{base}_{}", number - 1) } else { base.clone() })
    }
}

#[derive(Debug, Clone)]
pub struct Import {

    pub class_name: String,
    pub outer: i32,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct Export {
    pub class: i32,
    pub outer: i32,
    pub name: String,
    pub serial_size: i64,
    pub serial_offset: i64,
    pub is_asset: bool,
}

pub(crate) fn read_imports(data: &[u8], s: &Summary, names: &Names) -> Result<Vec<Import>> {
    let mut r = Reader::at(data, s.import_offset as i64)?;
    if s.import_count > r.remaining() / 28 {
        return Err(Error::Malformed("import count exceeds the file size".into()));
    }
    let mut out = Vec::with_capacity(s.import_count);
    for _ in 0..s.import_count {
        names.read_fname(&mut r)?; // ClassPackage
        let class_name = names.read_fname(&mut r)?;
        let outer = r.i32()?;
        let name = names.read_fname(&mut r)?;
        if s.ue4 >= ue4::NON_OUTER_PACKAGE_IMPORT && !s.filter_editor_only() {
            names.read_fname(&mut r)?; // PackageName
        }
        if s.ue5 >= ue5::OPTIONAL_RESOURCES {
            r.bool32()?; // bImportOptional
        }
        out.push(Import { class_name, outer, name });
    }
    Ok(out)
}

pub(crate) fn read_exports(data: &[u8], s: &Summary, names: &Names) -> Result<Vec<Export>> {
    let mut r = Reader::at(data, s.export_offset as i64)?;
    if s.export_count > r.remaining() / 60 {
        return Err(Error::Malformed("export count exceeds the file size".into()));
    }
    let mut out = Vec::with_capacity(s.export_count);
    for _ in 0..s.export_count {
        let class = r.i32()?;
        r.i32()?; // SuperIndex
        if s.ue4 >= ue4::TEMPLATE_INDEX_IN_COOKED_EXPORTS {
            r.i32()?; // TemplateIndex
        }
        let outer = r.i32()?;
        let name = names.read_fname(&mut r)?;
        r.u32()?; // ObjectFlags
        let (serial_size, serial_offset) = if s.ue4 < ue4::EXPORTMAP_64BIT_SERIALSIZES {
            (r.i32()? as i64, r.i32()? as i64)
        } else {
            (r.i64()?, r.i64()?)
        };
        r.skip(12)?; // bForcedExport, bNotForClient, bNotForServer
        if s.ue5 < ue5::REMOVE_OBJECT_EXPORT_PACKAGE_GUID {
            r.guid()?; // PackageGuid
        }
        if s.ue5 >= ue5::TRACK_OBJECT_EXPORT_IS_INHERITED {
            r.bool32()?; // bIsInheritedInstance
        }
        r.u32()?; // PackageFlags
        if s.ue4 >= ue4::LOAD_FOR_EDITOR_GAME {
            r.bool32()?; // bNotAlwaysLoadedForEditorGame
        }
        let is_asset = s.ue4 >= ue4::COOKED_ASSETS_IN_EDITOR_SUPPORT && r.bool32()?;
        if s.ue5 >= ue5::OPTIONAL_RESOURCES {
            r.bool32()?; // bGeneratePublicHash
        }
        if s.ue4 >= ue4::PRELOAD_DEPENDENCIES_IN_COOKED_EXPORTS {
            r.skip(20)?; // FirstExportDependency + four dependency counts
        }
        if s.ue5 >= ue5::SCRIPT_SERIALIZATION_OFFSET && !s.unversioned_properties() {
            r.skip(16)?; // ScriptSerializationStartOffset, ScriptSerializationEndOffset
        }
        out.push(Export { class, outer, name, serial_size, serial_offset, is_asset });
    }
    Ok(out)
}

/// Resolves `FPackageIndex` values against the import and export tables.
pub(crate) struct Resolver<'a> {
    pub imports: &'a [Import],
    pub exports: &'a [Export],
}

impl Resolver<'_> {
    /// Short name of the object an index points to (`None` for null or out of range).
    pub fn name(&self, index: i32) -> Option<&str> {
        match index {
            0 => None,
            i if i < 0 => self.imports.get(i.unsigned_abs() as usize - 1).map(|o| o.name.as_str()),
            i => self.exports.get((i - 1) as usize).map(|o| o.name.as_str()),
        }
    }

    fn outer(&self, index: i32) -> i32 {
        match index {
            i if i < 0 => self.imports.get(i.unsigned_abs() as usize - 1).map_or(0, |o| o.outer),
            i if i > 0 => self.exports.get((i - 1) as usize).map_or(0, |o| o.outer),
            _ => 0,
        }
    }

    /// Path of an object written like the engine does: `Package.Asset:Sub.Deeper`.
    /// Imports start at their package (`/Script/Engine.Actor`); exports start at
    /// their top-level object, since the package is this file (`BP_Door:EventGraph`).
    pub fn path(&self, index: i32) -> String {
        let mut chain = Vec::new();
        let mut i = index;
        // Bounded walk: a corrupt outer chain must not loop forever.
        while i != 0 && chain.len() < 64 {
            match self.name(i) {
                Some(n) => chain.push(n),
                None => break,
            }
            i = self.outer(i);
        }
        chain.reverse();
        // Depth at which the top-level object sits: 1 below a package, else 0.
        let top = usize::from(index < 0);
        let mut out = String::new();
        for (depth, part) in chain.iter().enumerate() {
            if depth > 0 {
                out.push(if depth == top + 1 { ':' } else { '.' });
            }
            out.push_str(part);
        }
        out
    }
}
