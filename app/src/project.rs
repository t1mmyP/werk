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

/// Detection including the TouchDesigner build. Reading it unpacks the .toe
/// with `toeexpand`, but the result is cached per file until it changes.
const FULL_DETECT: DetectOptions = DetectOptions { touchdesigner_version: true };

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
    /// Pinned to the top of the start screen.
    favorite: bool,
    /// Listed under "Archived".
    archived: bool,
    /// The `origin` remote (else the first one).
    origin: Option<OriginView>,
    /// The werk. account assigned to the project.
    account: Option<AccountRef>,
    /// Commit identity git resolves for the repository (local > global config),
    /// shown when no account is assigned.
    git_user: Option<GitUser>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct OriginView {
    /// Remote name, usually `origin`.
    name: String,
    url: String,
    /// e.g. `github.com`; `None` for local paths.
    host: Option<String>,
    /// e.g. `owner/repo`.
    repo: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccountRef {
    id: String,
    label: String,
    provider: werk_accounts::Provider,
    host: String,
    username: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GitUser {
    name: Option<String>,
    email: Option<String>,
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
        favorite: false,
        archived: false,
        origin: None,
        account: None,
        git_user: None,
    };
    let settings = store.project(path).unwrap_or_default();
    view.favorite = settings.favorite;
    view.archived = settings.archived;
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
    let detected = werk_project::detect_with(path, &FULL_DETECT);
    let engine = file.as_ref().and_then(|f| f.engine.clone()).or_else(|| detected.clone());

    if let (Some(own), Some(found)) = (&engine, &detected) {
        if own.kind == found.kind && found.version.is_some() && own.version != found.version {
            view.detected_version = found.version.clone();
        }
    }
    view.name = file.as_ref().and_then(|f| f.project.name.clone()).or(settings.display_name.clone());
    view.icon = werk_project::find_icon(path, file.as_ref(), engine.as_ref()).and_then(|p| icon_data_url(&p));
    view.configured = file.is_some();
    view.engine = engine.map(Into::into);
    view.account = settings.account_id.as_deref().and_then(|id| store.account(id).ok()).map(|a| AccountRef {
        id: a.id,
        label: a.label,
        provider: a.provider,
        host: a.host,
        username: a.username,
    });
    if let Ok(repo) = Repo::open(path) {
        view.branch = repo.info().ok().and_then(|i| i.head_branch);
        view.origin = origin(&repo);
        if view.account.is_none() {
            let config = repo.git2().config().ok();
            let get = |key: &str| {
                config.as_ref().and_then(|c| c.get_string(key).ok()).map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
            };
            let (name, email) = (get("user.name"), get("user.email"));
            if name.is_some() || email.is_some() {
                view.git_user = Some(GitUser { name, email });
            }
        }
    }
    view
}

fn origin(repo: &Repo) -> Option<OriginView> {
    let mut remotes = repo.remote_urls().ok()?;
    remotes.sort_by_key(|(name, _)| name != "origin");
    let (name, url) = remotes.into_iter().find(|(_, url)| !url.is_empty())?;
    Some(OriginView {
        host: werk_accounts::host_of_url(&url),
        repo: werk_accounts::repo_path_of_url(&url),
        name,
        url,
    })
}

#[tauri::command]
pub async fn project_overview(state: State<'_, AppState>, path: String) -> CmdResult<ProjectOverview> {
    let store = state.store.clone();
    blocking(move || Ok(overview(&store, Path::new(&path)))).await
}

/// Pins a project to the top of the start screen and/or moves it to (or out
/// of) the archived section. `None` leaves a flag as it is.
#[tauri::command]
pub async fn set_project_flags(
    state: State<'_, AppState>,
    path: String,
    favorite: Option<bool>,
    archived: Option<bool>,
) -> CmdResult<()> {
    let store = state.store.clone();
    blocking(move || {
        let path = Path::new(&path);
        let mut settings = store.project(path).map_err(err)?;
        if let Some(f) = favorite {
            settings.favorite = f;
        }
        if let Some(a) = archived {
            settings.archived = a;
        }
        store.save_project(path, &settings).map_err(err)
    })
    .await
}

/// Creates `.werk/project.toml` from detection, or refreshes the engine entry of
/// an existing one (keeping name and icon). Reads the TouchDesigner build too.
#[tauri::command]
pub async fn setup_project(state: State<'_, AppState>, path: String) -> CmdResult<ProjectOverview> {
    let store = state.store.clone();
    blocking(move || {
        let root = PathBuf::from(&path);
        let existing = werk_project::load(&root).map_err(err)?;
        let detected = werk_project::detect_with(&root, &FULL_DETECT);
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
        let detected = werk_project::detect_with(&root, &FULL_DETECT);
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

// ---- engine of the open project ---------------------------------------------

/// How the program the project is made with is installed on this machine.
#[derive(Serialize, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum InstallState {
    /// The exact version (or, when the project names none, any version).
    Installed,
    /// An installation whose version could not be read; it may be the right one.
    Unknown,
    /// Only other versions are installed.
    Mismatch,
    /// Not installed at all.
    Missing,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineStatus {
    /// `None` for projects without an engine.
    engine: Option<EngineView>,
    state: InstallState,
    /// Installation "Open project" uses (`None` when only other versions exist).
    matched: Option<werk_settings::Installation>,
    /// All installations of the program, newest first.
    installations: Vec<werk_settings::Installation>,
}

fn project_engine(root: &Path) -> Option<Engine> {
    let saved = werk_project::load(root).ok().flatten().and_then(|f| f.engine);
    let engine = match saved {
        // A saved entry may lack the project file (repo set up from a template
        // before the .uproject existed) or point at one that was moved/renamed.
        // Fill it from the engine's own files, else the editor opens without a project.
        Some(mut e) => {
            let stale = e.project_file.as_deref().is_none_or(|f| !root.join(f).exists());
            // A TouchDesigner entry saved without toeexpand has no build yet.
            if stale || e.version.is_none() {
                if let Some(found) = werk_project::detect_with(root, &FULL_DETECT).filter(|d| d.kind == e.kind) {
                    if stale {
                        e.project_file = found.project_file;
                    }
                    e.version = e.version.or(found.version);
                }
            }
            Some(e)
        }
        None => werk_project::detect_with(root, &FULL_DETECT),
    };
    engine.filter(|e| e.kind != EngineKind::Generic)
}

fn engine_status(settings: &werk_settings::SettingsStore, root: &Path) -> CmdResult<EngineStatus> {
    let Some(engine) = project_engine(root) else {
        return Ok(EngineStatus { engine: None, state: InstallState::Missing, matched: None, installations: vec![] });
    };
    let program = settings.program(engine.kind, true).map_err(err)?;
    let installs: Vec<_> = program.installations.into_iter().filter(|i| Path::new(&i.path).exists()).collect();
    let preferred = |list: &[werk_settings::Installation]| {
        program
            .default_installation
            .as_ref()
            .and_then(|id| list.iter().find(|i| &i.id == id))
            .or_else(|| list.first())
            .cloned()
    };
    let (state, matched) = match engine.version.as_deref() {
        _ if installs.is_empty() => (InstallState::Missing, None),
        None => (InstallState::Installed, preferred(&installs)),
        Some(want) => {
            if let Some(i) = installs.iter().find(|i| i.version.as_deref() == Some(want)) {
                (InstallState::Installed, Some(i.clone()))
            } else if let Some(i) = newer_touchdesigner(&engine, &installs, program.default_installation.as_deref()) {
                (InstallState::Installed, Some(i))
            } else if let Some(i) = installs.iter().find(|i| i.version.is_none()) {
                (InstallState::Unknown, Some(i.clone()))
            } else {
                (InstallState::Mismatch, None)
            }
        }
    };
    Ok(EngineStatus { engine: Some(engine.into()), state, matched, installations: installs })
}

/// TouchDesigner opens files saved by older builds, so any build at least as new
/// as the project's will do. Prefers the default installation if it qualifies,
/// else the closest newer build (least likely to change the file on save).
fn newer_touchdesigner(
    engine: &Engine,
    installs: &[werk_settings::Installation],
    default: Option<&str>,
) -> Option<werk_settings::Installation> {
    use werk_settings::install::compare_versions;
    if engine.kind != EngineKind::TouchDesigner {
        return None;
    }
    let want = engine.version.as_deref()?;
    let mut newer: Vec<_> =
        installs.iter().filter(|i| compare_versions(i.version.as_deref(), Some(want)).is_ge()).collect();
    if let Some(i) = newer.iter().find(|i| Some(i.id.as_str()) == default) {
        return Some((*i).clone());
    }
    newer.sort_by(|a, b| compare_versions(a.version.as_deref(), b.version.as_deref()));
    newer.first().map(|i| (*i).clone())
}

/// Engine of the open project and whether it is installed (sidebar panel).
#[tauri::command]
pub async fn project_engine_status(state: State<'_, AppState>) -> CmdResult<EngineStatus> {
    let root = current_repo(&state)?;
    let settings = state.settings.clone();
    blocking(move || engine_status(&settings, &root)).await
}

/// Opens the project in its engine. `installation_id` picks another installed
/// version than the matching one.
#[tauri::command]
pub async fn launch_project(state: State<'_, AppState>, installation_id: Option<String>) -> CmdResult<()> {
    let root = current_repo(&state)?;
    let settings = state.settings.clone();
    blocking(move || {
        let status = engine_status(&settings, &root)?;
        let engine = status.engine.ok_or("This project has no engine to open it with.")?;
        let install = match installation_id {
            Some(id) => status.installations.into_iter().find(|i| i.id == id),
            None => status.matched,
        }
        .ok_or("No matching installation – add it under Settings → Programs.")?;

        // Join component-wise so the path has native separators throughout.
        let target = engine
            .project_file
            .as_deref()
            .map(|f| f.split('/').filter(|p| !p.is_empty() && *p != ".").fold(root.clone(), |p, c| p.join(c)))
            .unwrap_or_else(|| root.clone());
        let folder = if target.is_file() { target.parent().unwrap_or(&root).to_path_buf() } else { target.clone() };
        let args: Vec<std::ffi::OsString> = match engine.kind {
            EngineKind::Unity => vec!["-projectPath".into(), folder.clone().into()],
            EngineKind::Godot => vec!["--editor".into(), "--path".into(), folder.clone().into()],
            // .uproject / .toe are opened by passing the file.
            _ => vec![target.into()],
        };
        let exe = Path::new(&install.path);
        let mut cmd = if exe.extension().is_some_and(|e| e == "app") {
            // macOS bundle: `open -na Foo.app --args …`
            let mut c = std::process::Command::new("open");
            c.arg("-na").arg(exe).arg("--args").args(&args);
            c
        } else {
            let mut c = std::process::Command::new(exe);
            c.args(&args);
            c
        };
        cmd.current_dir(&folder).spawn().map_err(|e| format!("Could not start {}: {e}", install.path))?;
        Ok(())
    })
    .await
}
