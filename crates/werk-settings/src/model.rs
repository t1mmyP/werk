use serde::{Deserialize, Serialize};
use werk_project::EngineKind;

/// One installed version of a program (an editor executable on this machine).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Installation {
    /// Stable id; for detected installs derived from the path.
    pub id: String,
    /// Version as the program names it, e.g. "6000.0.23f1", "5.4", "2025.33230".
    #[serde(default)]
    pub version: Option<String>,
    /// Path of the executable (or the .app bundle on macOS).
    pub path: String,
    /// Found by scanning the default install locations (vs. added by hand).
    #[serde(default)]
    pub detected: bool,
}

/// Setup of one program: where it is installed and which git defaults every
/// project made with it gets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Program {
    pub kind: EngineKind,
    /// Installations added by hand. Detected ones are merged in when listing.
    #[serde(default)]
    pub installations: Vec<Installation>,
    /// Detected installations the user removed from the list (by id).
    #[serde(default)]
    pub hidden_installations: Vec<String>,
    /// Installation used for new projects (id), `None` = newest.
    #[serde(default)]
    pub default_installation: Option<String>,
    /// Base `.gitignore` for projects of this program.
    #[serde(default)]
    pub gitignore: String,
    /// File patterns stored with Git LFS (`*.psd`, `*.uasset`, ...).
    #[serde(default)]
    pub lfs_patterns: Vec<String>,
    /// LFS patterns that are also marked `lockable` (binary files nobody can merge).
    #[serde(default)]
    pub lockable_patterns: Vec<String>,
    /// True if the user changed the git defaults (otherwise built-in defaults apply
    /// and improve with werk. updates).
    #[serde(default)]
    pub customized: bool,
}

/// A file a template writes. `content` may contain placeholders:
/// `{{name}}`, `{{slug}}`, `{{program}}`, `{{version}}`, `{{year}}`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TemplateFile {
    /// Project-relative path with forward slashes; may contain placeholders.
    pub path: String,
    #[serde(default)]
    pub content: String,
}

/// Starting point for a new project.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Template {
    /// `builtin.<name>` for shipped templates, a uuid for user templates.
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub program: EngineKind,
    /// Folders to create (kept in git with a `.gitkeep`).
    #[serde(default)]
    pub folders: Vec<String>,
    /// Files to write.
    #[serde(default)]
    pub files: Vec<TemplateFile>,
    /// Lines appended to the program's `.gitignore`.
    #[serde(default)]
    pub gitignore_extra: String,
    /// LFS patterns in addition to the program's.
    #[serde(default)]
    pub lfs_extra: Vec<String>,
    /// Folder on disk whose contents are copied into the new project first
    /// (e.g. a prepared engine project). `None` = nothing to copy.
    #[serde(default)]
    pub source_dir: Option<String>,
    /// Folder (project-relative) that holds the engine project, "" = root.
    #[serde(default)]
    pub engine_folder: String,
    /// Let the program create its own project (Unity: `-createProject`,
    /// Godot: a minimal `project.godot`). Ignored when `source_dir` provides one.
    #[serde(default)]
    pub create_engine_project: bool,
    /// Use Git LFS for this template's projects.
    #[serde(default = "yes")]
    pub use_lfs: bool,
    /// Shipped with werk. (read-only; duplicate to change). Not persisted.
    #[serde(default, skip_deserializing)]
    pub builtin: bool,
}

fn yes() -> bool {
    true
}

/// General defaults for new projects.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Defaults {
    /// Folder new projects are created in.
    #[serde(default)]
    pub projects_dir: Option<String>,
    #[serde(default = "default_branch")]
    pub default_branch: String,
    /// Account preselected for hosting new projects.
    #[serde(default)]
    pub default_account_id: Option<String>,
    /// New hosted repositories are private unless changed.
    #[serde(default = "yes")]
    pub private_repos: bool,
    /// Last template used, preselected next time.
    #[serde(default)]
    pub last_template_id: Option<String>,
    /// Terminal opened in a project's folder (Ctrl+Alt+T).
    #[serde(default)]
    pub terminal: TerminalSetting,
    /// Editor id ("vscode", "rider", …) for "Open in text editor" when a project
    /// has none of its own. `None` = the first editor found.
    #[serde(default)]
    pub editor: Option<String>,
}

/// Which terminal "Open in terminal" starts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TerminalKind {
    /// The system's terminal: Windows Terminal with its default profile,
    /// Terminal.app, the desktop's terminal on Linux.
    #[default]
    System,
    /// PowerShell 7 if installed, else Windows PowerShell (Windows).
    PowerShell,
    /// Command Prompt (Windows).
    Cmd,
    /// Git Bash from Git for Windows (Windows).
    GitBash,
    /// The default WSL distribution (Windows).
    Wsl,
    /// iTerm 2 (macOS).
    Iterm,
    /// Ghostty (macOS).
    Ghostty,
    /// kitty (macOS).
    Kitty,
    /// Alacritty (macOS).
    Alacritty,
    /// WezTerm (macOS).
    WezTerm,
    /// Warp (macOS).
    Warp,
    /// `command`, run in the project folder.
    Custom,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TerminalSetting {
    #[serde(default)]
    pub kind: TerminalKind,
    /// For `Custom`: command line; `{path}` is replaced by the quoted project folder.
    #[serde(default)]
    pub command: String,
}

fn default_branch() -> String {
    "main".into()
}

impl Default for Defaults {
    fn default() -> Self {
        Self {
            projects_dir: None,
            default_branch: default_branch(),
            default_account_id: None,
            private_repos: true,
            last_template_id: None,
            terminal: TerminalSetting::default(),
            editor: None,
        }
    }
}

/// Which builds the in-app updater offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdateChannel {
    /// Published releases only.
    #[default]
    Stable,
    /// Automatic builds of `main` (plus stable releases when they are newer).
    Nightly,
}

/// Settings of the in-app updater.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateSettings {
    #[serde(default)]
    pub channel: UpdateChannel,
}
