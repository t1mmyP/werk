//! Per-user settings of werk. that are not about git accounts:
//!
//! * **Programs** ([`Program`]): installed engine/editor versions (Unity,
//!   Unreal, TouchDesigner, Godot, ...) and the git defaults every project of
//!   that program gets (`.gitignore`, LFS patterns, lockable files).
//! * **Templates** ([`Template`]): starting points for new projects, per
//!   program. werk. ships built-in templates; users add their own.
//! * **Defaults** ([`Defaults`]): where new projects go, default branch, ...
//! * **Updates** ([`UpdateSettings`]): stable or nightly update channel.
//! * **Scaffolding** ([`scaffold`]): writes a template into a new folder.
//!
//! Everything here is stored in the app config directory (`programs.json`,
//! `templates.json`, `defaults.json`, `updates.json`). What a *project* commits for the whole
//! team lives in the repository's `.werk/` folder (see `werk-project`).

mod builtin;
mod error;
pub mod install;
pub mod presets;
mod model;
pub mod scaffold;
mod store;

pub use error::{Error, Result};
pub use model::*;
pub use store::SettingsStore;
pub use werk_project::EngineKind;

/// All program kinds in the order the UI lists them.
pub const PROGRAM_KINDS: [EngineKind; 5] = [
    EngineKind::Unity,
    EngineKind::Unreal,
    EngineKind::TouchDesigner,
    EngineKind::Godot,
    EngineKind::Generic,
];
