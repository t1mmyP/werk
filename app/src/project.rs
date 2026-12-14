//! Commands around `.werk/project.toml`: start-screen tiles, setup and editing.

use std::path::{Path, PathBuf};

use base64::Engine as _;
use serde::{Deserialize, Serialize};
use tauri::State;
use werk_accounts::Store;
use werk_git::Repo;
use werk_project::{DetectOptions, Engine, EngineKind, ProjectFile, ProjectSection};

use crate::{blocking, current_repo, err, open_with_auth, updater, AppState, CmdResult};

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
    /// The user's own group on the start screen.
    group: Option<String>,
    /// The group (namespace) the project belongs to on its GitLab host.
    host_group: Option<HostGroup>,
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
pub struct HostGroup {
    /// e.g. `gitlab.com`.
    host: String,
    /// Full namespace path, e.g. `studio/clients` for `studio/clients/app`.
    path: String,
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
        group: None,
        host_group: None,
        origin: None,
        account: None,
        git_user: None,
    };
    let settings = store.project(path).unwrap_or_default();
    view.favorite = settings.favorite;
    view.archived = settings.archived;
    view.group = settings.group.clone();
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
        view.host_group = view.origin.as_ref().and_then(|o| gitlab_group(store, o));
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

/// The GitLab group of a remote: everything before the project's own name.
/// GitLab is recognised by the host name or by an account configured for it.
fn gitlab_group(store: &Store, origin: &OriginView) -> Option<HostGroup> {
    let (host, repo) = (origin.host.as_ref()?, origin.repo.as_ref()?);
    let gitlab = host.to_ascii_lowercase().contains("gitlab")
        || store.accounts().unwrap_or_default().iter().any(|a| {
            a.provider == werk_accounts::Provider::GitLab && werk_accounts::hosts_match(&a.host, host)
        });
    let (path, _) = repo.rsplit_once('/')?;
    (gitlab && !path.is_empty()).then(|| HostGroup { host: host.clone(), path: path.to_string() })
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

fn clean_group(group: Option<String>) -> Option<String> {
    group.map(|g| g.trim().to_string()).filter(|g| !g.is_empty())
}

/// Puts a project into one of the user's own start-screen groups, or takes it
/// out again (`None`).
#[tauri::command]
pub async fn set_project_group(state: State<'_, AppState>, path: String, group: Option<String>) -> CmdResult<()> {
    let store = state.store.clone();
    blocking(move || {
        let path = Path::new(&path);
        let mut settings = store.project(path).map_err(err)?;
        settings.group = clean_group(group);
        store.save_project(path, &settings).map_err(err)
    })
    .await
}

/// Renames one of the user's own groups in every project, or dissolves it (`to`
/// is `None`): its projects go back to their host group or to the plain list.
#[tauri::command]
pub async fn rename_project_group(state: State<'_, AppState>, from: String, to: Option<String>) -> CmdResult<()> {
    let store = state.store.clone();
    blocking(move || {
        let to = clean_group(to);
        for key in store.project_paths().map_err(err)? {
            let path = Path::new(&key);
            let mut settings = store.project(path).map_err(err)?;
            if settings.group.as_deref() == Some(from.as_str()) {
                settings.group = to.clone();
                store.save_project(path, &settings).map_err(err)?;
            }
        }
        Ok(())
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

/// Folder of the Unreal install that fits the project (`.../UE_5.7`), for reading
/// engine content such as `/Engine/BasicShapes`. Falls back to any installed version,
/// since engine content rarely changes between versions.
pub(crate) fn unreal_engine_dir(settings: &werk_settings::SettingsStore, root: &Path) -> Option<PathBuf> {
    let fitting = project_engine(root)
        .filter(|e| e.kind == EngineKind::Unreal)
        .and_then(|_| engine_status(settings, root).ok())
        .and_then(|s| s.matched.or_else(|| s.installations.into_iter().next()));
    let any = || {
        let program = settings.program(EngineKind::Unreal, true).ok()?;
        program.installations.into_iter().find(|i| Path::new(&i.path).exists())
    };
    let install = fitting.or_else(any)?;
    Path::new(&install.path).ancestors().find(|d| d.join("Engine/Content").is_dir()).map(Path::to_path_buf)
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

// ---- Git LFS -----------------------------------------------------------------

/// Git LFS in the open repository (project settings toggle).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LfsStatus {
    /// `git lfs version`, `None` when Git LFS is not installed on this computer.
    version: Option<String>,
    /// The LFS filter is configured and the repository's hooks call `git lfs`.
    enabled: bool,
    /// Patterns `.gitattributes` stores with LFS.
    patterns: Vec<String>,
    /// Patterns werk. adds when LFS is turned on and `.gitattributes` has none
    /// (the defaults of the project's program).
    suggested: Vec<String>,
    /// After turning LFS on: `git lfs pull` downloaded the files.
    pulled: bool,
    /// After turning LFS on: why `git lfs pull` failed (LFS itself is set up).
    pull_error: Option<String>,
}

const GITATTRIBUTES: &str = ".gitattributes";

/// Patterns of `.gitattributes` lines that route files through the LFS filter.
fn lfs_patterns(root: &Path) -> Vec<String> {
    let text = std::fs::read_to_string(root.join(GITATTRIBUTES)).unwrap_or_default();
    text.lines()
        .map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| {
            let mut parts = l.split_whitespace();
            let pattern = parts.next()?;
            parts.any(|a| a == "filter=lfs").then(|| pattern.to_string())
        })
        .collect()
}

fn lfs_enabled(cli: &werk_git::GitCli, root: &Path) -> bool {
    let filter = cli.run(&["config", "--get", "filter.lfs.clean"]).is_ok_and(|s| !s.trim().is_empty());
    let hook = cli
        .run(&["rev-parse", "--git-path", "hooks/pre-push"])
        .ok()
        .map(|p| git_path(root, p.trim()))
        .and_then(|p| std::fs::read_to_string(p).ok())
        .is_some_and(|s| s.contains("git lfs") || s.contains("git-lfs"));
    filter && hook
}

/// `rev-parse --git-path` answers relative to the working directory.
fn git_path(root: &Path, path: &str) -> PathBuf {
    let p = Path::new(path);
    if p.is_absolute() { p.to_path_buf() } else { root.join(p) }
}

/// Default LFS patterns (and which of them are lockable) for the project's program.
fn default_lfs(settings: &werk_settings::SettingsStore, root: &Path) -> (Vec<String>, Vec<String>) {
    let kind = project_engine(root).map(|e| e.kind).unwrap_or(EngineKind::Generic);
    settings.program(kind, false).map(|p| (p.lfs_patterns, p.lockable_patterns)).unwrap_or_default()
}

fn read_lfs_status(settings: &werk_settings::SettingsStore, root: &Path) -> LfsStatus {
    let cli = werk_git::GitCli::new(root);
    let version = cli.lfs_version();
    let patterns = lfs_patterns(root);
    let suggested = if patterns.is_empty() { default_lfs(settings, root).0 } else { Vec::new() };
    LfsStatus {
        enabled: version.is_some() && lfs_enabled(&cli, root),
        version,
        patterns,
        suggested,
        pulled: false,
        pull_error: None,
    }
}

#[tauri::command]
pub async fn lfs_status(state: State<'_, AppState>) -> CmdResult<LfsStatus> {
    let root = current_repo(&state)?;
    let settings = state.settings.clone();
    blocking(move || Ok(read_lfs_status(&settings, &root))).await
}

/// Turns Git LFS on (`git lfs install --local`, plus the program's default
/// patterns in `.gitattributes` when it tracks nothing yet) or off
/// (`git lfs uninstall --local`; `.gitattributes` is left as it is).
/// Turning it on also runs `git lfs pull` with the project's account, so files
/// cloned as LFS pointers are replaced by their content; a failed download is
/// reported in `pull_error` without undoing the setup.
#[tauri::command]
pub async fn set_lfs_enabled(state: State<'_, AppState>, enabled: bool) -> CmdResult<LfsStatus> {
    let root = current_repo(&state)?;
    let settings = state.settings.clone();
    let store = state.store.clone();
    blocking(move || {
        let _busy = updater::GitBusy::start();
        let cli = werk_git::GitCli::new(&root);
        if cli.lfs_version().is_none() {
            return Err("Git LFS is not installed on this computer. Install it from https://git-lfs.com first.".into());
        }
        if enabled {
            cli.run(&["lfs", "install", "--local"]).map_err(err)?;
            if lfs_patterns(&root).is_empty() {
                let (lfs, lockable) = default_lfs(&settings, &root);
                append_lfs_attributes(&root, &lfs, &lockable)?;
            }
        } else {
            cli.run(&["lfs", "uninstall", "--local"]).map_err(err)?;
        }
        let mut status = read_lfs_status(&settings, &root);
        if enabled && !status.patterns.is_empty() && has_remote(&root) {
            match open_with_auth(&store, &root).and_then(|repo| repo.cli().run(&["lfs", "pull"]).map_err(err)) {
                Ok(_) => status.pulled = true,
                Err(e) => status.pull_error = Some(e),
            }
        }
        Ok(status)
    })
    .await
}

fn has_remote(root: &Path) -> bool {
    Repo::open(root).and_then(|r| r.remote_urls()).is_ok_and(|r| r.iter().any(|(_, url)| !url.is_empty()))
}

fn append_lfs_attributes(root: &Path, lfs: &[String], lockable: &[String]) -> CmdResult<()> {
    if lfs.is_empty() {
        return Ok(());
    }
    let path = root.join(GITATTRIBUTES);
    let mut text = std::fs::read_to_string(&path).unwrap_or_default();
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    if !text.is_empty() {
        text.push('\n');
    }
    text.push_str("# Git LFS\n");
    for p in lfs {
        let lock = if lockable.contains(p) { " lockable" } else { "" };
        text.push_str(&format!("{p} filter=lfs diff=lfs merge=lfs -text{lock}\n"));
    }
    std::fs::write(&path, text).map_err(err)
}
