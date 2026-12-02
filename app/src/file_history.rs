//! The file history window: every commit that changed one file, in its own
//! window so it can sit next to the main window.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use serde::Serialize;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::{clone::urlencoding, err, CmdResult};

#[derive(Serialize)]
struct Target<'a> {
    repo: &'a str,
    path: &'a str,
}

/// Opens (or focuses) the history window of `path` in the repository at `repo`.
pub fn open(app: &AppHandle, repo: &str, path: &str) -> CmdResult<()> {
    // One window per file; labels allow only a few characters, so hash the target.
    let mut h = DefaultHasher::new();
    (repo, path).hash(&mut h);
    let label = format!("file-history-{:016x}", h.finish());
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.unminimize();
        w.show().map_err(err)?;
        w.set_focus().map_err(err)?;
        return Ok(());
    }
    let fragment = serde_json::to_string(&Target { repo, path }).map_err(err)?;
    let name = path.rsplit('/').next().unwrap_or(path);
    let mut builder = WebviewWindowBuilder::new(
        app,
        &label,
        WebviewUrl::App(format!("history.html#{}", urlencoding(&fragment)).into()),
    )
    .title(format!("{name} – History"))
    .inner_size(1100.0, 720.0)
    .min_inner_size(640.0, 420.0);
    // Own title bar (like the settings window); macOS keeps its traffic lights.
    #[cfg(target_os = "macos")]
    {
        builder = builder.title_bar_style(tauri::TitleBarStyle::Overlay).hidden_title(true);
    }
    #[cfg(not(target_os = "macos"))]
    {
        builder = builder.decorations(false);
    }
    builder.build().map_err(err)?;
    Ok(())
}
