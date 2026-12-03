//! Commands of Settings › Team: people werk. knows, with their accounts on git
//! hosts, for the "Invite people" picker of the "New project" flow.

use serde::Serialize;
use tauri::State;
use werk_accounts::hosting::{self, HostUser};
use werk_accounts::{hosts_match, Provider, TeamMember};

use crate::{blocking, err, AppState, CmdResult};

#[tauri::command]
pub async fn list_team(state: State<'_, AppState>) -> CmdResult<Vec<TeamMember>> {
    let store = state.store.clone();
    blocking(move || store.team().map_err(err)).await
}

#[tauri::command]
pub async fn save_team_member(state: State<'_, AppState>, member: TeamMember) -> CmdResult<TeamMember> {
    let store = state.store.clone();
    blocking(move || store.save_team_member(member).map_err(err)).await
}

#[tauri::command]
pub async fn delete_team_member(state: State<'_, AppState>, id: String) -> CmdResult<()> {
    let store = state.store.clone();
    blocking(move || store.delete_team_member(&id).map_err(err)).await
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LookupResult {
    /// `None`: no such user on the host.
    user: Option<HostUser>,
    /// False if no connected account on that host can ask (nothing was checked).
    checked: bool,
}

/// Looks `username` up on `host` with a connected account there (preferably
/// `account_id`), for pictures and names of team members and invitees.
#[tauri::command]
pub async fn lookup_host_user(
    state: State<'_, AppState>,
    provider: Provider,
    host: String,
    username: String,
    account_id: Option<String>,
) -> CmdResult<LookupResult> {
    let store = state.store.clone();
    blocking(move || {
        let host = if host.trim().is_empty() { provider.default_host().to_string() } else { host };
        let accounts = store.accounts().map_err(err)?;
        let candidates = accounts
            .iter()
            .filter(|a| a.provider == provider && a.has_token && hosts_match(&a.host, &host) && hosting::can_create(a.provider));
        let account = candidates.clone().find(|a| Some(&a.id) == account_id.as_ref()).or_else(|| candidates.clone().next());
        let Some(account) = account else { return Ok(LookupResult { user: None, checked: false }) };
        match hosting::lookup_user(account, &username) {
            Ok(user) => Ok(LookupResult { user, checked: true }),
            Err(werk_accounts::Error::Verify(m)) if m.contains("cannot look up") => Ok(LookupResult { user: None, checked: false }),
            Err(e) => Err(err(e)),
        }
    })
    .await
}

/// Someone with access to one of the known projects, found by `scan_team_candidates`.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Candidate {
    provider: Provider,
    host: String,
    username: String,
    name: Option<String>,
    avatar_url: Option<String>,
    web_url: Option<String>,
    /// Display names of the projects this person has access to.
    projects: Vec<String>,
    /// Team member who already has this account.
    member_id: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanProblem {
    project: String,
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanResult {
    candidates: Vec<Candidate>,
    /// Projects with a hosted remote that were asked.
    scanned: usize,
    problems: Vec<ScanProblem>,
}

/// Asks the host of every known project (`paths` from the start screen plus
/// projects.json) who has access, and returns those people once each, with
/// the projects they are in. The user's own accounts are left out.
#[tauri::command]
pub async fn scan_team_candidates(state: State<'_, AppState>, paths: Vec<String>) -> CmdResult<ScanResult> {
    let store = state.store.clone();
    blocking(move || {
        let mut all = paths;
        all.extend(store.project_paths().map_err(err)?);
        let mut seen = std::collections::HashSet::new();
        // One request per hosted repository, even if it is checked out twice.
        let mut targets: Vec<(String, werk_accounts::Account, String)> = Vec::new();
        let mut problems = Vec::new();
        for path in all {
            let root = std::path::PathBuf::from(&path);
            let key = path.replace('\\', "/").trim_end_matches('/').to_lowercase();
            if !seen.insert(key) || !root.is_dir() {
                continue;
            }
            let Ok(t) = crate::home::target(&store, &root) else { continue };
            let (Some(account), Some(repo)) = (t.account, t.repo) else { continue };
            if !account.has_token || !hosting::can_create(account.provider) {
                continue;
            }
            let name = store
                .project(&root)
                .ok()
                .and_then(|p| p.display_name)
                .filter(|n| !n.trim().is_empty())
                .or_else(|| root.file_name().map(|f| f.to_string_lossy().into_owned()))
                .unwrap_or(path.clone());
            if targets.iter().any(|(_, a, r)| a.id == account.id && r.eq_ignore_ascii_case(&repo)) {
                continue;
            }
            targets.push((name, account, repo));
        }

        // Ask the hosts in parallel; a slow or unreachable one does not hold up the rest.
        let results: Vec<_> = std::thread::scope(|s| {
            let handles: Vec<_> = targets
                .iter()
                .map(|(name, account, repo)| s.spawn(move || (name, account, hosting::collaborators(account, repo))))
                .collect();
            handles.into_iter().filter_map(|h| h.join().ok()).collect()
        });

        let accounts = store.accounts().map_err(err)?;
        let team = store.team().map_err(err)?;
        let mut candidates: Vec<Candidate> = Vec::new();
        for (project, account, result) in results {
            let people = match result {
                Ok(p) => p,
                Err(e) => {
                    problems.push(ScanProblem { project: project.clone(), message: e.to_string() });
                    continue;
                }
            };
            for c in people {
                // GitLab lists pending email invitations by address: no username to keep.
                if c.login.contains('@') {
                    continue;
                }
                let own = accounts.iter().any(|a| {
                    a.provider == account.provider && hosts_match(&a.host, &account.host) && a.username.eq_ignore_ascii_case(&c.login)
                });
                if own {
                    continue;
                }
                if let Some(existing) = candidates.iter_mut().find(|x| {
                    x.provider == account.provider && hosts_match(&x.host, &account.host) && x.username.eq_ignore_ascii_case(&c.login)
                }) {
                    if !existing.projects.contains(project) {
                        existing.projects.push(project.clone());
                    }
                    existing.name = existing.name.take().or(c.name);
                    existing.avatar_url = existing.avatar_url.take().or(c.avatar_url);
                    continue;
                }
                let member_id = team
                    .iter()
                    .find(|m| {
                        m.identities.iter().any(|i| {
                            i.provider == account.provider && hosts_match(&i.host, &account.host) && i.username.eq_ignore_ascii_case(&c.login)
                        })
                    })
                    .map(|m| m.id.clone());
                candidates.push(Candidate {
                    provider: account.provider,
                    host: account.host.clone(),
                    username: c.login,
                    name: c.name,
                    avatar_url: c.avatar_url,
                    web_url: c.web_url,
                    projects: vec![project.clone()],
                    member_id,
                });
            }
        }
        // People in many projects first.
        candidates.sort_by(|a, b| b.projects.len().cmp(&a.projects.len()).then(a.username.to_lowercase().cmp(&b.username.to_lowercase())));
        Ok(ScanResult { candidates, scanned: targets.len(), problems })
    })
    .await
}
