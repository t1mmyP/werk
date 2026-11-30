use std::collections::BTreeMap;
use std::path::PathBuf;

use serde::{de::DeserializeOwned, Serialize};
use werk_project::EngineKind;

use crate::error::{Error, Result};
use crate::model::{Defaults, Installation, Program, Template, UpdateSettings};
use crate::{builtin, install, PROGRAM_KINDS};

/// File-backed store for programs, templates and defaults in the app config dir.
#[derive(Debug, Clone)]
pub struct SettingsStore {
    dir: PathBuf,
}

impl SettingsStore {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn read<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T> {
        match std::fs::read(self.dir.join(name)) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
            Err(e) => Err(e.into()),
        }
    }

    fn write<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{name}.tmp"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
        std::fs::rename(&tmp, self.dir.join(name))?;
        Ok(())
    }

    // ---- programs -----------------------------------------------------------

    fn stored_programs(&self) -> Result<BTreeMap<String, Program>> {
        self.read("programs.json")
    }

    fn key(kind: EngineKind) -> String {
        serde_json::to_value(kind).ok().and_then(|v| v.as_str().map(String::from)).unwrap_or_default()
    }

    /// One program with built-in defaults applied (unless customized) and the
    /// detected installations merged in. `scan = false` skips the disk scan.
    pub fn program(&self, kind: EngineKind, scan: bool) -> Result<Program> {
        let stored = self.stored_programs()?.remove(&Self::key(kind));
        let defaults = builtin::program(kind);
        let mut p = match stored {
            Some(mut s) if s.customized => {
                s.kind = kind;
                s
            }
            Some(s) => Program {
                installations: s.installations,
                hidden_installations: s.hidden_installations,
                default_installation: s.default_installation,
                ..defaults
            },
            None => defaults,
        };
        if scan {
            let manual: Vec<String> = p.installations.iter().map(|i| i.path.to_lowercase()).collect();
            let found = install::detect(kind).into_iter().filter(|i| {
                !p.hidden_installations.contains(&i.id) && !manual.contains(&i.path.to_lowercase())
            });
            p.installations.extend(found);
            p.installations.sort_by(|a, b| install::compare_versions(b.version.as_deref(), a.version.as_deref()));
        }
        Ok(p)
    }

    pub fn programs(&self, scan: bool) -> Result<Vec<Program>> {
        PROGRAM_KINDS.iter().map(|k| self.program(*k, scan)).collect()
    }

    /// Saves a program. Detected installations are not persisted (they are
    /// rescanned), only those added by hand.
    pub fn save_program(&self, mut program: Program) -> Result<Program> {
        program.installations.retain(|i| !i.detected);
        for i in &mut program.installations {
            if i.id.is_empty() {
                i.id = uuid::Uuid::new_v4().to_string();
            }
            i.path = i.path.trim().to_string();
            i.version = i.version.take().map(|v| v.trim().to_string()).filter(|v| !v.is_empty());
        }
        program.lfs_patterns = clean_list(program.lfs_patterns);
        program.lockable_patterns = clean_list(program.lockable_patterns);
        let mut all = self.stored_programs()?;
        all.insert(Self::key(program.kind), program.clone());
        self.write("programs.json", &all)?;
        self.program(program.kind, true)
    }

    /// Restores the built-in git defaults of a program (keeps installations).
    pub fn reset_program_defaults(&self, kind: EngineKind) -> Result<Program> {
        let mut p = self.program(kind, false)?;
        p.customized = false;
        let d = builtin::program(kind);
        p.gitignore = d.gitignore;
        p.lfs_patterns = d.lfs_patterns;
        p.lockable_patterns = d.lockable_patterns;
        self.save_program(p)
    }

    /// Adds an executable picked by hand; the version is guessed from the path if not given.
    pub fn add_installation(&self, kind: EngineKind, path: &str, version: Option<String>) -> Result<Program> {
        let path = path.trim();
        if path.is_empty() {
            return Err(Error::Invalid("no path given".into()));
        }
        let mut p = self.program(kind, false)?;
        let version = version
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .or_else(|| install::guess_version(std::path::Path::new(path)));
        p.installations.push(Installation { id: String::new(), version, path: path.into(), detected: false });
        self.save_program(p)
    }

    /// Removes a manual installation, or hides a detected one.
    pub fn remove_installation(&self, kind: EngineKind, id: &str) -> Result<Program> {
        let mut p = self.program(kind, false)?;
        let before = p.installations.len();
        p.installations.retain(|i| i.id != id);
        if p.installations.len() == before && !p.hidden_installations.iter().any(|h| h == id) {
            p.hidden_installations.push(id.to_string());
        }
        if p.default_installation.as_deref() == Some(id) {
            p.default_installation = None;
        }
        self.save_program(p)
    }

    /// Shows all detected installations again.
    pub fn unhide_installations(&self, kind: EngineKind) -> Result<Program> {
        let mut p = self.program(kind, false)?;
        p.hidden_installations.clear();
        self.save_program(p)
    }

    // ---- templates ----------------------------------------------------------

    /// Built-in templates followed by the user's own.
    pub fn templates(&self) -> Result<Vec<Template>> {
        let mut all = builtin::templates();
        let mut own: Vec<Template> = self.read("templates.json")?;
        for t in &mut own {
            t.builtin = false;
        }
        all.extend(own);
        Ok(all)
    }

    pub fn template(&self, id: &str) -> Result<Template> {
        self.templates()?
            .into_iter()
            .find(|t| t.id == id)
            .ok_or_else(|| Error::Invalid(format!("template not found: {id}")))
    }

    /// Creates (empty or `builtin.*` id: saved as a new copy) or updates a user template.
    pub fn save_template(&self, mut template: Template) -> Result<Template> {
        template.name = template.name.trim().to_string();
        if template.name.is_empty() {
            return Err(Error::Invalid("the template needs a name".into()));
        }
        template.folders = clean_list(template.folders);
        template.lfs_extra = clean_list(template.lfs_extra);
        template.files.retain(|f| !f.path.trim().is_empty());
        for f in &mut template.files {
            f.path = f.path.trim().replace('\\', "/");
        }
        template.engine_folder = template.engine_folder.trim().trim_matches('/').replace('\\', "/");
        template.source_dir = template.source_dir.take().map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        template.builtin = false;

        let mut own: Vec<Template> = self.read("templates.json")?;
        if template.id.is_empty() || template.id.starts_with("builtin.") {
            template.id = uuid::Uuid::new_v4().to_string();
            own.push(template.clone());
        } else {
            match own.iter_mut().find(|t| t.id == template.id) {
                Some(slot) => *slot = template.clone(),
                None => own.push(template.clone()),
            }
        }
        self.write("templates.json", &own)?;
        Ok(template)
    }

    pub fn delete_template(&self, id: &str) -> Result<()> {
        if id.starts_with("builtin.") {
            return Err(Error::Invalid("built-in templates cannot be deleted".into()));
        }
        let mut own: Vec<Template> = self.read("templates.json")?;
        own.retain(|t| t.id != id);
        self.write("templates.json", &own)
    }

    // ---- defaults -----------------------------------------------------------

    pub fn defaults(&self) -> Result<Defaults> {
        self.read("defaults.json")
    }

    pub fn save_defaults(&self, defaults: &Defaults) -> Result<()> {
        let mut d = defaults.clone();
        d.default_branch = d.default_branch.trim().to_string();
        if d.default_branch.is_empty() {
            d.default_branch = "main".into();
        }
        d.projects_dir = d.projects_dir.map(|p| p.trim().to_string()).filter(|p| !p.is_empty());
        self.write("defaults.json", &d)
    }

    // ---- updates ------------------------------------------------------------

    pub fn update_settings(&self) -> Result<UpdateSettings> {
        self.read("updates.json")
    }

    pub fn save_update_settings(&self, settings: &UpdateSettings) -> Result<()> {
        self.write("updates.json", settings)
    }
}

fn clean_list(items: Vec<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for i in items {
        let i = i.trim().to_string();
        if !i.is_empty() && !out.contains(&i) {
            out.push(i);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builtin_defaults_until_customized() {
        let t = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(t.path());
        let mut p = s.program(EngineKind::Unreal, false).unwrap();
        assert!(p.lfs_patterns.iter().any(|l| l == "*.uasset"));
        p.gitignore = "custom\n".into();
        // Not marked customized: built-in ignore wins, manual installs are kept.
        p.installations.push(Installation { id: String::new(), version: None, path: "X:/ue".into(), detected: false });
        s.save_program(p.clone()).unwrap();
        let back = s.program(EngineKind::Unreal, false).unwrap();
        assert_ne!(back.gitignore, "custom\n");
        assert_eq!(back.installations.len(), 1);
        p.customized = true;
        s.save_program(p).unwrap();
        assert_eq!(s.program(EngineKind::Unreal, false).unwrap().gitignore, "custom\n");
        assert_ne!(s.reset_program_defaults(EngineKind::Unreal).unwrap().gitignore, "custom\n");
    }

    #[test]
    fn saving_a_builtin_template_creates_a_copy() {
        let t = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(t.path());
        let mut tpl = s.template("builtin.unity").unwrap();
        tpl.name = "Studio Unity".into();
        let saved = s.save_template(tpl).unwrap();
        assert!(!saved.id.starts_with("builtin."));
        assert_eq!(s.templates().unwrap().iter().filter(|t| t.program == EngineKind::Unity).count(), 2);
        assert!(s.delete_template("builtin.unity").is_err());
        s.delete_template(&saved.id).unwrap();
        assert!(s.template(&saved.id).is_err());
    }

    #[test]
    fn hiding_detected_installations() {
        let t = tempfile::tempdir().unwrap();
        let s = SettingsStore::new(t.path());
        let p = s.remove_installation(EngineKind::Unity, "path:c:/x/unity.exe").unwrap();
        assert_eq!(p.hidden_installations, vec!["path:c:/x/unity.exe".to_string()]);
        assert!(s.unhide_installations(EngineKind::Unity).unwrap().hidden_installations.is_empty());
    }
}
