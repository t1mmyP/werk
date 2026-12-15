//! Tauri shell: exposes the `werk-git` core to the web UI as commands.
//!
//! Every command runs on a blocking worker thread so that slow git operations
//! (large status scans, network fetches) never freeze the window.

mod assets;
mod clone;
mod editor;
mod file_history;
mod home;
mod new_project;
mod onboarding;
mod project;
mod settings;
mod team;
mod terminal;
mod tracker;
mod touchdesigner;
mod unity;
mod unreal;
mod updater;

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use serde::Serialize;
use werk_accounts::oauth::{self, DeviceCode, PollResult};
use werk_accounts::{Account, AppSettings, ProjectSettings, Provider, Store, VerifiedIdentity};
use werk_git::{
    BranchInfo, CommitDetails, FileContent, FileDiff, FileLogEntry, GraphRow, RemoteInfo, Repo, RepoInfo,
    StashInfo, StatusEntry, TagInfo, TreeEntry,
};
use tauri::{Manager, State};

struct AppState {
    repo_path: Mutex<Option<PathBuf>>,
    store: Store,
    /// Programs, templates and defaults (werk-settings).
    settings: werk_settings::SettingsStore,
}

type CmdResult<T> = Result<T, String>;

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn current_repo(state: &AppState) -> CmdResult<PathBuf> {
    state.repo_path.lock().unwrap().clone().ok_or_else(|| "no repository open".to_string())
}

/// Opens `path` with the project's account (credentials, SSH key) applied.
fn open_with_auth(store: &Store, path: &Path) -> CmdResult<Repo> {
    let repo = Repo::open(path).map_err(err)?;
    let settings = store.project(repo.workdir()).map_err(err)?;
    let Some(id) = settings.account_id else { return Ok(repo) };
    // A deleted/missing account falls back to system defaults rather than failing.
    let Ok(account) = store.account(&id) else { return Ok(repo) };
    let exe = std::env::current_exe().map_err(err)?;
    Ok(repo.with_auth(werk_accounts::git_auth(&account, &exe)))
}

/// Opens the current repository on a worker thread and runs `f` with it.
async fn with_repo<T, F>(state: State<'_, AppState>, f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Repo) -> werk_git::Result<T> + Send + 'static,
{
    let path = current_repo(&state)?;
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = updater::GitBusy::start();
        let repo = open_with_auth(&store, &path)?;
        f(&repo).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Like [`with_repo`], but for the repository at `repo` when given. Windows
/// bound to one project (file history) pass it, so they keep working when the
/// main window opens another project.
async fn with_repo_at<T, F>(state: State<'_, AppState>, repo: Option<String>, f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce(&Repo) -> werk_git::Result<T> + Send + 'static,
{
    let Some(path) = repo else { return with_repo(state, f).await };
    let store = state.store.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let _busy = updater::GitBusy::start();
        let repo = open_with_auth(&store, Path::new(&path))?;
        f(&repo).map_err(err)
    })
    .await
    .map_err(err)?
}

/// Runs a blocking closure on a worker thread.
async fn blocking<T, F>(f: F) -> CmdResult<T>
where
    T: Send + 'static,
    F: FnOnce() -> CmdResult<T> + Send + 'static,
{
    tauri::async_runtime::spawn_blocking(f).await.map_err(err)?
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Environment {
    git_version: Option<String>,
    lfs_version: Option<String>,
    /// werk.'s own version from `tauri.conf.json`, e.g. `0.1.2` or
    /// `0.1.3-nightly.20261130.42`.
    app_version: String,
    /// "dev", "nightly" or "stable"; see [`build_channel`].
    channel: &'static str,
}

/// Which kind of build is running: `dev` for debug builds (`tauri dev`),
/// `nightly` when the build sets `WERK_CHANNEL=nightly` or the version carries a
/// `-nightly` pre-release tag, otherwise `stable` (tagged releases).
///
/// `version` is the app version from `tauri.conf.json` (what the updater
/// compares), not `CARGO_PKG_VERSION`: the nightly workflow only rewrites the
/// former, so the crate version stays at the last stable release.
fn build_channel(version: &str) -> &'static str {
    if cfg!(debug_assertions) {
        return "dev";
    }
    let declared = option_env!("WERK_CHANNEL").unwrap_or_default();
    if declared.eq_ignore_ascii_case("nightly") || version.contains("-nightly") {
        "nightly"
    } else if declared.eq_ignore_ascii_case("dev") {
        "dev"
    } else {
        "stable"
    }
}

#[tauri::command]
async fn environment(app: tauri::AppHandle) -> Environment {
    let app_version = app.package_info().version.to_string();
    let channel = build_channel(&app_version);
    let (git_version, lfs_version) = tauri::async_runtime::spawn_blocking(|| {
        (werk_git::git_version().ok(), werk_git::GitCli::new(".").lfs_version())
    })
    .await
    .unwrap_or((None, None));
    Environment { git_version, lfs_version, app_version, channel }
}

/// Assigns an account to a repository that has none yet (cloned outside werk.,
/// created via "Create repository", moved folder), so it does not silently
/// fall back to the system git identity. `is_new`: the repository was just
/// created, so the default account applies even without a matching remote.
fn assign_account_if_missing(
    store: &Store,
    defaults: &werk_settings::SettingsStore,
    repo: &Repo,
    is_new: bool,
) -> CmdResult<()> {
    let mut settings = store.project(repo.workdir()).map_err(err)?;
    if settings.account_id.is_some() || settings.system_defaults {
        return Ok(());
    }
    let urls: Vec<String> = repo.remote_urls().map_err(err)?.into_iter().map(|(_, url)| url).collect();
    let cli = repo.cli();
    let default_id = defaults.defaults().ok().and_then(|d| d.default_account_id);
    let fallback = if is_new { default_id.as_deref() } else { None };
    let email = cli.config_get("user.email");
    let Some(account) = store
        .guess_account(&urls, email.as_deref(), default_id.as_deref(), fallback)
        .map_err(err)?
    else {
        return Ok(());
    };
    // Commit identity: fill in only what the repository does not set itself.
    let local = |key: &str| cli.run(&["config", "--local", "--get", key]).ok().filter(|s| !s.trim().is_empty());
    for (key, value) in [("user.name", &account.author_name), ("user.email", &account.author_email)] {
        if local(key).is_none() && !value.trim().is_empty() {
            cli.config_set_local(key, Some(value.trim())).map_err(err)?;
        }
    }
    settings.account_id = Some(account.id);
    store.save_project(repo.workdir(), &settings).map_err(err)
}

async fn activate_repo(state: State<'_, AppState>, path: String, init: bool) -> CmdResult<RepoInfo> {
    let store = state.store.clone();
    let defaults = state.settings.clone();
    let info = blocking(move || {
        let repo = if init { Repo::init(&path) } else { Repo::open(&path) }.map_err(err)?;
        // Never block opening the repository on the account guess.
        if let Err(e) = assign_account_if_missing(&store, &defaults, &repo, init) {
            eprintln!("could not assign an account to {}: {e}", repo.workdir().display());
        }
        repo.info().map_err(err)
    })
    .await?;
    *state.repo_path.lock().unwrap() = Some(PathBuf::from(&info.path));
    Ok(info)
}

#[tauri::command]
async fn open_repo(state: State<'_, AppState>, path: String) -> CmdResult<RepoInfo> {
    activate_repo(state, path, false).await
}

#[tauri::command]
async fn init_repo(state: State<'_, AppState>, path: String) -> CmdResult<RepoInfo> {
    activate_repo(state, path, true).await
}

#[tauri::command]
async fn repo_info(state: State<'_, AppState>) -> CmdResult<RepoInfo> {
    with_repo(state, |r| r.info()).await
}

/// Opens the open project's folder in Explorer / Finder / the desktop's file manager.
#[tauri::command]
fn show_project_folder(state: State<'_, AppState>) -> CmdResult<()> {
    let path = current_repo(&state)?;
    // libgit2 reports the workdir as `D:/x/`; Explorer wants `D:\x`.
    let path: PathBuf = path.components().collect();
    #[cfg(target_os = "windows")]
    let program = "explorer";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(not(any(target_os = "windows", target_os = "macos")))]
    let program = "xdg-open";
    // Explorer exits with 1 even when it opened the window, so only a failed start counts.
    std::process::Command::new(program).arg(&path).spawn().map_err(err)?;
    Ok(())
}

/// Opens the terminal chosen in Settings > General in the open project's folder.
#[tauri::command]
async fn show_project_terminal(state: State<'_, AppState>) -> CmdResult<()> {
    let path: PathBuf = current_repo(&state)?.components().collect();
    let settings = state.settings.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let terminal = settings.defaults().map_err(err)?.terminal;
        terminal::open(&terminal, &path)
    })
    .await
    .map_err(err)?
}

/// Editors installed on this machine (Settings > General, Project settings).
#[tauri::command]
async fn list_editors() -> CmdResult<Vec<editor::EditorInfo>> {
    blocking(|| Ok(editor::detect())).await
}

/// Terminals the Settings > General picker can offer; installed emulators on macOS.
#[tauri::command]
async fn list_terminal_options() -> CmdResult<Vec<terminal::TerminalOption>> {
    blocking(|| Ok(terminal::options())).await
}

/// Icons of the installed editors (editor id → PNG data URL). Separate from
/// [`list_editors`] because reading them is slower; the UI shows names first.
#[tauri::command]
async fn editor_icons() -> CmdResult<std::collections::HashMap<String, String>> {
    blocking(|| {
        Ok(editor::with_icons(editor::detect()).into_iter().filter_map(|e| Some((e.id, e.icon?))).collect())
    })
    .await
}

/// The editor "Open in text editor" uses for the open project, `None` if none is installed.
#[tauri::command]
async fn project_editor(state: State<'_, AppState>) -> CmdResult<Option<editor::EditorInfo>> {
    let path: PathBuf = current_repo(&state)?.components().collect();
    let store = state.store.clone();
    let settings = state.settings.clone();
    blocking(move || resolve_editor(&store, &settings, &path)).await
}

/// Opens the open project's folder in its editor (Ctrl+Alt+E).
#[tauri::command]
async fn show_project_editor(state: State<'_, AppState>) -> CmdResult<()> {
    let path: PathBuf = current_repo(&state)?.components().collect();
    let store = state.store.clone();
    let settings = state.settings.clone();
    blocking(move || {
        let found = resolve_editor(&store, &settings, &path)?.ok_or_else(|| {
            "No text editor found. Install one (e.g. Visual Studio Code or Rider), then pick it in Settings > General."
                .to_string()
        })?;
        editor::open(&found, &path)
    })
    .await
}

fn resolve_editor(
    store: &Store,
    settings: &werk_settings::SettingsStore,
    path: &Path,
) -> CmdResult<Option<editor::EditorInfo>> {
    let repo = Repo::open(path).map_err(err)?;
    let project = store.project(repo.workdir()).map_err(err)?.editor;
    let default = settings.defaults().map_err(err)?.editor;
    Ok(editor::resolve(&editor::detect(), project.as_deref(), default.as_deref()))
}

#[tauri::command]
async fn status(state: State<'_, AppState>) -> CmdResult<Vec<StatusEntry>> {
    with_repo(state, |r| r.status()).await
}

#[tauri::command]
async fn branches(state: State<'_, AppState>) -> CmdResult<Vec<BranchInfo>> {
    with_repo(state, |r| r.branches()).await
}

#[tauri::command]
async fn log(
    state: State<'_, AppState>,
    limit: Option<usize>,
    worktree: Option<bool>,
) -> CmdResult<Vec<GraphRow>> {
    with_repo(state, move |r| r.log_graph(limit.unwrap_or(2000), worktree.unwrap_or(false))).await
}

#[tauri::command]
async fn commit_details(state: State<'_, AppState>, id: String) -> CmdResult<CommitDetails> {
    with_repo(state, move |r| r.commit_details(&id)).await
}

#[tauri::command]
async fn commit_file_diff(
    state: State<'_, AppState>,
    id: String,
    path: String,
    repo: Option<String>,
) -> CmdResult<Option<FileDiff>> {
    with_repo_at(state, repo, move |r| r.commit_file_diff(&id, &path)).await
}

#[tauri::command]
async fn commit_tree_dir(
    state: State<'_, AppState>,
    id: String,
    dir: String,
) -> CmdResult<Vec<TreeEntry>> {
    with_repo(state, move |r| r.commit_tree_dir(&id, &dir)).await
}

#[tauri::command]
async fn commit_file_content(
    state: State<'_, AppState>,
    id: String,
    path: String,
    repo: Option<String>,
) -> CmdResult<FileContent> {
    with_repo_at(state, repo, move |r| r.commit_file_content(&id, &path)).await
}

/// Raw file bytes for previews, sent as a binary IPC response (an ArrayBuffer in JS).
#[tauri::command]
async fn commit_file_bytes(
    state: State<'_, AppState>,
    id: String,
    path: String,
    repo: Option<String>,
) -> CmdResult<tauri::ipc::Response> {
    let bytes = with_repo_at(state, repo, move |r| r.commit_file_bytes(&id, &path)).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Raw bytes of a working-copy file (`source`: "head", "index" or "workdir") for previews.
#[tauri::command]
async fn working_file_bytes(
    state: State<'_, AppState>,
    path: String,
    source: String,
    repo: Option<String>,
) -> CmdResult<tauri::ipc::Response> {
    let bytes = with_repo_at(state, repo, move |r| r.working_file_bytes(&path, &source)).await?;
    Ok(tauri::ipc::Response::new(bytes))
}

#[tauri::command]
async fn working_file_diff(
    state: State<'_, AppState>,
    path: String,
    staged: bool,
) -> CmdResult<Option<FileDiff>> {
    with_repo(state, move |r| r.working_file_diff(&path, staged)).await
}

#[tauri::command]
async fn stage(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<()> {
    with_repo(state, move |r| r.stage(&paths)).await
}

#[tauri::command]
async fn unstage(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<()> {
    with_repo(state, move |r| r.unstage(&paths)).await
}

#[tauri::command]
async fn discard(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<()> {
    with_repo(state, move |r| r.discard(&paths)).await
}

/// Stashes local changes (only `paths` when given), untracked files included.
#[tauri::command]
async fn stash_push(state: State<'_, AppState>, paths: Vec<String>, message: String) -> CmdResult<()> {
    with_repo(state, move |r| r.stash_push(&message, &paths)).await
}

#[tauri::command]
async fn stash_list(state: State<'_, AppState>) -> CmdResult<Vec<StashInfo>> {
    with_repo(state, |r| r.stashes()).await
}

/// Re-applies `stash@{index}`; with `drop` it is removed afterwards (pop).
#[tauri::command]
async fn stash_apply(state: State<'_, AppState>, index: usize, drop: bool) -> CmdResult<String> {
    with_repo(state, move |r| r.cli().stash_apply(index, drop)).await
}

#[tauri::command]
async fn stash_drop(state: State<'_, AppState>, index: usize) -> CmdResult<()> {
    with_repo(state, move |r| r.cli().stash_drop(index)).await
}

/// Takes one whole version of each conflicted file (`keep`: "mine" or "theirs").
#[tauri::command]
async fn resolve_conflicts(state: State<'_, AppState>, paths: Vec<String>, keep: String) -> CmdResult<()> {
    with_repo(state, move |r| r.resolve_conflicts(&paths, &keep)).await
}

/// Finishes the merge / rebase / cherry-pick / revert once its conflicts are resolved.
#[tauri::command]
async fn continue_operation(state: State<'_, AppState>) -> CmdResult<String> {
    with_repo(state, |r| r.continue_operation()).await
}

/// Merges a branch, remote branch or commit into the current branch.
#[tauri::command]
async fn merge(state: State<'_, AppState>, rev: String, no_ff: bool) -> CmdResult<String> {
    with_repo(state, move |r| r.merge(&rev, no_ff)).await
}

#[tauri::command]
async fn revert(state: State<'_, AppState>, id: String) -> CmdResult<String> {
    with_repo(state, move |r| r.revert(&id)).await
}

/// Moves the current branch to `id`; `mode`: "soft", "mixed" or "hard".
#[tauri::command]
async fn reset(state: State<'_, AppState>, id: String, mode: String) -> CmdResult<()> {
    with_repo(state, move |r| r.reset(&id, &mode)).await
}

/// Restores files as they were in commit `id` (`before`: as they were before it).
#[tauri::command]
async fn restore_files(
    state: State<'_, AppState>,
    id: String,
    paths: Vec<String>,
    before: bool,
    repo: Option<String>,
) -> CmdResult<()> {
    with_repo_at(state, repo, move |r| r.restore_files(&id, &paths, before)).await
}

/// Restores one file that was called `from` in that commit to its current name `to`.
#[tauri::command]
async fn restore_file_as(
    state: State<'_, AppState>,
    id: String,
    from: String,
    to: String,
    before: bool,
    repo: Option<String>,
) -> CmdResult<()> {
    with_repo_at(state, repo, move |r| r.restore_file_as(&id, &from, &to, before)).await
}

/// Commits that changed `path`, newest first, following renames.
#[tauri::command]
async fn file_log(state: State<'_, AppState>, path: String, repo: Option<String>) -> CmdResult<Vec<FileLogEntry>> {
    with_repo_at(state, repo, move |r| r.file_log(&path, 2000)).await
}

#[tauri::command]
async fn list_tags(state: State<'_, AppState>) -> CmdResult<Vec<TagInfo>> {
    with_repo(state, |r| r.tags()).await
}

#[tauri::command]
async fn push_tag(state: State<'_, AppState>, remote: String, name: String) -> CmdResult<String> {
    with_repo(state, move |r| r.cli().push_tag(&remote, &name)).await
}

// ---- remotes ---------------------------------------------------------------

#[tauri::command]
async fn list_remotes(state: State<'_, AppState>) -> CmdResult<Vec<RemoteInfo>> {
    with_repo(state, |r| r.remotes_info()).await
}

fn check_remote_name(name: &str) -> CmdResult<()> {
    let ok = !name.is_empty()
        && !name.starts_with(['-', '.'])
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c));
    if ok { Ok(()) } else { Err(format!("\"{name}\" is not a valid remote name")) }
}

#[tauri::command]
async fn remote_add(state: State<'_, AppState>, name: String, url: String) -> CmdResult<()> {
    let name = name.trim().to_string();
    check_remote_name(&name)?;
    with_repo(state, move |r| r.cli().remote_add(&name, url.trim())).await
}

#[tauri::command]
async fn remote_remove(state: State<'_, AppState>, name: String) -> CmdResult<()> {
    with_repo(state, move |r| r.cli().remote_remove(&name)).await
}

#[tauri::command]
async fn remote_rename(state: State<'_, AppState>, name: String, new_name: String) -> CmdResult<()> {
    let new_name = new_name.trim().to_string();
    check_remote_name(&new_name)?;
    with_repo(state, move |r| r.cli().remote_rename(&name, &new_name)).await
}

#[tauri::command]
async fn remote_set_url(state: State<'_, AppState>, name: String, url: String) -> CmdResult<()> {
    with_repo(state, move |r| r.cli().remote_set_url(&name, url.trim())).await
}

#[tauri::command]
async fn fetch_remote(state: State<'_, AppState>, name: String) -> CmdResult<String> {
    with_repo(state, move |r| r.cli().fetch_remote(&name)).await
}

#[tauri::command]
async fn delete_remote_branch(state: State<'_, AppState>, remote: String, branch: String) -> CmdResult<String> {
    with_repo(state, move |r| r.cli().delete_remote_branch(&remote, &branch)).await
}

/// Pushes `branch` to `remote_branch` on `remote` (the push dialog).
#[tauri::command]
async fn push_to(
    state: State<'_, AppState>,
    remote: String,
    branch: String,
    remote_branch: String,
    force: bool,
    set_upstream: bool,
    tags: bool,
) -> CmdResult<String> {
    with_repo(state, move |r| r.push_to(&remote, &branch, &remote_branch, force, set_upstream, tags)).await
}

/// Opens the history of one file in its own window (one window per file).
#[tauri::command]
async fn open_file_history(app: tauri::AppHandle, state: State<'_, AppState>, path: String) -> CmdResult<()> {
    let repo = current_repo(&state)?;
    let repo = repo.to_string_lossy().trim_end_matches(['/', '\\']).to_string();
    file_history::open(&app, &repo, &path)
}

#[tauri::command]
async fn stash_pop(state: State<'_, AppState>) -> CmdResult<String> {
    with_repo(state, |r| r.cli().stash_pop()).await
}

/// Aborts the merge, rebase, cherry-pick or revert that is in progress.
#[tauri::command]
async fn abort_operation(state: State<'_, AppState>) -> CmdResult<()> {
    with_repo(state, |r| {
        let what = match r.info()?.state.as_deref() {
            Some(s @ ("merge" | "rebase" | "cherry-pick" | "revert")) => s.to_string(),
            Some("am") => "am".to_string(),
            _ => return Err(werk_git::Error::Other("no merge or rebase is in progress".into())),
        };
        r.cli().abort(&what)
    })
    .await
}

#[tauri::command]
async fn commit(state: State<'_, AppState>, message: String, amend: bool) -> CmdResult<()> {
    with_repo(state, move |r| r.commit(&message, amend)).await
}

#[tauri::command]
async fn checkout(state: State<'_, AppState>, branch: String, remote: bool) -> CmdResult<()> {
    with_repo(state, move |r| {
        if remote {
            r.cli().checkout_remote(&branch)
        } else {
            r.cli().checkout(&branch)
        }
    })
    .await
}

#[tauri::command]
async fn create_branch(
    state: State<'_, AppState>,
    name: String,
    start: Option<String>,
    checkout: bool,
) -> CmdResult<()> {
    with_repo(state, move |r| r.cli().create_branch(&name, start.as_deref(), checkout)).await
}

#[tauri::command]
async fn delete_branch(state: State<'_, AppState>, name: String, force: bool) -> CmdResult<()> {
    with_repo(state, move |r| r.cli().delete_branch(&name, force)).await
}

#[tauri::command]
async fn create_tag(
    state: State<'_, AppState>,
    name: String,
    target: String,
    message: Option<String>,
    push: bool,
) -> CmdResult<()> {
    with_repo(state, move |r| r.create_tag(&name, &target, message.as_deref(), push)).await
}

#[tauri::command]
async fn delete_tag(state: State<'_, AppState>, name: String, remote: bool) -> CmdResult<()> {
    with_repo(state, move |r| r.delete_tag(&name, remote)).await
}

#[tauri::command]
async fn fetch(state: State<'_, AppState>) -> CmdResult<String> {
    with_repo(state, |r| r.cli().fetch()).await
}

#[tauri::command]
async fn pull(state: State<'_, AppState>, rebase: Option<bool>) -> CmdResult<String> {
    with_repo(state, move |r| r.cli().pull(rebase)).await
}

#[tauri::command]
async fn push(state: State<'_, AppState>) -> CmdResult<String> {
    with_repo(state, |r| r.push()).await
}

// ---- accounts ------------------------------------------------------------

#[tauri::command]
async fn list_accounts(state: State<'_, AppState>) -> CmdResult<Vec<Account>> {
    let store = state.store.clone();
    blocking(move || store.accounts().map_err(err)).await
}

/// `token`: omitted = keep the stored token, "" = remove it, otherwise replace it.
#[tauri::command]
async fn save_account(
    state: State<'_, AppState>,
    account: Account,
    token: Option<String>,
) -> CmdResult<Account> {
    let store = state.store.clone();
    blocking(move || store.save_account(account, token.as_deref()).map_err(err)).await
}

#[tauri::command]
async fn delete_account(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let store = state.store.clone();
    blocking(move || store.delete_account(&id).map_err(err)).await
}

/// Checks a token with the provider's API. Without `token`, uses the token
/// stored for `account_id`.
#[tauri::command]
async fn verify_account(
    provider: Provider,
    host: String,
    username: String,
    token: Option<String>,
    account_id: Option<String>,
) -> CmdResult<VerifiedIdentity> {
    blocking(move || {
        let token = match token.filter(|t| !t.trim().is_empty()) {
            Some(t) => t,
            None => account_id
                .as_deref()
                .map(werk_accounts::secrets::get_token)
                .transpose()
                .map_err(err)?
                .flatten()
                .ok_or("no token entered")?,
        };
        werk_accounts::verify_token(provider, &host, &username, &token).map_err(err)
    })
    .await
}

/// Verifies a pasted token with the provider and creates/updates the account
/// in one step (username and commit identity are filled in automatically).
#[tauri::command]
async fn connect_with_token(
    state: State<'_, AppState>,
    provider: Provider,
    host: String,
    username: String,
    token: String,
    account_id: Option<String>,
) -> CmdResult<Account> {
    let store = state.store.clone();
    blocking(move || {
        let identity = werk_accounts::verify_token(provider, &host, &username, &token).map_err(err)?;
        store
            .upsert_from_token(provider, &host, &token, &identity, account_id.as_deref())
            .map_err(err)
    })
    .await
}

// ---- browser sign-in (GitHub device flow) ---------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct AppSettingsView {
    settings: AppSettings,
    /// True if a GitHub Client ID is available (stored or built in).
    github_login_available: bool,
}

#[tauri::command]
async fn app_settings(state: State<'_, AppState>) -> CmdResult<AppSettingsView> {
    let store = state.store.clone();
    blocking(move || {
        let settings = store.app_settings().map_err(err)?;
        let github_login_available = settings.effective_github_client_id().is_some();
        Ok(AppSettingsView { settings, github_login_available })
    })
    .await
}

#[tauri::command]
async fn save_app_settings(state: State<'_, AppState>, settings: AppSettings) -> CmdResult<()> {
    let store = state.store.clone();
    blocking(move || store.save_app_settings(&settings).map_err(err)).await
}

fn github_client_id(store: &Store) -> CmdResult<String> {
    store
        .app_settings()
        .map_err(err)?
        .effective_github_client_id()
        .ok_or_else(|| "no GitHub OAuth Client ID configured".to_string())
}

#[tauri::command]
async fn github_login_start(state: State<'_, AppState>, host: String) -> CmdResult<DeviceCode> {
    let store = state.store.clone();
    blocking(move || oauth::github_device_start(&host, &github_client_id(&store)?).map_err(err)).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct LoginPoll {
    /// "pending", "slow_down" or "done".
    status: &'static str,
    account: Option<Account>,
}

/// Polls once. On success the token goes straight into the keychain and the
/// account is created/updated – the token never reaches the web UI.
#[tauri::command]
async fn github_login_poll(
    state: State<'_, AppState>,
    host: String,
    device_code: String,
    account_id: Option<String>,
) -> CmdResult<LoginPoll> {
    let store = state.store.clone();
    blocking(move || {
        let client_id = github_client_id(&store)?;
        match oauth::github_device_poll(&host, &client_id, &device_code).map_err(err)? {
            PollResult::Pending => Ok(LoginPoll { status: "pending", account: None }),
            PollResult::SlowDown => Ok(LoginPoll { status: "slow_down", account: None }),
            PollResult::Token(token) => {
                let identity = werk_accounts::verify_token(Provider::GitHub, &host, "", &token)
                    .map_err(err)?;
                let account = store
                    .upsert_from_token(Provider::GitHub, &host, &token, &identity, account_id.as_deref())
                    .map_err(err)?;
                Ok(LoginPoll { status: "done", account: Some(account) })
            }
        }
    })
    .await
}

// ---- project settings ----------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct RemoteView {
    name: String,
    url: String,
    host: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ProjectSettingsView {
    settings: ProjectSettings,
    remotes: Vec<RemoteView>,
    /// Accounts whose host matches one of the remotes.
    suggested_account_ids: Vec<String>,
    /// Identity git currently resolves for this repo (local > global config).
    effective_name: Option<String>,
    effective_email: Option<String>,
}

#[tauri::command]
async fn project_settings(state: State<'_, AppState>) -> CmdResult<ProjectSettingsView> {
    let path = current_repo(&state)?;
    let store = state.store.clone();
    blocking(move || {
        let repo = Repo::open(&path).map_err(err)?;
        let settings = store.project(repo.workdir()).map_err(err)?;
        let remotes: Vec<RemoteView> = repo
            .remote_urls()
            .map_err(err)?
            .into_iter()
            .map(|(name, url)| RemoteView { host: werk_accounts::host_of_url(&url), name, url })
            .collect();
        let urls: Vec<String> = remotes.iter().map(|r| r.url.clone()).collect();
        let suggested_account_ids =
            store.matching_accounts(&urls).map_err(err)?.into_iter().map(|a| a.id).collect();
        let cli = repo.cli();
        Ok(ProjectSettingsView {
            settings,
            remotes,
            suggested_account_ids,
            effective_name: cli.config_get("user.name"),
            effective_email: cli.config_get("user.email"),
        })
    })
    .await
}

/// Saves the settings and writes the resulting commit identity into the repo's
/// local git config, so commits made outside werk. (terminal, engine plugins)
/// use the same identity.
#[tauri::command]
async fn save_project_settings(
    state: State<'_, AppState>,
    settings: ProjectSettings,
) -> CmdResult<()> {
    let path = current_repo(&state)?;
    let store = state.store.clone();
    blocking(move || {
        let clean = |v: Option<String>| v.map(|s| s.trim().to_string()).filter(|s| !s.is_empty());
        let account_id = clean(settings.account_id);
        let repo = Repo::open(&path).map_err(err)?;
        // Start-screen flags are not part of this form; keep what is stored.
        let stored = store.project(repo.workdir()).map_err(err)?;
        let settings = ProjectSettings {
            favorite: stored.favorite,
            archived: stored.archived,
            group: stored.group,
            // Saving without an account is a deliberate choice: stop auto-assigning.
            system_defaults: account_id.is_none(),
            account_id,
            author_name: clean(settings.author_name),
            author_email: clean(settings.author_email),
            display_name: clean(settings.display_name),
            editor: clean(settings.editor),
        };
        let account = match &settings.account_id {
            Some(id) => Some(store.account(id).map_err(err)?),
            None => None,
        };
        let pick = |over: &Option<String>, from_account: Option<&String>| {
            over.clone().or_else(|| from_account.filter(|s| !s.is_empty()).cloned())
        };
        let name = pick(&settings.author_name, account.as_ref().map(|a| &a.author_name));
        let email = pick(&settings.author_email, account.as_ref().map(|a| &a.author_email));
        // Only write values we have; never wipe an identity the user set by hand.
        let cli = repo.cli();
        if let Some(n) = &name {
            cli.config_set_local("user.name", Some(n)).map_err(err)?;
        }
        if let Some(e) = &email {
            cli.config_set_local("user.email", Some(e)).map_err(err)?;
        }
        store.save_project(repo.workdir(), &settings).map_err(err)
    })
    .await
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .plugin(tauri_plugin_updater::Builder::new().build())
        .manage(updater::UpdateState::default())
        .setup(|app| {
            let dir = app.path().app_config_dir()?;
            app.manage(AppState {
                repo_path: Mutex::new(None),
                store: Store::new(&dir),
                settings: werk_settings::SettingsStore::new(&dir),
            });
            updater::spawn_background_checks(app.handle().clone());
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            environment,
            open_repo,
            init_repo,
            repo_info,
            show_project_folder,
            show_project_terminal,
            show_project_editor,
            project_editor,
            list_editors,
            editor_icons,
            list_terminal_options,
            status,
            branches,
            log,
            commit_details,
            commit_file_diff,
            commit_tree_dir,
            commit_file_content,
            commit_file_bytes,
            working_file_bytes,
            working_file_diff,
            stage,
            unstage,
            discard,
            stash_push,
            stash_pop,
            stash_list,
            stash_apply,
            stash_drop,
            resolve_conflicts,
            continue_operation,
            merge,
            revert,
            reset,
            restore_files,
            restore_file_as,
            file_log,
            open_file_history,
            list_tags,
            push_tag,
            list_remotes,
            remote_add,
            remote_remove,
            remote_rename,
            remote_set_url,
            fetch_remote,
            delete_remote_branch,
            push_to,
            abort_operation,
            commit,
            checkout,
            create_branch,
            create_tag,
            delete_tag,
            delete_branch,
            fetch,
            pull,
            push,
            list_accounts,
            save_account,
            delete_account,
            verify_account,
            connect_with_token,
            app_settings,
            save_app_settings,
            github_login_start,
            github_login_poll,
            project_settings,
            save_project_settings,
            unreal::unreal_asset,
            unreal::unreal_scene,
            unity::unity_scene,
            assets::assets_list,
            assets::asset_detail,
            assets::asset_preview_members,
            assets::asset_dependencies,
            assets::asset_browse_dir,
            assets::asset_file_picture,
            assets::asset_remote_host,
            assets::asset_create,
            assets::asset_update,
            assets::asset_delete,
            assets::asset_publish,
            assets::asset_sync,
            assets::asset_restore,
            assets::asset_test_state,
            assets::asset_test_keep,
            assets::asset_test_discard,
            assets::asset_member_path,
            assets::asset_thumbnail,
            assets::asset_thumbnail_auto,
            assets::asset_image_file,
            assets::asset_clipboard_image,
            assets::open_asset_window,
            touchdesigner::touchdesigner_file,
            home::project_readme,
            home::readme_image,
            home::repo_stats,
            home::repo_access,
            home::invite_people,
            home::remove_person,
            tracker::tracker_context,
            tracker::tracker_list,
            tracker::tracker_detail,
            tracker::tracker_comment,
            tracker::tracker_update,
            tracker::tracker_create,
            tracker::tracker_merge,
            tracker::tracker_labels,
            tracker::tracker_set_labels,
            tracker::tracker_checkout,
            tracker::release_list,
            tracker::release_create,
            tracker::release_update,
            tracker::release_delete,
            tracker::release_generate_notes,
            tracker::local_tags,
            project::project_overview,
            project::setup_project,
            project::set_project_flags,
            project::set_project_group,
            project::rename_project_group,
            project::project_meta,
            project::save_project_meta,
            project::project_engine_status,
            project::launch_project,
            project::lfs_status,
            project::set_lfs_enabled,
            settings::open_settings,
            settings::list_programs,
            settings::save_program,
            settings::reset_program,
            settings::add_installation,
            settings::remove_installation,
            settings::unhide_installations,
            settings::list_templates,
            settings::save_template,
            settings::delete_template,
            settings::get_defaults,
            settings::save_defaults,
            settings::hosting_namespaces,
            team::list_team,
            team::save_team_member,
            team::delete_team_member,
            team::lookup_host_user,
            team::scan_team_candidates,
            new_project::check_project_target,
            new_project::project_slug,
            new_project::create_project,
            new_project::engine_presets,
            new_project::engine_preset_thumbnail,
            onboarding::scan_git_repos,
            clone::open_clone_window,
            clone::account_repos,
            clone::clone_folder_name,
            clone::check_clone_target,
            clone::clone_repo,
            clone::finish_clone,
            updater::update_status,
            updater::update_check,
            updater::update_set_channel,
            updater::update_download,
            updater::update_apply,
        ])
        .run(tauri::generate_context!())
        .expect("error while running werk.");
}
