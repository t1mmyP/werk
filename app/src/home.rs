//! The project home page: README, repository statistics and who has access.

use std::collections::HashMap;
use std::path::Path;

use serde::Serialize;
use tauri::State;
use werk_accounts::hosting::{self, Collaborator, InviteResult, Invitee, Role};
use werk_accounts::{Account, Provider, Store};
use werk_git::Repo;

use crate::{blocking, current_repo, err, AppState, CmdResult};

/// READMEs larger than this are cut off.
const MAX_README_BYTES: usize = 512 * 1024;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Readme {
    /// File name as found, e.g. `README.md`.
    name: String,
    content: String,
    markdown: bool,
    truncated: bool,
}

/// The README in the repository root, if there is one.
#[tauri::command]
pub async fn project_readme(state: State<'_, AppState>) -> CmdResult<Option<Readme>> {
    let root = current_repo(&state)?;
    blocking(move || Ok(find_readme(&root))).await
}

fn find_readme(root: &Path) -> Option<Readme> {
    let mut candidates: Vec<(u8, String)> = std::fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_file()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let lower = name.to_ascii_lowercase();
            let rank = match lower.as_str() {
                "readme.md" => 0,
                "readme.markdown" | "readme.mdown" => 1,
                "readme" => 2,
                "readme.txt" => 3,
                l if l.starts_with("readme.") => 4,
                _ => return None,
            };
            Some((rank, name))
        })
        .collect();
    candidates.sort();
    let (_, name) = candidates.into_iter().next()?;
    let bytes = std::fs::read(root.join(&name)).ok()?;
    let truncated = bytes.len() > MAX_README_BYTES;
    let content = String::from_utf8_lossy(&bytes[..bytes.len().min(MAX_README_BYTES)]).into_owned();
    let lower = name.to_ascii_lowercase();
    let markdown = lower.ends_with(".md") || lower.ends_with(".markdown") || lower.ends_with(".mdown");
    Some(Readme { name, content, markdown, truncated })
}

/// Images referenced by the README larger than this are not shown.
const MAX_README_IMAGE_BYTES: u64 = 10 * 1024 * 1024;

/// An image the README references by a path inside the repository, as a data URL.
/// `path` is relative to the repository root (where the README lives); paths that
/// leave the repository are refused.
#[tauri::command]
pub async fn readme_image(state: State<'_, AppState>, path: String) -> CmdResult<Option<String>> {
    let root = current_repo(&state)?;
    blocking(move || Ok(readme_image_data_url(&root, &path))).await
}

fn readme_image_data_url(root: &Path, path: &str) -> Option<String> {
    use base64::Engine as _;
    let rel = path.trim_start_matches('/');
    let root = root.canonicalize().ok()?;
    let file = root.join(rel).canonicalize().ok()?;
    if !file.starts_with(&root) {
        return None;
    }
    let meta = std::fs::metadata(&file).ok()?;
    if !meta.is_file() || meta.len() > MAX_README_IMAGE_BYTES {
        return None;
    }
    let ext = file.extension()?.to_string_lossy().to_ascii_lowercase();
    let mime = match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "avif" => "image/avif",
        "bmp" => "image/bmp",
        "ico" => "image/x-icon",
        _ => return None,
    };
    let bytes = std::fs::read(&file).ok()?;
    Some(format!("data:{mime};base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes)))
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Contributor {
    name: String,
    email: String,
    commits: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoStats {
    /// Commits reachable from HEAD.
    commits: usize,
    contributors: usize,
    /// Most active authors first (at most 5).
    top_contributors: Vec<Contributor>,
    /// Seconds since the Unix epoch.
    first_commit: Option<i64>,
    last_commit: Option<i64>,
    local_branches: usize,
    remote_branches: usize,
    tags: usize,
    /// Files in the index (tracked files).
    files: usize,
    /// Total size of the tracked files as recorded in the index.
    size_bytes: u64,
}

/// Local statistics of the open repository (no network).
#[tauri::command]
pub async fn repo_stats(state: State<'_, AppState>) -> CmdResult<RepoStats> {
    let root = current_repo(&state)?;
    blocking(move || {
        let repo = Repo::open(&root).map_err(err)?;
        stats(repo.git2()).map_err(err)
    })
    .await
}

fn stats(repo: &git2::Repository) -> Result<RepoStats, git2::Error> {
    let mut commits = 0;
    let (mut first, mut last) = (None::<i64>, None::<i64>);
    // Keyed by lowercase email; keeps the most recent spelling of the name.
    let mut authors: HashMap<String, Contributor> = HashMap::new();
    if repo.head().is_ok() {
        let mut walk = repo.revwalk()?;
        walk.push_head()?;
        for oid in walk {
            let Ok(commit) = repo.find_commit(oid?) else { continue };
            commits += 1;
            let author = commit.author();
            let time = author.when().seconds();
            first = Some(first.map_or(time, |f| f.min(time)));
            last = Some(last.map_or(time, |l| l.max(time)));
            let email = author.email().unwrap_or_default().to_string();
            let name = author.name().unwrap_or_default().to_string();
            let key = if email.is_empty() { name.to_lowercase() } else { email.to_lowercase() };
            authors.entry(key).or_insert_with(|| Contributor { name, email, commits: 0 }).commits += 1;
        }
    }
    let contributors = authors.len();
    let mut top: Vec<Contributor> = authors.into_values().collect();
    top.sort_by(|a, b| b.commits.cmp(&a.commits).then_with(|| a.name.cmp(&b.name)));
    top.truncate(5);

    let (mut local_branches, mut remote_branches) = (0, 0);
    for b in repo.branches(None)?.flatten() {
        match b.1 {
            git2::BranchType::Local => local_branches += 1,
            git2::BranchType::Remote => {
                if !b.0.name().ok().flatten().is_some_and(|n| n.ends_with("/HEAD")) {
                    remote_branches += 1
                }
            }
        }
    }
    let tags = repo.tag_names(None).map(|t| t.len()).unwrap_or(0);
    let (files, size_bytes) = match repo.index() {
        Ok(index) => (index.len(), index.iter().map(|e| u64::from(e.file_size)).sum()),
        Err(_) => (0, 0),
    };
    Ok(RepoStats {
        commits,
        contributors,
        top_contributors: top,
        first_commit: first,
        last_commit: last,
        local_branches,
        remote_branches,
        tags,
        files,
        size_bytes,
    })
}

// ---- people with access -------------------------------------------------------

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AccessView {
    /// "ok", "noRemote" (no hosted remote), "noAccount" (no account for the
    /// remote's host, or it has no token), "unsupported" (generic git server)
    /// or "error" (the provider refused; see `error`).
    status: &'static str,
    account: Option<Account>,
    /// `owner/name` on the host.
    repo: Option<String>,
    host: Option<String>,
    web_url: Option<String>,
    can_invite: bool,
    people: Vec<Collaborator>,
    error: Option<String>,
}

pub(crate) struct Target {
    pub account: Option<Account>,
    pub repo: Option<String>,
    pub host: Option<String>,
    /// Name of the git remote that points at `repo`.
    pub remote: Option<String>,
}

/// The hosted repository behind the project and the account to talk to it with:
/// the project's own account if it fits a remote, else the first matching one.
pub(crate) fn target(store: &Store, root: &Path) -> CmdResult<Target> {
    let repo = Repo::open(root).map_err(err)?;
    let mut remotes = repo.remote_urls().map_err(err)?;
    // origin first
    remotes.sort_by_key(|(name, _)| name != "origin");
    let hosted: Vec<(String, String, String)> = remotes
        .iter()
        .filter_map(|(name, url)| {
            Some((werk_accounts::host_of_url(url)?, werk_accounts::repo_path_of_url(url)?, name.clone()))
        })
        .collect();
    let Some((first_host, first_repo, first_remote)) = hosted.first().cloned() else {
        return Ok(Target { account: None, repo: None, host: None, remote: None });
    };
    let settings = store.project(repo.workdir()).map_err(err)?;
    let own = settings.account_id.as_deref().and_then(|id| store.account(id).ok());
    let accounts = store.accounts().map_err(err)?;
    let candidates = own.into_iter().chain(accounts);
    for account in candidates {
        if let Some((host, path, remote)) = hosted.iter().find(|(h, _, _)| werk_accounts::hosts_match(&account.host, h)) {
            return Ok(Target {
                account: Some(account),
                repo: Some(path.clone()),
                host: Some(host.clone()),
                remote: Some(remote.clone()),
            });
        }
    }
    Ok(Target { account: None, repo: Some(first_repo), host: Some(first_host), remote: Some(first_remote) })
}

pub(crate) fn web_url(account: &Account, host: &str, repo: &str) -> Option<String> {
    match account.provider {
        Provider::Generic => None,
        Provider::Bitbucket => Some(format!("https://bitbucket.org/{repo}")),
        _ => Some(format!("https://{}/{repo}", host)),
    }
}

/// Who has access to the project's hosted repository (asks the provider).
#[tauri::command]
pub async fn repo_access(state: State<'_, AppState>) -> CmdResult<AccessView> {
    let root = current_repo(&state)?;
    let store = state.store.clone();
    blocking(move || {
        let t = target(&store, &root)?;
        let mut view = AccessView {
            status: "ok",
            account: None,
            repo: t.repo.clone(),
            host: t.host.clone(),
            web_url: None,
            can_invite: false,
            people: vec![],
            error: None,
        };
        let (Some(repo), Some(host)) = (t.repo, t.host) else {
            view.status = "noRemote";
            return Ok(view);
        };
        let Some(account) = t.account else {
            view.status = "noAccount";
            return Ok(view);
        };
        view.web_url = web_url(&account, &host, &repo);
        view.can_invite = hosting::can_invite(account.provider);
        if account.provider == Provider::Generic {
            view.status = "unsupported";
        } else if !account.has_token {
            view.status = "noAccount";
        } else {
            match hosting::collaborators(&account, &repo) {
                Ok(people) => view.people = people,
                Err(e) => {
                    view.status = "error";
                    view.error = Some(e.to_string());
                }
            }
        }
        view.account = Some(account);
        Ok(view)
    })
    .await
}

/// Invites people to the project's hosted repository.
#[tauri::command]
pub async fn invite_people(state: State<'_, AppState>, invites: Vec<Invitee>) -> CmdResult<Vec<InviteResult>> {
    let root = current_repo(&state)?;
    let store = state.store.clone();
    blocking(move || {
        let t = target(&store, &root)?;
        let repo = t.repo.ok_or("This project has no hosted remote.")?;
        let account = t.account.ok_or("No git account is connected for this remote.")?;
        let people: Vec<(String, Role)> = invites.into_iter().map(|i| (i.who, i.role)).collect();
        hosting::invite_each(&account, &repo, &people).map_err(err)
    })
    .await
}

/// Takes away someone's access to the project's hosted repository (or
/// withdraws their invitation). `id` is `Collaborator::id` from `repo_access`.
#[tauri::command]
pub async fn remove_person(
    state: State<'_, AppState>,
    login: String,
    pending: bool,
    id: Option<String>,
) -> CmdResult<()> {
    let root = current_repo(&state)?;
    let store = state.store.clone();
    blocking(move || {
        let t = target(&store, &root)?;
        let repo = t.repo.ok_or("This project has no hosted remote.")?;
        let account = t.account.ok_or("No git account is connected for this remote.")?;
        if !pending && account.username.eq_ignore_ascii_case(login.trim()) {
            return Err("You cannot remove your own account here.".into());
        }
        hosting::remove_person(&account, &repo, &login, pending, id.as_deref()).map_err(err)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::readme_image_data_url;

    #[test]
    fn readme_images_stay_inside_the_repository() {
        let base = std::env::temp_dir().join(format!("werk-readme-img-{}", std::process::id()));
        let repo = base.join("repo");
        std::fs::create_dir_all(repo.join("docs")).unwrap();
        std::fs::write(repo.join("docs/shot.png"), b"png").unwrap();
        std::fs::write(base.join("secret.png"), b"no").unwrap();

        let url = readme_image_data_url(&repo, "docs/shot.png").unwrap();
        assert_eq!(url, "data:image/png;base64,cG5n");
        assert!(readme_image_data_url(&repo, "/docs/shot.png").is_some());
        assert!(readme_image_data_url(&repo, "../secret.png").is_none());
        assert!(readme_image_data_url(&repo, "docs/missing.png").is_none());

        std::fs::remove_dir_all(&base).unwrap();
    }
}
