//! Cloning: the separate "Clone" window, the repository lists of the git
//! accounts, and `git clone` with an account's credentials.
//!
//! Progress is reported as `werk://clone-progress` events; a finished clone is
//! announced to the main window with `werk://project-cloned` (path), and
//! "Open" in the clone window sends `werk://open-project` (path).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_clipboard_manager::ClipboardExt;
use werk_accounts::hosting::{self, RemoteRepo};
use werk_accounts::{Account, ProjectSettings};
use werk_git::{GitCli, Repo};

use crate::{blocking, err, AppState, CmdResult};

/// Label of the clone window (also used in `capabilities/clone.json`).
pub const CLONE_WINDOW: &str = "clone";
const PROGRESS_EVENT: &str = "werk://clone-progress";
const PREFILL_EVENT: &str = "werk://clone-prefill";
const CLONED_EVENT: &str = "werk://project-cloned";
const OPEN_EVENT: &str = "werk://open-project";

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClonePrefill {
    #[serde(default)]
    url: Option<String>,
    #[serde(default)]
    account_id: Option<String>,
    /// `url` came from the clipboard: only fill it into an empty field.
    #[serde(default)]
    from_clipboard: bool,
}

/// True for text that is clearly a git remote: scp-like `user@host:path`,
/// `ssh://` / `git://`, an `https` URL ending in `.git`, or an `https` URL of
/// the form `host/owner/repo` on a known git host or the host of an account.
fn looks_like_git_url(text: &str, account_hosts: &[String]) -> bool {
    let t = text.trim();
    if t.is_empty() || t.len() > 500 || t.contains(char::is_whitespace) {
        return false;
    }
    if t.starts_with("ssh://") || t.starts_with("git://") || t.starts_with("git+ssh://") {
        return true;
    }
    if let Some((user_host, path)) = t.split_once(':') {
        if let Some((user, host)) = user_host.split_once('@') {
            if !user.is_empty() && host.contains('.') && !path.starts_with("//") && path.contains('/') {
                return true;
            }
        }
    }
    let Some(rest) = t.strip_prefix("https://").or_else(|| t.strip_prefix("http://")) else { return false };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority.rsplit('@').next().unwrap_or(authority).to_ascii_lowercase();
    let path = path.split(['?', '#']).next().unwrap_or("").trim_end_matches('/');
    if path.ends_with(".git") {
        return true;
    }
    const KNOWN: [&str; 4] = ["github.com", "gitlab.com", "bitbucket.org", "codeberg.org"];
    let known = KNOWN.contains(&host.as_str()) || account_hosts.iter().any(|h| h.eq_ignore_ascii_case(&host));
    // owner/repo exactly (GitLab: groups/sub/repo) – not a file, issue or PR page.
    let segments: Vec<&str> = path.split('/').filter(|s| !s.is_empty()).collect();
    known && segments.len() >= 2 && !segments.iter().any(|s| *s == "-" || *s == "blob" || *s == "tree" || *s == "issues" || *s == "pull")
}

/// A git URL from the clipboard, if there is one.
fn clipboard_git_url(app: &AppHandle, state: &AppState) -> Option<String> {
    let text = app.clipboard().read_text().ok()?;
    let hosts: Vec<String> = state.store.accounts().unwrap_or_default().into_iter().map(|a| a.host).collect();
    looks_like_git_url(&text, &hosts).then(|| text.trim().to_string())
}

/// Opens the clone window (or focuses it), optionally prefilled with a URL and account.
#[tauri::command]
pub async fn open_clone_window(
    app: AppHandle,
    state: State<'_, AppState>,
    url: Option<String>,
    account_id: Option<String>,
) -> CmdResult<()> {
    let from_clipboard = url.is_none();
    let url = url.or_else(|| clipboard_git_url(&app, &state));
    let prefill = ClonePrefill { from_clipboard: from_clipboard && url.is_some(), url, account_id };
    if let Some(w) = app.get_webview_window(CLONE_WINDOW) {
        let _ = w.unminimize();
        w.show().map_err(err)?;
        w.set_focus().map_err(err)?;
        w.emit(PREFILL_EVENT, &prefill).map_err(err)?;
        return Ok(());
    }
    // The window reads its prefill from the URL fragment on start.
    let fragment = serde_json::to_string(&prefill).map_err(err)?;
    let mut builder = WebviewWindowBuilder::new(
        &app,
        CLONE_WINDOW,
        WebviewUrl::App(format!("clone.html#{}", urlencoding(&fragment)).into()),
    )
    .title("werk. – Clone")
    // Own title bar; the page sizes the window to its content and shows it.
    .decorations(false)
    .resizable(false)
    .visible(false)
    .inner_size(520.0, 200.0);
    if let Some(main) = app.get_webview_window("main") {
        builder = builder.parent(&main).map_err(err)?;
    }
    builder.build().map_err(err)?;
    Ok(())
}

pub(crate) fn urlencoding(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Repositories the account can clone.
#[tauri::command]
pub async fn account_repos(state: State<'_, AppState>, account_id: String) -> CmdResult<Vec<RemoteRepo>> {
    let store = state.store.clone();
    blocking(move || {
        let account = store.account(&account_id).map_err(err)?;
        hosting::list_repos(&account).map_err(err)
    })
    .await
}

/// Folder name git would pick for `url`: last path segment without `.git`.
#[tauri::command]
pub fn clone_folder_name(url: String) -> String {
    let trimmed = url.trim().trim_end_matches(['/', '\\']);
    let last = trimmed.rsplit(['/', '\\', ':']).next().unwrap_or("");
    last.strip_suffix(".git").unwrap_or(last).to_string()
}

/// `None` if `parent/folder` can be cloned into, otherwise the reason.
#[tauri::command]
pub async fn check_clone_target(parent_dir: String, folder_name: String) -> CmdResult<Option<String>> {
    blocking(move || Ok(target_problem(&parent_dir, &folder_name))).await
}

fn target_problem(parent_dir: &str, folder_name: &str) -> Option<String> {
    let (parent, folder) = (parent_dir.trim(), folder_name.trim());
    if parent.is_empty() || folder.is_empty() {
        return Some("choose a location and a folder name".into());
    }
    if folder.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
        return Some("the folder name contains characters that are not allowed".into());
    }
    let root = Path::new(parent).join(folder);
    match std::fs::read_dir(&root) {
        Ok(entries) => {
            let mut entries = entries;
            entries.next().is_some().then(|| format!("{} already exists and is not empty", root.display()))
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => Some(e.to_string()),
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CloneRequest {
    url: String,
    parent_dir: String,
    folder_name: String,
    #[serde(default)]
    account_id: Option<String>,
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct CloneProgress {
    line: String,
}

/// Clones `url` into `parent_dir/folder_name` with the account's credentials,
/// assigns the account to the new project and returns its path.
#[tauri::command]
pub async fn clone_repo(app: AppHandle, state: State<'_, AppState>, request: CloneRequest) -> CmdResult<String> {
    let store = state.store.clone();
    let settings = state.settings.clone();
    let events = app.clone();
    let path = blocking(move || {
        let _busy = crate::updater::GitBusy::start();
        let app = events;
        let url = request.url.trim().to_string();
        if url.is_empty() {
            return Err("enter the URL of the repository".to_string());
        }
        if let Some(problem) = target_problem(&request.parent_dir, &request.folder_name) {
            return Err(problem);
        }
        let account: Option<Account> = match request.account_id.as_deref().filter(|s| !s.is_empty()) {
            Some(id) => Some(store.account(id).map_err(err)?),
            None => None,
        };
        let parent = PathBuf::from(request.parent_dir.trim());
        std::fs::create_dir_all(&parent).map_err(err)?;
        let root = parent.join(request.folder_name.trim());
        let root_arg = root.to_string_lossy().into_owned();

        let auth = match &account {
            Some(a) => werk_accounts::git_auth(a, &std::env::current_exe().map_err(err)?),
            None => Default::default(),
        };
        let cli = GitCli::new(&parent).with_auth(auth.clone());
        let _ = app.emit(PROGRESS_EVENT, CloneProgress { line: format!("Cloning into {}", root.display()) });
        let progress = |line: &str| {
            let _ = app.emit(PROGRESS_EVENT, CloneProgress { line: line.to_string() });
        };
        // Clone without checkout, then check out as a second step. During a
        // checkout inside `git clone`, Git LFS installs its hooks, and Git 2.45.1
        // aborts the clone when a hook shows up ("active `post-checkout` hook
        // found during `git clone`"). Outside the clone the check does not apply,
        // so this works with every Git version and keeps clone protection on.
        cli.run_with_progress(&["clone", "--progress", "--no-checkout", "--", &url, &root_arg], progress)
            .map_err(err)?;
        let checkout = GitCli::new(&root).with_auth(auth);
        // An empty repository has no HEAD yet: nothing to check out.
        if checkout.run(&["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok() {
            let _ = app.emit(PROGRESS_EVENT, CloneProgress { line: "Checking out files".into() });
            checkout.run_with_progress(&["checkout", "--force", "--progress"], progress).map_err(err)?;
        }

        // Commit identity + account, like a project created in werk.
        let repo = Repo::open(&root).map_err(err)?;
        if let Some(a) = &account {
            let cli = repo.cli();
            for (key, value) in [("user.name", &a.author_name), ("user.email", &a.author_email)] {
                if !value.trim().is_empty() {
                    cli.config_set_local(key, Some(value.trim())).map_err(err)?;
                }
            }
            store
                .save_project(repo.workdir(), &ProjectSettings { account_id: Some(a.id.clone()), ..Default::default() })
                .map_err(err)?;
        }
        // Next clone starts in the same place.
        if let Ok(mut d) = settings.defaults() {
            d.projects_dir = Some(parent.display().to_string());
            let _ = settings.save_defaults(&d);
        }
        Ok(repo.workdir().display().to_string())
    })
    .await?;
    let path = path.trim_end_matches(['/', '\\']).to_string();
    let _ = app.emit(CLONED_EVENT, &path);
    Ok(path)
}

/// Closes the clone window; with `open`, the main window opens the project.
#[tauri::command]
pub async fn finish_clone(app: AppHandle, path: Option<String>) -> CmdResult<()> {
    if let Some(path) = path {
        app.emit(OPEN_EVENT, &path).map_err(err)?;
        if let Some(main) = app.get_webview_window("main") {
            let _ = main.set_focus();
        }
    }
    if let Some(w) = app.get_webview_window(CLONE_WINDOW) {
        w.close().map_err(err)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names() {
        assert_eq!(clone_folder_name("https://github.com/me/moon-fall.git".into()), "moon-fall");
        assert_eq!(clone_folder_name("git@github.com:me/moon-fall.git".into()), "moon-fall");
        assert_eq!(clone_folder_name("git@host:repo".into()), "repo");
        assert_eq!(clone_folder_name("https://gitlab.com/g/sub/x/".into()), "x");
    }

    #[test]
    fn git_urls_in_clipboard() {
        let hosts = vec!["git.studio.dev".to_string()];
        for yes in [
            "https://github.com/me/moon-fall",
            "https://github.com/me/moon-fall.git",
            "  git@github.com:me/moon-fall.git\n",
            "ssh://git@host:2222/me/x.git",
            "https://example.com/some/repo.git",
            "https://git.studio.dev/team/game",
            "https://gitlab.com/group/sub/repo",
        ] {
            assert!(looks_like_git_url(yes, &hosts), "{yes}");
        }
        for no in [
            "",
            "hello world",
            "https://github.com/me",
            "https://github.com/me/x/blob/main/README.md",
            "https://github.com/me/x/pull/3",
            "https://example.com/a/b",
            r"C:\Projects\game",
            "mailto:tim@example.com",
        ] {
            assert!(!looks_like_git_url(no, &hosts), "{no}");
        }
    }
}
