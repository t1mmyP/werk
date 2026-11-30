//! Issues and pull requests of the project's hosted repository.

use serde::Serialize;
use tauri::State;
use werk_accounts::releases::{self, GeneratedNotes, Release, ReleaseInput};
use werk_accounts::tracker::{self, Comment, Detail, Item, Kind, Label, MergeMethod, NewItem, Patch, StateFilter};
use werk_accounts::{Account, Store};

use crate::home::{target, web_url};
use crate::{blocking, current_repo, err, open_with_auth, AppState, CmdResult};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackerContext {
    /// "ok", "noRemote", "noAccount", "unsupported" (provider without issue
    /// support in werk) or "error".
    status: &'static str,
    account: Option<Account>,
    repo: Option<String>,
    host: Option<String>,
    web_url: Option<String>,
    default_branch: Option<String>,
    merge_methods: Vec<MergeMethod>,
    /// Releases: the host knows drafts and pre-releases (not GitLab).
    release_drafts: bool,
    /// Releases: the host can write notes from merged pull requests (GitHub).
    generate_notes: bool,
    error: Option<String>,
}

/// The account and `owner/name` to talk to, or a message for the UI.
fn resolve(store: &Store, root: &std::path::Path) -> CmdResult<(Account, String)> {
    let t = target(store, root)?;
    let repo = t.repo.ok_or("This project has no hosted remote.")?;
    let account = t.account.ok_or("No git account is connected for this remote.")?;
    if !tracker::supports(account.provider) {
        return Err(format!("werk. cannot show issues and pull requests for {} yet.", account.provider.label()));
    }
    Ok((account, repo))
}

/// Where issues and pull requests come from, and whether that works.
#[tauri::command]
pub async fn tracker_context(state: State<'_, AppState>) -> CmdResult<TrackerContext> {
    let root = current_repo(&state)?;
    let store = state.store.clone();
    blocking(move || {
        let t = target(&store, &root)?;
        let mut ctx = TrackerContext {
            status: "ok",
            account: None,
            repo: t.repo.clone(),
            host: t.host.clone(),
            web_url: None,
            default_branch: None,
            merge_methods: vec![],
            release_drafts: false,
            generate_notes: false,
            error: None,
        };
        let (Some(repo), Some(host)) = (t.repo, t.host) else {
            ctx.status = "noRemote";
            return Ok(ctx);
        };
        let Some(account) = t.account else {
            ctx.status = "noAccount";
            return Ok(ctx);
        };
        ctx.web_url = web_url(&account, &host, &repo);
        if !tracker::supports(account.provider) {
            ctx.status = "unsupported";
        } else if !account.has_token {
            ctx.status = "noAccount";
        } else {
            ctx.merge_methods = tracker::merge_methods(account.provider);
            ctx.release_drafts = releases::supports_drafts(account.provider);
            ctx.generate_notes = releases::can_generate_notes(account.provider);
            match tracker::default_branch(&account, &repo) {
                Ok(b) => ctx.default_branch = b,
                Err(e) => {
                    ctx.status = "error";
                    ctx.error = Some(e.to_string());
                }
            }
        }
        ctx.account = Some(account);
        Ok(ctx)
    })
    .await
}

fn run<T: Send + 'static>(
    state: &AppState,
    f: impl FnOnce(&Account, &str) -> werk_accounts::Result<T> + Send + 'static,
) -> impl std::future::Future<Output = CmdResult<T>> {
    let root = current_repo(state);
    let store = state.store.clone();
    blocking(move || {
        let (account, repo) = resolve(&store, &root?)?;
        f(&account, &repo).map_err(err)
    })
}

#[tauri::command]
pub async fn tracker_list(
    state: State<'_, AppState>,
    kind: Kind,
    filter: StateFilter,
    search: Option<String>,
) -> CmdResult<Vec<Item>> {
    run(&state, move |a, r| tracker::list(a, r, kind, filter, search.as_deref())).await
}

#[tauri::command]
pub async fn tracker_detail(state: State<'_, AppState>, kind: Kind, number: u64) -> CmdResult<Detail> {
    run(&state, move |a, r| tracker::detail(a, r, kind, number)).await
}

#[tauri::command]
pub async fn tracker_comment(state: State<'_, AppState>, kind: Kind, number: u64, body: String) -> CmdResult<Comment> {
    run(&state, move |a, r| tracker::add_comment(a, r, kind, number, &body)).await
}

#[tauri::command]
pub async fn tracker_update(state: State<'_, AppState>, kind: Kind, number: u64, patch: Patch) -> CmdResult<Item> {
    run(&state, move |a, r| tracker::update(a, r, kind, number, &patch)).await
}

#[tauri::command]
pub async fn tracker_create(state: State<'_, AppState>, kind: Kind, item: NewItem) -> CmdResult<Item> {
    run(&state, move |a, r| tracker::create(a, r, kind, &item)).await
}

#[tauri::command]
pub async fn tracker_merge(
    state: State<'_, AppState>,
    number: u64,
    method: MergeMethod,
    delete_branch: bool,
) -> CmdResult<()> {
    run(&state, move |a, r| tracker::merge(a, r, number, method, delete_branch)).await
}

#[tauri::command]
pub async fn tracker_labels(state: State<'_, AppState>) -> CmdResult<Vec<Label>> {
    run(&state, |a, r| tracker::repo_labels(a, r)).await
}

#[tauri::command]
pub async fn tracker_set_labels(
    state: State<'_, AppState>,
    kind: Kind,
    number: u64,
    labels: Vec<String>,
) -> CmdResult<()> {
    run(&state, move |a, r| tracker::set_labels(a, r, kind, number, &labels)).await
}

/// Fetches and switches to a pull request's source branch (same repository only).
#[tauri::command]
pub async fn tracker_checkout(state: State<'_, AppState>, branch: String) -> CmdResult<()> {
    let root = current_repo(&state)?;
    let store = state.store.clone();
    blocking(move || {
        let remote = target(&store, &root)?.remote.unwrap_or_else(|| "origin".into());
        let repo = open_with_auth(&store, &root)?;
        let cli = repo.cli();
        cli.fetch().map_err(err)?;
        let local = repo.git2().find_branch(&branch, git2::BranchType::Local).is_ok();
        if local {
            cli.checkout(&branch).map_err(err)
        } else {
            cli.checkout_remote(&format!("{remote}/{branch}")).map_err(err)
        }
    })
    .await
}

// ---- releases ----------------------------------------------------------------------

#[tauri::command]
pub async fn release_list(state: State<'_, AppState>) -> CmdResult<Vec<Release>> {
    run(&state, |a, r| releases::list(a, r)).await
}

#[tauri::command]
pub async fn release_create(state: State<'_, AppState>, release: ReleaseInput) -> CmdResult<Release> {
    run(&state, move |a, r| releases::create(a, r, &release)).await
}

#[tauri::command]
pub async fn release_update(state: State<'_, AppState>, id: String, release: ReleaseInput) -> CmdResult<Release> {
    run(&state, move |a, r| releases::update(a, r, &id, &release)).await
}

#[tauri::command]
pub async fn release_delete(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    run(&state, move |a, r| releases::delete(a, r, &id)).await
}

#[tauri::command]
pub async fn release_generate_notes(
    state: State<'_, AppState>,
    tag: String,
    target: Option<String>,
    previous: Option<String>,
) -> CmdResult<GeneratedNotes> {
    run(&state, move |a, r| releases::generate_notes(a, r, &tag, target.as_deref(), previous.as_deref())).await
}

/// Tags in the local repository, newest first (by the tagged commit's time).
#[tauri::command]
pub async fn local_tags(state: State<'_, AppState>) -> CmdResult<Vec<String>> {
    let root = current_repo(&state)?;
    blocking(move || {
        let repo = werk_git::Repo::open(&root).map_err(err)?;
        let git = repo.git2();
        let names = git.tag_names(None).map_err(err)?;
        let mut tags: Vec<(i64, String)> = names
            .iter()
            .flatten()
            .map(|name| {
                let time = git
                    .revparse_single(&format!("refs/tags/{name}"))
                    .and_then(|o| o.peel_to_commit())
                    .map(|c| c.time().seconds())
                    .unwrap_or(0);
                (time, name.to_string())
            })
            .collect();
        tags.sort_by(|a, b| b.cmp(a));
        Ok(tags.into_iter().map(|(_, n)| n).collect())
    })
    .await
}
