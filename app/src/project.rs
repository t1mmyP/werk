//! Commands around `.werk/project.toml`: start-screen tiles, setup and editing.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::State;
use werk_accounts::Store;
use werk_git::Repo;
use werk_project::{DetectOptions, Engine, EngineKind, ProjectFile, ProjectSection};

use crate::{blocking, current_repo, err, AppState, CmdResult};

/// Icons larger than this are skipped rather than inlined into the page.
const MAX_ICON_BYTES: u64 = 2 * 1024 * 1024;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct EngineView {
    kind: EngineKind,
    version: Option<String>,
    project_file: Option<String>,
}

impl From<Engine> for EngineView {
    fn from(e: Engine) -> Self {
        Self { kind: e.kind, version: e.version, project_file: e.project_file }
    }
}

impl From<EngineView> for Engine {
    fn from(e: EngineView) -> Self {
        let clean = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        Self { kind: e.kind, version: clean(e.version), project_file: clean(e.project_file) }
    }
}

/// One tile on the start screen.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectOverview {
    path: String,
    folder_name: String,
    /// Display name from `.werk/project.toml` (or the older local setting).
    name: Option<String>,
    /// `data:` URL of the project icon.
    icon: Option<String>,
    /// Engine from the project file, else what detection found.
    engine: Option<EngineView>,
    /// True when the repository has a `.werk/project.toml`.
    configured: bool,
    /// The engine's own files report another version than the project file.
    detected_version: Option<String>,
    branch: Option<String>,
    /// The folder no longer exists.
    missing: bool,
    /// The project file exists but could not be read.
    error: Option<String>,
}

fn folder_name(path: &Path) -> String {
    path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| path.display().to_string())
}

fn icon_data_url(path: &Path) -> Option<String> {
    if std::fs::metadata(path).ok()?.len() > MAX_ICON_BYTES {
        return None;
    }
    let ext = path.extension()?.to_string_lossy().to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "svg" => "image/svg+xml",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "ico" => "image/x-icon",
        _ => return None,
    };
    let bytes = std::fs::read(path).ok()?;
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

fn overview(store: &Store, path: &Path) -> ProjectOverview {
    let mut view = ProjectOverview {
        path: path.display().to_string(),
        folder_name: folder_name(path),
        name: None,
        icon: None,
        engine: None,
        configured: false,
        detected_version: None,
        branch: None,
        missing: !path.is_dir(),
        error: None,
    };
    if view.missing {
        return view;
    }
    let file = match werk_project::load(path) {
        Ok(f) => f,
        Err(e) => {
            view.error = Some(e.to_string());
            None
        }
    };
    let detected = werk_project::detect(path);
    let engine = file.as_ref().and_then(|f| f.engine.clone()).or_else(|| detected.clone());

    if let (Some(own), Some(found)) = (&engine, &detected) {
        if own.kind == found.kind && found.version.is_some() && own.version != found.version {
            view.detected_version = found.version.clone();
        }
    }
    let local_name = store.project(path).ok().and_then(|s| s.display_name);
    view.name = file.as_ref().and_then(|f| f.project.name.clone()).or(local_name);
    view.icon = werk_project::find_icon(path, file.as_ref(), engine.as_ref()).and_then(|p| icon_data_url(&p));
    view.configured = file.is_some();
    view.engine = engine.map(Into::into);
    view.branch = Repo::open(path).ok().and_then(|r| r.info().ok()).and_then(|i| i.head_branch);
    view
}

#[tauri::command]
pub async fn project_overview(state: State<'_, AppState>, path: String) -> CmdResult<ProjectOverview> {
    let store = state.store.clone();
    blocking(move || Ok(overview(&store, Path::new(&path)))).await
}

/// Creates `.werk/project.toml` from detection, or refreshes the engine entry of
/// an existing one (keeping name and icon). Reads the TouchDesigner build too.
#[tauri::command]
pub async fn setup_project(state: State<'_, AppState>, path: String) -> CmdResult<ProjectOverview> {
    let store = state.store.clone();
    blocking(move || {
        let root = PathBuf::from(&path);
        let existing = werk_project::load(&root).map_err(err)?;
        let detected = werk_project::detect_with(&root, &DetectOptions { touchdesigner_version: true });
        let file = match existing {
            Some(mut f) => {
                if let Some(found) = detected {
                    // Keep a version we could not read ourselves (e.g. TD without toeexpand).
                    let keep = f.engine.as_ref().filter(|e| e.kind == found.kind).and_then(|e| e.version.clone());
                    f.engine = Some(Engine { version: found.version.clone().or(keep), ..found });
                }
                f
            }
            None => ProjectFile {
                project: ProjectSection {
                    // Carry over the display name that used to be a local setting.
                    name: store.project(&root).ok().and_then(|s| s.display_name),
                    icon: None,
                },
                engine: detected,
                ..ProjectFile::default()
            },
        };
        werk_project::save(&root, &file).map_err(err)?;
        Ok(overview(&store, &root))
    })
    .await
}

/// `.werk/project.toml` of the open repository, as the settings page edits it.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMeta {
    name: Option<String>,
    /// Repo-relative, or an absolute path picked by the user (copied into `.werk/` on save).
    icon: Option<String>,
    engine: Option<EngineView>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProjectMetaView {
    /// `None` when the repository has no `.werk/project.toml` yet.
    meta: Option<ProjectMeta>,
    detected: Option<EngineView>,
    /// Icon currently shown for the project (explicit or found automatically).
    icon_preview: Option<String>,
}

#[tauri::command]
pub async fn project_meta(state: State<'_, AppState>) -> CmdResult<ProjectMetaView> {
    let root = current_repo(&state)?;
    blocking(move || {
        let file = werk_project::load(&root).map_err(err)?;
        let detected = werk_project::detect(&root);
        let engine = file.as_ref().and_then(|f| f.engine.clone()).or_else(|| detected.clone());
        let icon_preview =
            werk_project::find_icon(&root, file.as_ref(), engine.as_ref()).and_then(|p| icon_data_url(&p));
        Ok(ProjectMetaView {
            meta: file.map(|f| ProjectMeta {
                name: f.project.name,
                icon: f.project.icon,
                engine: f.engine.map(Into::into),
            }),
            detected: detected.map(Into::into),
            icon_preview,
        })
    })
    .await
}

#[tauri::command]
pub async fn save_project_meta(state: State<'_, AppState>, meta: ProjectMeta) -> CmdResult<()> {
    let root = current_repo(&state)?;
    blocking(move || {
        let clean = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let mut file = werk_project::load(&root).map_err(err)?.unwrap_or_default();
        file.project.name = clean(meta.name);
        file.project.icon = match clean(meta.icon) {
            Some(icon) => Some(store_icon(&root, &icon)?),
            None => None,
        };
        file.engine = meta.engine.map(Into::into);
        werk_project::save(&root, &file).map_err(err)
    })
    .await
}

/// Keeps icons inside the repository so the whole team sees them: a file picked
/// from outside is copied to `.werk/icon.<ext>`.
fn store_icon(root: &Path, icon: &str) -> CmdResult<String> {
    let path = Path::new(icon);
    if !path.is_absolute() {
        return Ok(icon.replace('\\', "/"));
    }
    if let Some(rel) = werk_project::relative_to(root, path) {
        return Ok(rel);
    }
    let ext = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_else(|| "png".into());
    let dir = root.join(werk_project::DIR);
    std::fs::create_dir_all(&dir).map_err(err)?;
    // Drop older copies with another extension so lookups stay unambiguous.
    for old in ["png", "svg", "jpg", "jpeg", "webp", "ico"] {
        let _ = std::fs::remove_file(dir.join(format!("icon.{old}")));
    }
    let target = dir.join(format!("icon.{ext}"));
    std::fs::copy(path, &target).map_err(err)?;
    Ok(format!("{}/icon.{ext}", werk_project::DIR))
}
