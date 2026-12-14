//! The Assets tab: named groups of files with published versions (v001, v002, …)
//! that can be tested or restored. The logic lives in `werk-assets`.

use base64::Engine as _;
use tauri::State;
use werk_assets::{
    AssetDetail, Dependencies, AssetInput, AssetList, AssetSummary, DirtyAction, MemberPreview, PublishResult, RestoreMode,
    RestoreResult,
};
use werk_git::{AssetSyncReport, Repo};

use crate::{current_repo, err, open_with_auth, updater, AppState, CmdResult};

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// Opens the repository at `repo` (asset windows are bound to one project),
/// else the current one, on a worker thread and runs `f` with it.
async fn with_assets<T, F>(state: State<'_, AppState>, repo: Option<String>, f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Repo) -> werk_assets::Result<T> + Send + 'static,
{
    let path = match repo {
        Some(p) => std::path::PathBuf::from(p),
        None => current_repo(&state)?,
    };
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = updater::GitBusy::start();
        let repo = open_with_auth(&store, &path)?;
        f(&repo).map_err(err)
    })
    .await
    .map_err(err)?
}

#[tauri::command]
pub async fn assets_list(state: State<'_, AppState>, repo: Option<String>) -> CmdResult<AssetList> {
    with_assets(state, repo, werk_assets::list).await
}

#[tauri::command]
pub async fn asset_detail(state: State<'_, AppState>, repo: Option<String>, id: String) -> CmdResult<AssetDetail> {
    with_assets(state, repo, move |r| werk_assets::detail(r, &id)).await
}

/// Which files the member patterns cover (live preview while editing).
#[tauri::command]
pub async fn asset_preview_members(state: State<'_, AppState>, repo: Option<String>, members: Vec<String>) -> CmdResult<MemberPreview> {
    with_assets(state, repo, move |r| werk_assets::preview_members(r, &members)).await
}

#[tauri::command]
pub async fn asset_create(state: State<'_, AppState>, repo: Option<String>, input: AssetInput) -> CmdResult<AssetSummary> {
    with_assets(state, repo, move |r| werk_assets::create(r, input)).await
}

#[tauri::command]
pub async fn asset_update(state: State<'_, AppState>, repo: Option<String>, id: String, input: AssetInput) -> CmdResult<AssetSummary> {
    with_assets(state, repo, move |r| werk_assets::update(r, &id, input)).await
}

#[tauri::command]
pub async fn asset_delete(state: State<'_, AppState>, repo: Option<String>, id: String) -> CmdResult<()> {
    with_assets(state, repo, move |r| werk_assets::delete(r, &id)).await
}

#[tauri::command]
pub async fn asset_publish(
    state: State<'_, AppState>,
    repo: Option<String>,
    id: String,
    note: String,
    commit_message: Option<String>,
    push: bool,
) -> CmdResult<PublishResult> {
    with_assets(state, repo, move |r| werk_assets::publish(r, &id, &note, commit_message.as_deref(), push)).await
}

/// Fetches versions others published; with `push`, uploads local ones.
#[tauri::command]
pub async fn asset_sync(state: State<'_, AppState>, repo: Option<String>, push: bool) -> CmdResult<AssetSyncReport> {
    with_assets(state, repo, move |r| werk_assets::sync(r, push)).await
}

#[tauri::command]
pub async fn asset_restore(
    state: State<'_, AppState>,
    repo: Option<String>,
    id: String,
    number: u32,
    mode: RestoreMode,
    dirty: DirtyAction,
) -> CmdResult<RestoreResult> {
    with_assets(state, repo, move |r| werk_assets::restore(r, &id, number, mode, dirty)).await
}

/// The running test, if any (for the banner shown on every tab).
#[tauri::command]
pub async fn asset_test_state(state: State<'_, AppState>, repo: Option<String>) -> CmdResult<Option<werk_assets::TestState>> {
    with_assets(state, repo, werk_assets::test_state).await
}

#[tauri::command]
pub async fn asset_test_keep(state: State<'_, AppState>, repo: Option<String>) -> CmdResult<()> {
    with_assets(state, repo, werk_assets::keep_test).await
}

#[tauri::command]
pub async fn asset_test_discard(state: State<'_, AppState>, repo: Option<String>) -> CmdResult<()> {
    with_assets(state, repo, werk_assets::discard_test).await
}

/// A picked file or folder as a member entry: repo-relative, folders as-is.
#[tauri::command]
pub async fn asset_member_path(state: State<'_, AppState>, repo: Option<String>, path: String) -> CmdResult<Option<String>> {
    let root = match repo {
        Some(p) => std::path::PathBuf::from(p),
        None => current_repo(&state)?,
    };
    let root = std::fs::canonicalize(&root).unwrap_or(root);
    let picked = std::fs::canonicalize(&path).unwrap_or_else(|_| path.into());
    Ok(werk_project::relative_to(&root, &picked).filter(|p| p != "."))
}

/// What asset `id` uses and which other assets use it (read from the files).
#[tauri::command]
pub async fn asset_dependencies(state: State<'_, AppState>, repo: Option<String>, id: String) -> CmdResult<Dependencies> {
    with_assets(state, repo, move |r| werk_assets::dependencies(r, &id)).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BrowseEntry {
    name: String,
    /// Repo-relative, with forward slashes.
    path: String,
    dir: bool,
    size: u64,
    /// Matched by .gitignore (build output, caches, ...).
    ignored: bool,
}

/// One folder of the working copy for the asset file picker: folders first,
/// then files, each sorted by name. `.git` and `.werk` are left out.
#[tauri::command]
pub async fn asset_browse_dir(state: State<'_, AppState>, repo: Option<String>, dir: String) -> CmdResult<Vec<BrowseEntry>> {
    with_assets(state, repo, move |repo| {
        let dir = dir.trim_matches('/').to_string();
        if dir.split('/').any(|s| s == "..") {
            return Err(werk_assets::Error::Other(format!("invalid folder: {dir}")));
        }
        let mut out = Vec::new();
        for entry in std::fs::read_dir(repo.workdir().join(&dir))?.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            // The asset manifests themselves never belong to an asset.
            if name == ".git" || (dir.is_empty() && name == ".werk") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            let path = if dir.is_empty() { name.clone() } else { format!("{dir}/{name}") };
            let ignored = repo.git2().is_path_ignored(&path).unwrap_or(false);
            out.push(BrowseEntry { name, path, dir: meta.is_dir(), size: if meta.is_dir() { 0 } else { meta.len() }, ignored });
        }
        out.sort_by(|a, b| b.dir.cmp(&a.dir).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
        Ok(out)
    })
    .await
}

/// The picture of one file (image, or an Unreal package's editor thumbnail) as a data URL.
#[tauri::command]
pub async fn asset_file_picture(state: State<'_, AppState>, repo: Option<String>, path: String) -> CmdResult<Option<String>> {
    with_assets(state, repo, move |repo| Ok(picture(repo, &path))).await
}

/// The host of the project's main remote (`github.com`, ...), for the publisher's account icon.
#[tauri::command]
pub async fn asset_remote_host(state: State<'_, AppState>, repo: Option<String>) -> CmdResult<Option<String>> {
    with_assets(state, repo, |repo| {
        let remotes = repo.remotes_info()?;
        let main = remotes.iter().find(|r| r.name == "origin").or(remotes.first());
        Ok(main.and_then(|r| werk_accounts::host_of_url(&r.url)))
    })
    .await
}

const IMAGE_EXTS: &[&str] = &["png", "jpg", "jpeg", "webp", "gif"];

fn ext(path: &str) -> String {
    path.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default()
}

fn data_url(mime: &str, bytes: &[u8]) -> String {
    format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))
}

/// The picture for one file: an image as it is, an Unreal package's editor thumbnail.
fn picture(repo: &Repo, path: &str) -> Option<String> {
    let e = ext(path);
    if IMAGE_EXTS.contains(&e.as_str()) {
        let bytes = repo.working_file_bytes(path, "workdir").ok()?;
        let mime = match e.as_str() {
            "jpg" | "jpeg" => "image/jpeg",
            other => return Some(data_url(&format!("image/{other}"), &bytes)),
        };
        return Some(data_url(mime, &bytes));
    }
    if e == "uasset" || e == "umap" {
        let bytes = repo.working_file_bytes(path, "workdir").ok()?;
        let t = werk_uasset::read(&bytes).ok()?.thumbnail?;
        return Some(data_url(t.format.mime(), &t.data));
    }
    None
}

/// The asset's picture as a data URL: its custom picture or the file the
/// manifest names, else one found in its files (see `werk_assets::thumbs`).
#[tauri::command]
pub async fn asset_thumbnail(state: State<'_, AppState>, repo: Option<String>, id: String) -> CmdResult<Option<String>> {
    with_assets(state, repo, move |repo| Ok(werk_assets::thumbs::asset_picture(repo, &id)?.map(|p| p.data_url()))).await
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AutoThumbnail {
    url: String,
    /// The repo-relative file it was taken from.
    source: Option<String>,
}

/// The picture the asset gets without a custom one, for the files `members` cover.
#[tauri::command]
pub async fn asset_thumbnail_auto(
    state: State<'_, AppState>,
    repo: Option<String>,
    members: Vec<String>,
) -> CmdResult<Option<AutoThumbnail>> {
    with_assets(state, repo, move |repo| {
        Ok(werk_assets::thumbs::auto_picture(repo, &members)?.map(|p| AutoThumbnail { url: p.data_url(), source: p.source }))
    })
    .await
}

/// An image file from anywhere on disk (PNG, JPEG, TGA, PSD, …, or an Unreal
/// package's thumbnail) as a PNG data URL for the crop editor.
#[tauri::command]
pub async fn asset_image_file(path: String) -> CmdResult<String> {
    tauri::async_runtime::spawn_blocking(move || {
        werk_assets::thumbs::editable_image(std::path::Path::new(&path)).map(|p| p.data_url()).map_err(err)
    })
    .await
    .map_err(err)?
}

/// The image on the clipboard as a PNG data URL, if there is one.
#[tauri::command]
pub async fn asset_clipboard_image(app: AppHandle) -> CmdResult<Option<String>> {
    use tauri_plugin_clipboard_manager::ClipboardExt;
    let Ok(image) = app.clipboard().read_image() else { return Ok(None) };
    let (width, height, rgba) = (image.width(), image.height(), image.rgba().to_vec());
    tauri::async_runtime::spawn_blocking(move || {
        werk_assets::thumbs::editable_rgba(width, height, rgba).map(|p| Some(p.data_url())).map_err(err)
    })
    .await
    .map_err(err)?
}

#[derive(serde::Serialize)]
struct WindowTarget<'a> {
    repo: &'a str,
    id: &'a str,
}

/// Opens (or focuses) the window of asset `id` in project `repo` (default: the current one).
#[tauri::command]
pub async fn open_asset_window(
    app: AppHandle,
    state: State<'_, AppState>,
    repo: Option<String>,
    id: String,
    name: String,
) -> CmdResult<()> {
    let repo = match repo {
        Some(p) => std::path::PathBuf::from(p),
        None => current_repo(&state)?,
    };
    let repo = repo.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
    // One window per asset; labels allow only a few characters, so hash the target.
    let mut h = DefaultHasher::new();
    (&repo, &id).hash(&mut h);
    let label = format!("asset-{:016x}", h.finish());
    if let Some(w) = app.get_webview_window(&label) {
        let _ = w.unminimize();
        w.show().map_err(err)?;
        w.set_focus().map_err(err)?;
        return Ok(());
    }
    let fragment = serde_json::to_string(&WindowTarget { repo: &repo, id: &id }).map_err(err)?;
    let mut builder = WebviewWindowBuilder::new(
        &app,
        &label,
        WebviewUrl::App(format!("asset.html#{}", crate::clone::urlencoding(&fragment)).into()),
    )
    .title(format!("{name} – Asset"))
    .inner_size(980.0, 760.0)
    .min_inner_size(620.0, 440.0);
    // Own title bar (like the other windows); macOS keeps its traffic lights.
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
