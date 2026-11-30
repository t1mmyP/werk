//! Self-update via `tauri-plugin-updater`.
//!
//! The app asks GitHub Releases for a `latest.json` (written by the release
//! workflow), downloads the signed bundle and installs it. The UI lives in the
//! "Updates" section of the settings window; the main window only shows a hint
//! that links there.
//!
//! Flow: [`update_check`] → [`update_download`] (progress events) →
//! [`update_apply`] (installs and restarts). A background task checks on
//! start-up and every few hours and tells every window via
//! `werk://update-available`.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

use crate::{err, CmdResult};

/// Where the stable channel's update manifest lives. `releases/latest` never
/// points at drafts or pre-releases, so nothing reaches users before the
/// release is published on GitHub.
const STABLE_ENDPOINT: &str = "https://github.com/t1mmyP/werk/releases/latest/download/latest.json";

/// First background check after start-up, then every [`CHECK_EVERY`].
const FIRST_CHECK: Duration = Duration::from_secs(8);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);

pub const EVENT_AVAILABLE: &str = "werk://update-available";
pub const EVENT_PROGRESS: &str = "werk://update-progress";

// ---- git activity guard -----------------------------------------------------

/// Number of git operations running right now. Installing restarts the app,
/// which must not cut a push, pull or clone in half.
static GIT_BUSY: AtomicUsize = AtomicUsize::new(0);

/// Counts as a running git operation while alive.
pub struct GitBusy;

impl GitBusy {
    pub fn start() -> Self {
        GIT_BUSY.fetch_add(1, Ordering::SeqCst);
        GitBusy
    }
}

impl Drop for GitBusy {
    fn drop(&mut self) {
        GIT_BUSY.fetch_sub(1, Ordering::SeqCst);
    }
}

fn git_busy() -> bool {
    GIT_BUSY.load(Ordering::SeqCst) > 0
}

// ---- state ------------------------------------------------------------------

#[derive(Default)]
pub struct UpdateState {
    /// The update the last check found.
    found: Mutex<Option<Update>>,
    /// Its downloaded, not yet installed bundle.
    bytes: Mutex<Option<Vec<u8>>>,
    /// A download is running (the UI may be reopened meanwhile).
    downloading: Mutex<bool>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct UpdateInfo {
    pub version: String,
    /// Release notes (Markdown).
    pub notes: Option<String>,
    /// Release date, seconds since the epoch.
    pub date: Option<i64>,
}

impl From<&Update> for UpdateInfo {
    fn from(u: &Update) -> Self {
        UpdateInfo {
            version: u.version.clone(),
            notes: u.body.clone().filter(|s| !s.trim().is_empty()),
            date: u.date.map(|d| d.unix_timestamp()),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateStatus {
    pub current_version: String,
    /// False in builds without an updater key (local builds).
    pub enabled: bool,
    pub available: Option<UpdateInfo>,
    pub downloading: bool,
    pub downloaded: bool,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Progress {
    downloaded: u64,
    total: Option<u64>,
}

/// Builds without a public key in `tauri.conf.json` cannot verify updates.
fn enabled(app: &AppHandle) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|c| c.get("pubkey"))
        .and_then(|k| k.as_str())
        .is_some_and(|k| !k.trim().is_empty())
}

fn status(app: &AppHandle) -> UpdateStatus {
    let state = app.state::<UpdateState>();
    let available = state.found.lock().unwrap().as_ref().map(UpdateInfo::from);
    let downloading = *state.downloading.lock().unwrap();
    let downloaded = state.bytes.lock().unwrap().is_some();
    UpdateStatus {
        current_version: app.package_info().version.to_string(),
        enabled: enabled(app),
        available,
        downloading,
        downloaded,
    }
}

/// Asks the endpoint for a newer version and remembers the result.
async fn check(app: &AppHandle) -> CmdResult<Option<UpdateInfo>> {
    if !enabled(app) {
        return Err("This build of werk. cannot update itself (no updater key).".into());
    }
    let url = STABLE_ENDPOINT.parse().map_err(err)?;
    let update = app
        .updater_builder()
        .endpoints(vec![url])
        .map_err(err)?
        .build()
        .map_err(err)?
        .check()
        .await
        .map_err(err)?;

    let state = app.state::<UpdateState>();
    let info = update.as_ref().map(UpdateInfo::from);
    let mut found = state.found.lock().unwrap();
    // A different version than the one already downloaded: drop the old bundle.
    if found.as_ref().map(|u| &u.version) != update.as_ref().map(|u| &u.version) {
        *state.bytes.lock().unwrap() = None;
    }
    *found = update;
    drop(found);

    if let Some(info) = &info {
        let _ = app.emit(EVENT_AVAILABLE, info);
    }
    Ok(info)
}

/// Checks shortly after start-up and then every few hours. Errors (offline,
/// no release yet) are ignored; the settings show them on a manual check.
pub fn spawn_background_checks(app: AppHandle) {
    // `tauri dev` runs the version from the source tree: no nagging there.
    if cfg!(debug_assertions) || !enabled(&app) {
        return;
    }
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            let _ = check(&app).await;
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

// ---- commands -----------------------------------------------------------------

#[tauri::command]
pub fn update_status(app: AppHandle) -> UpdateStatus {
    status(&app)
}

#[tauri::command]
pub async fn update_check(app: AppHandle) -> CmdResult<UpdateStatus> {
    check(&app).await?;
    Ok(status(&app))
}

/// Downloads the found update; progress goes out as `werk://update-progress`.
#[tauri::command]
pub async fn update_download(app: AppHandle, state: State<'_, UpdateState>) -> CmdResult<UpdateStatus> {
    let update = state.found.lock().unwrap().clone().ok_or("no update available")?;
    if state.bytes.lock().unwrap().is_some() {
        return Ok(status(&app));
    }
    {
        let mut downloading = state.downloading.lock().unwrap();
        if *downloading {
            return Err("the update is already downloading".into());
        }
        *downloading = true;
    }

    let mut downloaded: u64 = 0;
    let events = app.clone();
    let result = update
        .download(
            move |chunk, total| {
                downloaded += chunk as u64;
                let _ = events.emit(EVENT_PROGRESS, Progress { downloaded, total });
            },
            || {},
        )
        .await;

    *state.downloading.lock().unwrap() = false;
    let bytes = result.map_err(err)?;
    *state.bytes.lock().unwrap() = Some(bytes);
    Ok(status(&app))
}

/// Installs the downloaded update and restarts werk. Refuses while a git
/// operation is running. On Windows the installer closes the app itself.
#[tauri::command]
pub async fn update_apply(app: AppHandle, state: State<'_, UpdateState>) -> CmdResult<()> {
    if git_busy() {
        return Err("A git operation is still running. Install the update when it has finished.".into());
    }
    let update = state.found.lock().unwrap().clone().ok_or("no update available")?;
    // Cloned, not taken: a failed install can be retried without downloading again.
    let bytes = state.bytes.lock().unwrap().clone().ok_or("the update has not been downloaded yet")?;
    let installed = tauri::async_runtime::spawn_blocking(move || update.install(&bytes).map_err(err))
        .await
        .map_err(err)?;
    installed?;
    app.restart();
}
