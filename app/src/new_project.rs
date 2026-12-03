//! "New project": template -> folder -> git repository -> hosted repository -> invitations.
//!
//! Progress is reported to the UI as `werk://new-project-progress` events.
//! Everything up to the first local commit must succeed; hosting and
//! invitations only produce warnings, so the user always ends up with a
//! working local project they can open.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};
use werk_accounts::hosting::{self, HostedRepo, InviteResult, Invitee, NewRepo, Role};
use werk_accounts::{Account, ProjectSettings, Store};
use werk_git::{GitCli, Repo};
use werk_settings::presets;
use werk_settings::scaffold::{self, Vars};
use werk_settings::EngineKind;
use werk_settings::SettingsStore;

use crate::{blocking, err, AppState, CmdResult};

const PROGRESS_EVENT: &str = "werk://new-project-progress";

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRequest {
    /// `Namespace::id` from `hosting_namespaces`; empty = personal.
    #[serde(default)]
    namespace: Option<String>,
    repo_name: String,
    #[serde(default)]
    description: String,
    #[serde(default = "yes")]
    private: bool,
}

fn yes() -> bool {
    true
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
pub struct NewProjectRequest {
    name: String,
    /// Folder the project folder is created in.
    parent_dir: String,
    folder_name: String,
    template_id: String,
    /// Installation of the template's program (for version + engine project creation).
    #[serde(default)]
    installation_id: Option<String>,
    /// Engine preset the engine project starts from (`engine_presets`); `None` = the template's own setup.
    #[serde(default)]
    preset_id: Option<String>,
    /// Account the project uses (commit identity, credentials). Required for `remote`.
    #[serde(default)]
    account_id: Option<String>,
    #[serde(default)]
    remote: Option<RemoteRequest>,
    /// People to invite, each with their own access level.
    #[serde(default)]
    invites: Vec<Invitee>,
}


#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct Progress<'a> {
    /// "folder", "git", "remote", "push", "invite".
    step: &'a str,
    /// "running", "done", "failed", "skipped".
    state: &'a str,
    message: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewProjectResult {
    path: String,
    remote: Option<HostedRepo>,
    invites: Vec<InviteResult>,
    /// Non-fatal problems (hosting, push, LFS, invitations).
    warnings: Vec<String>,
}

struct Reporter<'a>(&'a AppHandle);

impl Reporter<'_> {
    fn send(&self, step: &str, state: &str, message: impl Into<String>) {
        let _ = self.0.emit(PROGRESS_EVENT, Progress { step, state, message: message.into() });
    }
}

/// Checks a target folder before the wizard's last step: `None` if usable,
/// otherwise the reason.
#[tauri::command]
pub async fn check_project_target(parent_dir: String, folder_name: String) -> CmdResult<Option<String>> {
    blocking(move || {
        if folder_name.trim().is_empty() || parent_dir.trim().is_empty() {
            return Ok(Some("choose a location and a folder name".into()));
        }
        if folder_name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
            return Ok(Some("the folder name contains characters that are not allowed".into()));
        }
        let root = Path::new(parent_dir.trim()).join(folder_name.trim());
        Ok(scaffold::check_target(&root).err().map(|e| e.to_string()))
    })
    .await
}

fn installation_exe(settings: &SettingsStore, kind: EngineKind, installation_id: Option<&str>) -> CmdResult<Option<PathBuf>> {
    let Some(id) = installation_id else { return Ok(None) };
    let program = settings.program(kind, true).map_err(err)?;
    Ok(program.installations.into_iter().find(|i| i.id == id).map(|i| PathBuf::from(i.path)))
}

/// Starting points the chosen installation offers (Unreal/Unity templates, Blank).
#[tauri::command]
pub async fn engine_presets(
    state: State<'_, AppState>,
    kind: EngineKind,
    installation_id: Option<String>,
) -> CmdResult<Vec<presets::EnginePreset>> {
    let settings = state.settings.clone();
    blocking(move || {
        let exe = installation_exe(&settings, kind, installation_id.as_deref())?;
        Ok(presets::list(kind, exe.as_deref()))
    })
    .await
}

/// Preview image of an engine preset as a data URL.
#[tauri::command]
pub async fn engine_preset_thumbnail(
    state: State<'_, AppState>,
    kind: EngineKind,
    installation_id: Option<String>,
    preset_id: String,
) -> CmdResult<Option<String>> {
    use base64::Engine as _;
    let settings = state.settings.clone();
    blocking(move || {
        let exe = installation_exe(&settings, kind, installation_id.as_deref())?;
        let Some(path) = presets::thumbnail(kind, exe.as_deref(), &preset_id) else { return Ok(None) };
        let bytes = std::fs::read(path).map_err(err)?;
        Ok(Some(format!("data:image/png;base64,{}", base64::engine::general_purpose::STANDARD.encode(bytes))))
    })
    .await
}

/// "Moon Fall" -> "moon-fall", as used for folder and repository names.
#[tauri::command]
pub fn project_slug(name: String) -> String {
    scaffold::slugify(&name)
}

#[tauri::command]
pub async fn create_project(
    app: AppHandle,
    state: State<'_, AppState>,
    request: NewProjectRequest,
) -> CmdResult<NewProjectResult> {
    let store = state.store.clone();
    let settings = state.settings.clone();
    blocking(move || {
        let _busy = crate::updater::GitBusy::start();
        run(&app, &store, &settings, request)
    })
    .await
}

fn run(app: &AppHandle, store: &Store, settings: &SettingsStore, req: NewProjectRequest) -> CmdResult<NewProjectResult> {
    let report = Reporter(app);
    let name = req.name.trim().to_string();
    if name.is_empty() {
        return Err("the project needs a name".into());
    }
    let root = PathBuf::from(req.parent_dir.trim()).join(req.folder_name.trim());
    let template = settings.template(&req.template_id).map_err(err)?;
    let program = settings.program(template.program, true).map_err(err)?;
    let installation = req
        .installation_id
        .as_deref()
        .and_then(|id| program.installations.iter().find(|i| i.id == id))
        .cloned();
    let account: Option<Account> = match req.account_id.as_deref().filter(|s| !s.is_empty()) {
        Some(id) => Some(store.account(id).map_err(err)?),
        None => None,
    };
    let defaults = settings.defaults().map_err(err)?;
    let mut warnings = Vec::new();

    // 1. Folder from template (incl. engine project).
    let preset = req.preset_id.as_deref().filter(|p| !p.is_empty());
    let engine_note = if (template.create_engine_project || preset.is_some()) && template.program == werk_project::EngineKind::Unity {
        " – Unity is creating the project, this can take a few minutes"
    } else {
        ""
    };
    report.send("folder", "running", format!("Creating {}{engine_note}", root.display()));
    let vars = Vars::new(&name, template.program, installation.as_ref().and_then(|i| i.version.clone()));
    let exe = installation.as_ref().map(|i| PathBuf::from(&i.path));
    let built = scaffold::scaffold(&root, &template, &program, &vars, exe.as_deref(), preset).map_err(|e| {
        report.send("folder", "failed", e.to_string());
        e.to_string()
    })?;
    report.send("folder", "done", format!("{} created", root.display()));

    // 2. Local repository + first commit.
    report.send("git", "running", "Initialising git repository");
    if let Err(e) = init_git(&root, &defaults.default_branch, &built.lfs_patterns, account.as_ref(), &template.name, &mut warnings) {
        report.send("git", "failed", e.clone());
        return Err(format!("{e}\n\nThe project folder was created at {}.", root.display()));
    }
    store
        .save_project(
            &root,
            &ProjectSettings {
                account_id: account.as_ref().map(|a| a.id.clone()),
                system_defaults: account.is_none(),
                ..Default::default()
            },
        )
        .map_err(err)?;
    report.send("git", "done", format!("Repository on branch {}", defaults.default_branch));

    // 3. Hosted repository + push.
    let mut hosted = None;
    match (&req.remote, &account) {
        (Some(remote), Some(account)) => {
            report.send("remote", "running", format!("Creating repository on {}", account.host));
            let new_repo = NewRepo {
                namespace: remote.namespace.clone(),
                name: remote.repo_name.clone(),
                description: remote.description.clone(),
                private: remote.private,
            };
            match hosting::create_repo(account, &new_repo) {
                Ok(repo) => {
                    report.send("remote", "done", format!("{} created", repo.full_name));
                    report.send("push", "running", "Uploading first commit");
                    match publish(&root, account, &repo) {
                        Ok(()) => report.send("push", "done", "Pushed"),
                        Err(e) => {
                            report.send("push", "failed", e.clone());
                            warnings.push(format!("Push failed: {e}"));
                        }
                    }
                    hosted = Some(repo);
                }
                Err(e) => {
                    report.send("remote", "failed", e.to_string());
                    warnings.push(format!("Could not create the repository on {}: {e}", account.host));
                }
            }
        }
        (Some(_), None) => warnings.push("No account selected – the project stays local.".into()),
        _ => report.send("remote", "skipped", "Local project only"),
    }

    // 4. Invitations.
    let mut invites = Vec::new();
    let people: Vec<(String, Role)> =
        req.invites.iter().map(|p| (p.who.trim().to_string(), p.role)).filter(|(p, _)| !p.is_empty()).collect();
    match (&hosted, &account) {
        (Some(repo), Some(account)) if !people.is_empty() => {
            let names: Vec<&str> = people.iter().map(|(p, _)| p.as_str()).collect();
            report.send("invite", "running", format!("Inviting {}", names.join(", ")));
            match hosting::invite_each(account, &repo.full_name, &people) {
                Ok(results) => {
                    let failed = results.iter().filter(|r| !r.ok).count();
                    for r in results.iter().filter(|r| !r.ok) {
                        warnings.push(format!("Invitation for {} failed: {}", r.who, r.message));
                    }
                    report.send(
                        "invite",
                        if failed == 0 { "done" } else { "failed" },
                        format!("{} of {} invited", results.len() - failed, results.len()),
                    );
                    invites = results;
                }
                Err(e) => {
                    report.send("invite", "failed", e.to_string());
                    warnings.push(e.to_string());
                }
            }
        }
        _ if !people.is_empty() => warnings.push("Invitations need a hosted repository – nobody was invited.".into()),
        _ => report.send("invite", "skipped", "Nobody to invite"),
    }

    // Remember choices for the next project.
    let mut d = defaults;
    d.projects_dir = Some(req.parent_dir.trim().to_string());
    d.last_template_id = Some(template.id.clone());
    if let Some(a) = &account {
        d.default_account_id = Some(a.id.clone());
    }
    if let Some(r) = &req.remote {
        d.private_repos = r.private;
    }
    let _ = settings.save_defaults(&d);

    Ok(NewProjectResult { path: root.display().to_string(), remote: hosted, invites, warnings })
}

fn init_git(
    root: &Path,
    branch: &str,
    lfs_patterns: &[String],
    account: Option<&Account>,
    template_name: &str,
    warnings: &mut Vec<String>,
) -> Result<(), String> {
    let cli = GitCli::new(root);
    cli.run(&["init"]).map_err(err)?;
    // Works on every git version (unlike `init -b`).
    cli.run(&["symbolic-ref", "HEAD", &format!("refs/heads/{branch}")]).map_err(err)?;
    if !lfs_patterns.is_empty() {
        if cli.lfs_version().is_some() {
            cli.run(&["lfs", "install", "--local"]).map_err(err)?;
        } else {
            warnings.push(
                "Git LFS is not installed: binary files were committed without LFS. Install Git LFS before adding large assets.".into(),
            );
        }
    }
    if let Some(a) = account {
        if !a.author_name.trim().is_empty() {
            cli.config_set_local("user.name", Some(a.author_name.trim())).map_err(err)?;
        }
        if !a.author_email.trim().is_empty() {
            cli.config_set_local("user.email", Some(a.author_email.trim())).map_err(err)?;
        }
    }
    cli.stage_all().map_err(err)?;
    cli.commit(&format!("Initial commit\n\nCreated with werk. from the template \"{template_name}\"."), false)
        .map_err(err)?;
    Ok(())
}

/// Adds the hosted repository as `origin` and pushes with the account's credentials.
fn publish(root: &Path, account: &Account, repo: &HostedRepo) -> Result<(), String> {
    // Token -> HTTPS (werk's credential helper); only an SSH key -> SSH.
    let url = if account.has_token || account.ssh_key_path.is_none() { &repo.https_url } else { &repo.ssh_url };
    if url.is_empty() {
        return Err("the provider returned no clone URL".into());
    }
    GitCli::new(root).run(&["remote", "add", "origin", url]).map_err(err)?;
    let exe = std::env::current_exe().map_err(err)?;
    let repo = Repo::open(root).map_err(err)?.with_auth(werk_accounts::git_auth(account, &exe));
    repo.push().map(drop).map_err(err)
}
