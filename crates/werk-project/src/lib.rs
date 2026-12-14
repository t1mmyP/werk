//! Project metadata for werk.
//!
//! Every werk. project carries a committed `.werk/project.toml` that describes
//! it for the whole team: display name, icon, and which engine (and version)
//! it is built with. Later, pipeline definitions live next to it.
//!
//! The file is the source of truth. [`detect`] reads the engine's own project
//! files and is used to set up repositories that have no `.werk/` folder yet,
//! and to notice when the file has fallen behind the project (e.g. after an
//! engine upgrade).

pub mod assets;
mod detect;
mod icon;
mod model;

pub use detect::{detect, detect_with, DetectOptions};
pub use icon::find_icon;
pub use model::{Engine, EngineKind, ProjectFile, ProjectSection, SCHEMA};

use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("invalid .werk/project.toml: {0}")]
    Parse(#[from] toml::de::Error),
    #[error("could not write .werk/project.toml: {0}")]
    Serialize(#[from] toml::ser::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Folder inside the repository that holds werk's committed metadata.
pub const DIR: &str = ".werk";
/// Name of the metadata file inside [`DIR`].
pub const FILE: &str = "project.toml";

pub fn file_path(root: &Path) -> PathBuf {
    root.join(DIR).join(FILE)
}

/// Reads `.werk/project.toml`; `None` when the repository has none.
pub fn load(root: &Path) -> Result<Option<ProjectFile>> {
    match std::fs::read_to_string(file_path(root)) {
        Ok(text) => Ok(Some(toml::from_str(&text)?)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e.into()),
    }
}

/// Writes `.werk/project.toml`, creating the folder if needed.
pub fn save(root: &Path, file: &ProjectFile) -> Result<()> {
    let dir = root.join(DIR);
    std::fs::create_dir_all(&dir)?;
    let text = format!(
        "# werk. project metadata. Commit this file: it is shared by everyone working on the project.\n{}",
        toml::to_string_pretty(file)?
    );
    let tmp = dir.join(format!("{FILE}.tmp"));
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, dir.join(FILE))?;
    Ok(())
}

/// Builds a fresh project file from what [`detect`] finds.
pub fn from_detection(root: &Path, options: &DetectOptions) -> ProjectFile {
    ProjectFile {
        schema: SCHEMA,
        project: ProjectSection::default(),
        engine: detect_with(root, options),
    }
}

/// Converts `path` to a repo-relative path with forward slashes, if it lies inside `root`.
pub fn relative_to(root: &Path, path: &Path) -> Option<String> {
    let rel = path.strip_prefix(root).ok()?;
    let s = rel.to_string_lossy().replace('\\', "/");
    Some(if s.is_empty() { ".".into() } else { s })
}
