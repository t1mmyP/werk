//! Writes a template into a new project folder (files only, no git).

use std::path::{Path, PathBuf};
use std::process::Command;

use werk_project::{Engine, EngineKind, ProjectFile, ProjectSection};

use crate::error::{Error, Result};
use crate::model::{Program, Template};

/// Values for the `{{…}}` placeholders in template files.
#[derive(Debug, Clone)]
pub struct Vars {
    pub name: String,
    pub slug: String,
    pub program: EngineKind,
    pub version: Option<String>,
}

impl Vars {
    pub fn new(name: &str, program: EngineKind, version: Option<String>) -> Self {
        Self { name: name.trim().to_string(), slug: slugify(name), program, version }
    }

    pub fn render(&self, text: &str) -> String {
        let year = 1970 + std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() / 31_556_952)
            .unwrap_or(0);
        let version = self.version.clone().unwrap_or_default();
        let suffix = if version.is_empty() { String::new() } else { format!(" ({version})") };
        text.replace("{{name}}", &self.name)
            .replace("{{slug}}", &self.slug)
            .replace("{{program}}", self.program.label())
            .replace("{{version_suffix}}", &suffix)
            .replace("{{version}}", &version)
            .replace("{{year}}", &year.to_string())
    }
}

/// "Moon Fall: Demo!" -> "moon-fall-demo". Used for folder and repository names.
pub fn slugify(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        let c = match c {
            'ä' | 'Ä' => "ae".to_string(),
            'ö' | 'Ö' => "oe".to_string(),
            'ü' | 'Ü' => "ue".to_string(),
            'ß' => "ss".to_string(),
            c if c.is_ascii_alphanumeric() || c == '_' || c == '.' => c.to_ascii_lowercase().to_string(),
            _ => "-".to_string(),
        };
        if c == "-" && (out.is_empty() || out.ends_with('-')) {
            continue;
        }
        out.push_str(&c);
    }
    out.trim_matches(['-', '.']).to_string()
}

/// What [`scaffold`] produced.
#[derive(Debug, Clone)]
pub struct Scaffolded {
    pub root: PathBuf,
    /// LFS patterns written to `.gitattributes` (empty = no LFS).
    pub lfs_patterns: Vec<String>,
    pub engine: Option<Engine>,
}

/// A folder is usable for a new project if it does not exist or is empty.
pub fn check_target(root: &Path) -> Result<()> {
    if root.exists() {
        if !root.is_dir() {
            return Err(Error::Invalid(format!("{} is a file", root.display())));
        }
        if std::fs::read_dir(root)?.next().is_some() {
            return Err(Error::Invalid(format!("{} already exists and is not empty", root.display())));
        }
    }
    Ok(())
}

/// Builds the project: copies the template's source folder, creates folders and
/// files, `.gitignore`, `.gitattributes` and `.werk/project.toml`.
/// `engine_exe` is the installation the engine project is created with (Unity).
pub fn scaffold(
    root: &Path,
    template: &Template,
    program: &Program,
    vars: &Vars,
    engine_exe: Option<&Path>,
) -> Result<Scaffolded> {
    check_target(root)?;
    std::fs::create_dir_all(root)?;

    if let Some(src) = template.source_dir.as_deref() {
        let src = Path::new(src);
        if !src.is_dir() {
            return Err(Error::Invalid(format!("template folder {} not found", src.display())));
        }
        copy_dir(src, root)?;
    }

    let engine_dir = if template.engine_folder.is_empty() {
        root.to_path_buf()
    } else {
        root.join(vars.render(&template.engine_folder))
    };
    if template.create_engine_project && werk_project::detect(root).is_none() {
        create_engine_project(template.program, engine_exe, &engine_dir, vars)?;
    }

    let folders: Vec<PathBuf> = template.folders.iter().map(|f| root.join(vars.render(f))).collect();
    for dir in &folders {
        std::fs::create_dir_all(dir)?;
    }
    for f in &template.files {
        let path = root.join(vars.render(&f.path));
        if path.exists() {
            continue; // the copied source folder wins
        }
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(path, vars.render(&f.content))?;
    }
    // Git does not track empty folders; keep only those that stayed empty.
    for dir in &folders {
        if std::fs::read_dir(dir)?.next().is_none() {
            std::fs::write(dir.join(".gitkeep"), "")?;
        }
    }

    let mut ignore = program.gitignore.trim_end().to_string();
    if !template.gitignore_extra.trim().is_empty() {
        ignore.push_str("\n\n");
        ignore.push_str(template.gitignore_extra.trim_end());
    }
    append_file(&root.join(".gitignore"), &ignore)?;

    let lfs: Vec<String> = if template.use_lfs {
        let mut v = program.lfs_patterns.clone();
        for p in &template.lfs_extra {
            if !v.contains(p) {
                v.push(p.clone());
            }
        }
        v
    } else {
        Vec::new()
    };
    append_file(&root.join(".gitattributes"), &gitattributes(&lfs, &program.lockable_patterns, template.use_lfs))?;

    // Engine entry: what the engine's own files say, else the chosen program/version.
    let engine = werk_project::detect(root)
        .filter(|e| e.kind == template.program)
        .map(|e| Engine { version: vars.version.clone().or(e.version), ..e })
        .or_else(|| {
            Some(Engine { kind: template.program, version: vars.version.clone(), project_file: None })
        });
    let file = ProjectFile {
        project: ProjectSection { name: Some(vars.name.clone()), icon: None },
        engine: engine.clone(),
        ..ProjectFile::default()
    };
    werk_project::save(root, &file)?;

    Ok(Scaffolded { root: root.to_path_buf(), lfs_patterns: lfs, engine })
}

/// `.gitattributes` content: line-ending normalisation plus LFS / lock rules.
pub fn gitattributes(lfs: &[String], lockable: &[String], use_lfs: bool) -> String {
    let mut out = String::from("# Normalise line endings of text files\n* text=auto\n");
    if !lfs.is_empty() {
        out.push_str("\n# Git LFS\n");
        for p in lfs {
            let lock = if lockable.contains(p) { " lockable" } else { "" };
            out.push_str(&format!("{p} filter=lfs diff=lfs merge=lfs -text{lock}\n"));
        }
    }
    let lock_only: Vec<&String> = lockable.iter().filter(|p| !lfs.contains(p)).collect();
    if use_lfs && !lock_only.is_empty() {
        out.push_str("\n# Lock before editing (no LFS)\n");
        for p in lock_only {
            out.push_str(&format!("{p} lockable\n"));
        }
    }
    out
}

fn append_file(path: &Path, text: &str) -> Result<()> {
    let existing = std::fs::read_to_string(path).unwrap_or_default();
    let combined = if existing.trim().is_empty() {
        format!("{}\n", text.trim_end())
    } else {
        format!("{}\n\n{}\n", existing.trim_end(), text.trim_end())
    };
    std::fs::write(path, combined)?;
    Ok(())
}

/// Copies `src` into `dst`, skipping VCS folders.
fn copy_dir(src: &Path, dst: &Path) -> Result<()> {
    for entry in std::fs::read_dir(src)? {
        let entry = entry?;
        let name = entry.file_name();
        if name == ".git" || name == ".svn" {
            continue;
        }
        let target = dst.join(&name);
        if entry.file_type()?.is_dir() {
            std::fs::create_dir_all(&target)?;
            copy_dir(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

/// Lets the engine create its own project skeleton where that is possible
/// without user interaction.
fn create_engine_project(kind: EngineKind, exe: Option<&Path>, dir: &Path, vars: &Vars) -> Result<()> {
    match kind {
        EngineKind::Godot => {
            std::fs::create_dir_all(dir)?;
            let features = vars
                .version
                .as_deref()
                .and_then(|v| {
                    let mut p = v.split('.');
                    Some(format!("{}.{}", p.next()?, p.next().unwrap_or("0")))
                })
                .unwrap_or_else(|| "4.3".into());
            let text = format!(
                "; Engine configuration file.\nconfig_version=5\n\n[application]\n\nconfig/name=\"{}\"\nconfig/features=PackedStringArray(\"{features}\", \"Forward Plus\")\n",
                vars.name.replace('"', "'")
            );
            std::fs::write(dir.join("project.godot"), text)?;
            Ok(())
        }
        EngineKind::Unity => {
            let Some(exe) = exe else {
                return Err(Error::Invalid(
                    "no Unity editor selected – add one under Settings › Programs, or untick \"create engine project\"".into(),
                ));
            };
            let exe = unity_binary(exe);
            let mut cmd = Command::new(&exe);
            cmd.args(["-batchmode", "-quit", "-nographics", "-createProject"]).arg(dir);
            let out = cmd
                .output()
                .map_err(|e| Error::Invalid(format!("could not start Unity ({}): {e}", exe.display())))?;
            if !dir.join("ProjectSettings").is_dir() {
                let log = String::from_utf8_lossy(&out.stdout);
                let tail: String = log.lines().rev().take(15).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("\n");
                return Err(Error::Invalid(format!("Unity did not create the project.\n{tail}")));
            }
            Ok(())
        }
        // Unreal and TouchDesigner have no headless "new project": use a template folder.
        _ => Ok(()),
    }
}

/// On macOS the installation path is the .app bundle; the binary is inside.
fn unity_binary(path: &Path) -> PathBuf {
    if path.extension().is_some_and(|e| e == "app") {
        path.join("Contents").join("MacOS").join("Unity")
    } else {
        path.to_path_buf()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin;

    #[test]
    fn slugs() {
        assert_eq!(slugify("Moon Fall: Demo!"), "moon-fall-demo");
        assert_eq!(slugify("  Über Größe "), "ueber-groesse");
        assert_eq!(slugify("v1.2_final"), "v1.2_final");
    }

    #[test]
    fn scaffolds_touchdesigner_template() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("show");
        let tpl = builtin::templates().into_iter().find(|t| t.id == "builtin.touchdesigner").unwrap();
        let program = builtin::program(EngineKind::TouchDesigner);
        let vars = Vars::new("Night Show", EngineKind::TouchDesigner, Some("2025.33230".into()));
        let out = scaffold(&root, &tpl, &program, &vars, None).unwrap();
        assert!(root.join("Media/.gitkeep").is_file());
        assert!(!root.join("Scripts/.gitkeep").exists(), "Scripts has a README");
        assert!(std::fs::read_to_string(root.join("README.md")).unwrap().starts_with("# Night Show"));
        let attrs = std::fs::read_to_string(root.join(".gitattributes")).unwrap();
        assert!(attrs.contains("*.toe filter=lfs diff=lfs merge=lfs -text lockable"), "{attrs}");
        assert!(std::fs::read_to_string(root.join(".gitignore")).unwrap().contains("Backup/"));
        let file = werk_project::load(&root).unwrap().unwrap();
        assert_eq!(file.project.name.as_deref(), Some("Night Show"));
        assert_eq!(out.engine.unwrap().version.as_deref(), Some("2025.33230"));
    }

    #[test]
    fn godot_project_is_created_and_detected() {
        let t = tempfile::tempdir().unwrap();
        let root = t.path().join("g");
        let tpl = builtin::templates().into_iter().find(|t| t.id == "builtin.godot").unwrap();
        let vars = Vars::new("G", EngineKind::Godot, Some("4.4.1".into()));
        let out = scaffold(&root, &tpl, &builtin::program(EngineKind::Godot), &vars, None).unwrap();
        let e = out.engine.unwrap();
        assert_eq!((e.version.as_deref(), e.project_file.as_deref()), (Some("4.4.1"), Some("project.godot")));
    }

    #[test]
    fn refuses_non_empty_target() {
        let t = tempfile::tempdir().unwrap();
        std::fs::write(t.path().join("x"), "").unwrap();
        assert!(check_target(t.path()).is_err());
    }
}
