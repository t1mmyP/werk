//! Commands of the settings window: programs, templates, defaults, and the
//! hosting lookups the "New project" flow needs.

use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use werk_accounts::hosting::{self, Namespace};
use werk_settings::{Defaults, EngineKind, Program, Template};

use crate::{blocking, err, AppState, CmdResult};

/// Label of the settings window (also used in `capabilities/settings.json`).
pub const SETTINGS_WINDOW: &str = "settings";

/// Opens the settings window (or focuses it) on `section`
/// ("general", "accounts", "programs", "templates", "updates").
#[tauri::command]
pub async fn open_settings(app: AppHandle, section: Option<String>) -> CmdResult<()> {
    let section = section.unwrap_or_else(|| "general".into());
    if let Some(w) = app.get_webview_window(SETTINGS_WINDOW) {
        let _ = w.unminimize();
        w.show().map_err(err)?;
        w.set_focus().map_err(err)?;
        w.emit("werk://settings-section", &section).map_err(err)?;
        return Ok(());
    }
    let mut builder = WebviewWindowBuilder::new(
        &app,
        SETTINGS_WINDOW,
        WebviewUrl::App(format!("settings.html#{section}").into()),
    )
    .title("werk. – Settings")
    .inner_size(1040.0, 720.0)
    .min_inner_size(780.0, 520.0);
    // Own title bar (ui/src/lib/TitleBar.svelte); macOS keeps its traffic lights.
    #[cfg(target_os = "macos")]
    {
        builder = builder.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    }
    #[cfg(not(target_os = "macos"))]
    {
        builder = builder.decorations(false);
    }
    if let Some(main) = app.get_webview_window("main") {
        builder = builder.parent(&main).map_err(err)?;
    }
    builder.build().map_err(err)?;
    Ok(())
}

// ---- programs --------------------------------------------------------------

/// All programs; `scan` looks for installations on disk (slower).
#[tauri::command]
pub async fn list_programs(state: State<'_, AppState>, scan: Option<bool>) -> CmdResult<Vec<Program>> {
    let s = state.settings.clone();
    blocking(move || s.programs(scan.unwrap_or(true)).map_err(err)).await
}

#[tauri::command]
pub async fn save_program(state: State<'_, AppState>, program: Program) -> CmdResult<Program> {
    let s = state.settings.clone();
    blocking(move || s.save_program(program).map_err(err)).await
}

#[tauri::command]
pub async fn reset_program(state: State<'_, AppState>, kind: EngineKind) -> CmdResult<Program> {
    let s = state.settings.clone();
    blocking(move || s.reset_program_defaults(kind).map_err(err)).await
}

#[tauri::command]
pub async fn add_installation(
    state: State<'_, AppState>,
    kind: EngineKind,
    path: String,
    version: Option<String>,
) -> CmdResult<Program> {
    let s = state.settings.clone();
    blocking(move || s.add_installation(kind, &path, version).map_err(err)).await
}

#[tauri::command]
pub async fn remove_installation(state: State<'_, AppState>, kind: EngineKind, id: String) -> CmdResult<Program> {
    let s = state.settings.clone();
    blocking(move || s.remove_installation(kind, &id).map_err(err)).await
}

#[tauri::command]
pub async fn unhide_installations(state: State<'_, AppState>, kind: EngineKind) -> CmdResult<Program> {
    let s = state.settings.clone();
    blocking(move || s.unhide_installations(kind).map_err(err)).await
}

// ---- templates -------------------------------------------------------------

#[tauri::command]
pub async fn list_templates(state: State<'_, AppState>) -> CmdResult<Vec<Template>> {
    let s = state.settings.clone();
    blocking(move || s.templates().map_err(err)).await
}

/// Saving a built-in template stores it as a new user template.
#[tauri::command]
pub async fn save_template(state: State<'_, AppState>, template: Template) -> CmdResult<Template> {
    let s = state.settings.clone();
    blocking(move || s.save_template(template).map_err(err)).await
}

#[tauri::command]
pub async fn delete_template(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let s = state.settings.clone();
    blocking(move || s.delete_template(&id).map_err(err)).await
}

// ---- defaults --------------------------------------------------------------

#[tauri::command]
pub async fn get_defaults(state: State<'_, AppState>) -> CmdResult<Defaults> {
    let s = state.settings.clone();
    blocking(move || s.defaults().map_err(err)).await
}

#[tauri::command]
pub async fn save_defaults(state: State<'_, AppState>, defaults: Defaults) -> CmdResult<()> {
    let s = state.settings.clone();
    blocking(move || s.save_defaults(&defaults).map_err(err)).await
}

// ---- hosting ---------------------------------------------------------------

/// Personal namespace + organisations/groups the account can create repositories in.
#[tauri::command]
pub async fn hosting_namespaces(state: State<'_, AppState>, account_id: String) -> CmdResult<Vec<Namespace>> {
    let store = state.store.clone();
    blocking(move || {
        let account = store.account(&account_id).map_err(err)?;
        hosting::namespaces(&account).map_err(err)
    })
    .await
}
