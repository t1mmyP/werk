//! Creating repositories and inviting people on the hosting provider of an account.
//!
//! Supported: GitHub (+ Enterprise Server), GitLab, Gitea/Forgejo; Bitbucket can
//! create repositories but has no API for invitations anymore.

use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::model::{Account, Provider};
use crate::secrets;

/// Where a repository can be created: the user's own space or an organisation/group.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Namespace {
    /// Pass back as `NewRepo::namespace`. Empty = the user's personal namespace.
    pub id: String,
    /// Path as it appears in URLs, e.g. `my-studio`.
    pub path: String,
    pub display_name: String,
    pub personal: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewRepo {
    /// [`Namespace::id`]; empty or `None` = personal.
    #[serde(default)]
    pub namespace: Option<String>,
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(default = "yes")]
    pub private: bool,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostedRepo {
    /// `owner/name` (GitLab: full path with subgroups).
    pub full_name: String,
    pub web_url: String,
    pub https_url: String,
    pub ssh_url: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// GitLab "Guest": sees issues, cannot read code of private projects.
    /// Elsewhere the same as `Read`.
    Guest,
    /// Can clone and pull (GitLab: "Reporter").
    Read,
    /// GitHub "Triage": read plus managing issues and pull requests.
    /// Elsewhere the same as `Read`.
    Triage,
    /// Can push.
    Write,
    /// Can push and manage the repository without destructive admin rights.
    Maintain,
    Admin,
}

/// Someone to invite, with their own access level.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Invitee {
    /// Username on the host (GitLab: or an email address).
    pub who: String,
    #[serde(default = "default_role")]
    pub role: Role,
}

fn default_role() -> Role {
    Role::Write
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InviteResult {
    pub who: String,
    pub ok: bool,
    pub message: String,
}

/// True if werk. can create repositories for this provider.
pub fn can_create(provider: Provider) -> bool {
    !matches!(provider, Provider::Generic)
}

/// True if werk. can invite collaborators for this provider.
pub fn can_invite(provider: Provider) -> bool {
    matches!(provider, Provider::GitHub | Provider::GitLab | Provider::Gitea)
}

pub(crate) struct Api {
    agent: ureq::Agent,
    base: String,
    auth: (&'static str, String),
}

impl Api {
    pub(crate) fn for_account(account: &Account) -> Result<Self> {
        let token = secrets::get_token(&account.id)?
            .ok_or_else(|| Error::Verify(format!("{} has no token – connect the account first", account.label)))?;
        let host = account.host.trim().trim_end_matches('/');
        let (base, auth) = match account.provider {
            Provider::GitHub => (
                if host == "github.com" { "https://api.github.com".to_string() } else { format!("https://{host}/api/v3") },
                ("Authorization", format!("Bearer {token}")),
            ),
            Provider::GitLab => (format!("https://{host}/api/v4"), ("PRIVATE-TOKEN", token)),
            Provider::Gitea => (format!("https://{host}/api/v1"), ("Authorization", format!("token {token}"))),
            Provider::Bitbucket => (
                "https://api.bitbucket.org/2.0".to_string(),
                ("Authorization", format!("Basic {}", crate::verify::base64(&format!("{}:{token}", account.username)))),
            ),
            Provider::Generic => {
                return Err(Error::Verify("creating repositories is not available for generic git servers".into()))
            }
        };
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(Duration::from_secs(30)))
            .user_agent("werk")
            .http_status_as_error(false)
            .build()
            .into();
        Ok(Self { agent, base, auth })
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub(crate) fn get(&self, path: &str) -> Result<Value> {
        let url = self.url(path);
        let resp = self.agent.get(&url).header(self.auth.0, &self.auth.1).header("Accept", "application/json").call();
        Self::finish(&url, resp)
    }

    /// Like [`get`](Self::get), but `Ok(None)` when the resource does not exist.
    pub(crate) fn get_opt(&self, path: &str) -> Result<Option<Value>> {
        let url = self.url(path);
        let resp = self.agent.get(&url).header(self.auth.0, &self.auth.1).header("Accept", "application/json").call();
        if let Ok(r) = &resp {
            if r.status().as_u16() == 404 {
                return Ok(None);
            }
        }
        Self::finish(&url, resp).map(Some)
    }

    pub(crate) fn delete(&self, path: &str) -> Result<Value> {
        let url = self.url(path);
        let resp = self.agent.delete(&url).header(self.auth.0, &self.auth.1).header("Accept", "application/json").call();
        Self::finish(&url, resp)
    }

    pub(crate) fn send(&self, method: &str, path: &str, body: Value) -> Result<Value> {
        let url = self.url(path);
        let req = match method {
            "PUT" => self.agent.put(&url),
            "PATCH" => self.agent.patch(&url),
            _ => self.agent.post(&url),
        };
        let resp = req.header(self.auth.0, &self.auth.1).header("Accept", "application/json").send_json(body);
        Self::finish(&url, resp)
    }

    fn finish(url: &str, resp: std::result::Result<ureq::http::Response<ureq::Body>, ureq::Error>) -> Result<Value> {
        let mut resp = resp.map_err(|e| Error::Verify(format!("could not reach {url}: {e}")))?;
        let status = resp.status().as_u16();
        let text = resp.body_mut().read_to_string().unwrap_or_default();
        let value: Value = if text.trim().is_empty() { Value::Null } else { serde_json::from_str(&text).unwrap_or(Value::String(text)) };
        if (200..300).contains(&status) {
            return Ok(value);
        }
        let detail = error_message(&value);
        Err(Error::Verify(match status {
            401 => "the token was rejected (401) – reconnect the account".to_string(),
            403 => format!("access denied (403) – the token may lack the scope for this (GitHub: repo, GitLab: api). {detail}"),
            404 => format!("not found (404) – the user, organisation or repository does not exist or is not visible to you. {detail}"),
            _ => format!("HTTP {status}: {detail}"),
        }
        .trim()
        .to_string()))
    }
}

/// Pulls a readable message out of the various provider error bodies.
fn error_message(v: &Value) -> String {
    let mut parts: Vec<String> = Vec::new();
    for key in ["message", "error_description", "error"] {
        match v.get(key) {
            Some(Value::String(s)) => parts.push(s.clone()),
            Some(Value::Object(o)) => {
                // GitLab: {"message": {"name": ["has already been taken"]}}; Bitbucket: {"error": {"message": ...}}
                if let Some(Value::String(m)) = o.get("message") {
                    parts.push(m.clone());
                }
                for (k, val) in o {
                    if let Value::Array(a) = val {
                        let msgs: Vec<String> = a.iter().filter_map(|x| x.as_str().map(String::from)).collect();
                        if !msgs.is_empty() {
                            parts.push(format!("{k} {}", msgs.join(", ")));
                        }
                    }
                }
            }
            Some(Value::Array(a)) => parts.extend(a.iter().filter_map(|x| x.as_str().map(String::from))),
            _ => {}
        }
    }
    // GitHub: {"errors": [{"message": "name already exists on this account"}]}
    if let Some(Value::Array(errs)) = v.get("errors") {
        parts.extend(errs.iter().filter_map(|e| e.get("message").and_then(|m| m.as_str()).map(String::from)));
    }
    if parts.is_empty() {
        if let Value::String(s) = v {
            parts.push(s.chars().take(300).collect());
        }
    }
    parts.dedup();
    parts.join(" – ")
}

pub(crate) fn s(v: &Value, key: &str) -> String {
    v.get(key).and_then(|x| x.as_str()).unwrap_or_default().to_string()
}

pub(crate) fn enc(path: &str) -> String {
    path.replace('%', "%25").replace('/', "%2F").replace(' ', "%20")
}

/// The user's own namespace plus organisations/groups they can create repositories in.
pub fn namespaces(account: &Account) -> Result<Vec<Namespace>> {
    let api = Api::for_account(account)?;
    let personal = |path: String| Namespace { id: String::new(), display_name: path.clone(), path, personal: true };
    let mut out = Vec::new();
    match account.provider {
        Provider::GitHub | Provider::Gitea => {
            let me = api.get("/user")?;
            out.push(personal(s(&me, "login")));
            // Without the read:org scope GitHub only lists public memberships – not fatal.
            if let Ok(Value::Array(orgs)) = api.get("/user/orgs?per_page=100") {
                for o in orgs {
                    let path = [s(&o, "login"), s(&o, "name"), s(&o, "username")].into_iter().find(|x| !x.is_empty()).unwrap_or_default();
                    let display = [s(&o, "full_name"), path.clone()].into_iter().find(|x| !x.is_empty()).unwrap_or_default();
                    out.push(Namespace { id: path.clone(), path, display_name: display, personal: false });
                }
            }
        }
        Provider::GitLab => {
            let me = api.get("/user")?;
            out.push(personal(s(&me, "username")));
            // Developer (30) can create projects in a group by default.
            if let Ok(Value::Array(groups)) = api.get("/groups?min_access_level=30&per_page=100") {
                for g in groups {
                    let id = g.get("id").map(|i| i.to_string()).unwrap_or_default();
                    out.push(Namespace { id, path: s(&g, "full_path"), display_name: s(&g, "full_name"), personal: false });
                }
            }
        }
        Provider::Bitbucket => {
            let v = api.get("/user/permissions/workspaces?pagelen=100")?;
            for item in v.get("values").and_then(|x| x.as_array()).into_iter().flatten() {
                let ws = item.get("workspace").cloned().unwrap_or(Value::Null);
                let slug = s(&ws, "slug");
                out.push(Namespace { id: slug.clone(), path: slug, display_name: s(&ws, "name"), personal: false });
            }
            if out.is_empty() {
                return Err(Error::Verify("no Bitbucket workspace found for this account".into()));
            }
        }
        Provider::Generic => unreachable!("rejected in Api::for_account"),
    }
    Ok(out)
}

/// A repository the account can access, as listed for cloning.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRepo {
    /// `owner/name` (GitLab: full path with subgroups).
    pub full_name: String,
    pub name: String,
    pub description: String,
    pub private: bool,
    pub web_url: String,
    pub https_url: String,
    pub ssh_url: String,
    /// The URL werk. clones with for this account (HTTPS with a token, SSH with only a key).
    pub clone_url: String,
    /// ISO 8601 timestamp of the last change, as the provider reports it.
    pub updated_at: String,
}

/// Picks HTTPS (werk's credential helper) when the account has a token or no
/// SSH key, otherwise SSH.
pub fn preferred_url<'a>(account: &Account, https: &'a str, ssh: &'a str) -> &'a str {
    let use_https = account.has_token || account.ssh_key_path.as_deref().map_or(true, |k| k.trim().is_empty());
    if (use_https && !https.is_empty()) || ssh.is_empty() {
        https
    } else {
        ssh
    }
}

/// Repositories the account owns, collaborates on or can see through its
/// organisations/groups, most recently updated first (at most ~1000).
pub fn list_repos(account: &Account) -> Result<Vec<RemoteRepo>> {
    const MAX_PAGES: usize = 10;
    let api = Api::for_account(account)?;
    let mut out = Vec::new();
    let mut push = |full_name: String, name: String, description: String, private: bool, web: String, https: String, ssh: String, updated: String| {
        let clone_url = preferred_url(account, &https, &ssh).to_string();
        out.push(RemoteRepo {
            full_name,
            name,
            description,
            private,
            web_url: web,
            https_url: https,
            ssh_url: ssh,
            clone_url,
            updated_at: updated,
        });
    };
    let flag = |v: &Value, key: &str| v.get(key).and_then(|x| x.as_bool()).unwrap_or(false);
    match account.provider {
        Provider::GitHub | Provider::Gitea => {
            let per_page = if account.provider == Provider::GitHub { 100 } else { 50 };
            for page in 1..=MAX_PAGES {
                let path = if account.provider == Provider::GitHub {
                    format!("/user/repos?per_page=100&sort=updated&affiliation=owner,collaborator,organization_member&page={page}")
                } else {
                    format!("/user/repos?limit=50&page={page}")
                };
                let Value::Array(items) = api.get(&path)? else { break };
                let n = items.len();
                for r in items {
                    push(
                        s(&r, "full_name"),
                        s(&r, "name"),
                        s(&r, "description"),
                        flag(&r, "private"),
                        s(&r, "html_url"),
                        s(&r, "clone_url"),
                        s(&r, "ssh_url"),
                        s(&r, "updated_at"),
                    );
                }
                if n < per_page {
                    break;
                }
            }
        }
        Provider::GitLab => {
            for page in 1..=MAX_PAGES {
                let path = format!("/projects?membership=true&simple=true&per_page=100&order_by=last_activity_at&page={page}");
                let Value::Array(items) = api.get(&path)? else { break };
                let n = items.len();
                for r in items {
                    push(
                        s(&r, "path_with_namespace"),
                        s(&r, "name"),
                        s(&r, "description"),
                        s(&r, "visibility") != "public",
                        s(&r, "web_url"),
                        s(&r, "http_url_to_repo"),
                        s(&r, "ssh_url_to_repo"),
                        s(&r, "last_activity_at"),
                    );
                }
                if n < 100 {
                    break;
                }
            }
        }
        Provider::Bitbucket => {
            let mut path = "/repositories?role=member&pagelen=100&sort=-updated_on".to_string();
            for _ in 0..MAX_PAGES {
                let v = api.get(&path)?;
                for r in v.get("values").and_then(|x| x.as_array()).into_iter().flatten() {
                    let links = r.get("links").cloned().unwrap_or(Value::Null);
                    let clone = |kind: &str| {
                        links
                            .get("clone")
                            .and_then(|c| c.as_array())
                            .and_then(|a| a.iter().find(|l| s(l, "name") == kind))
                            .map(|l| s(l, "href"))
                            .unwrap_or_default()
                    };
                    push(
                        s(r, "full_name"),
                        s(r, "name"),
                        s(r, "description"),
                        flag(r, "is_private"),
                        links.get("html").map(|h| s(h, "href")).unwrap_or_default(),
                        strip_userinfo(&clone("https")),
                        clone("ssh"),
                        s(r, "updated_on"),
                    );
                }
                // `next` is an absolute URL on the same API.
                match v.get("next").and_then(|n| n.as_str()).and_then(|n| n.strip_prefix(&api.base)) {
                    Some(next) => path = next.to_string(),
                    None => break,
                }
            }
        }
        Provider::Generic => unreachable!("rejected in Api::for_account"),
    }
    out.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(out)
}

/// Creates an empty repository (no README, so the first push of the local project fits).
pub fn create_repo(account: &Account, req: &NewRepo) -> Result<HostedRepo> {
    let name = req.name.trim();
    if name.is_empty() {
        return Err(Error::Invalid("the repository needs a name".into()));
    }
    let ns = req.namespace.as_deref().map(str::trim).filter(|n| !n.is_empty());
    let api = Api::for_account(account)?;
    match account.provider {
        Provider::GitHub | Provider::Gitea => {
            let path = match ns {
                Some(org) => format!("/orgs/{org}/repos"),
                None => "/user/repos".to_string(),
            };
            let v = api.send(
                "POST",
                &path,
                json!({ "name": name, "description": req.description, "private": req.private, "auto_init": false }),
            )?;
            Ok(HostedRepo {
                full_name: s(&v, "full_name"),
                web_url: s(&v, "html_url"),
                https_url: s(&v, "clone_url"),
                ssh_url: s(&v, "ssh_url"),
            })
        }
        Provider::GitLab => {
            let mut body = json!({
                "name": name,
                "path": path_slug(name),
                "description": req.description,
                "visibility": if req.private { "private" } else { "public" },
                "initialize_with_readme": false,
            });
            if let Some(id) = ns {
                body["namespace_id"] = json!(id.parse::<u64>().map(Value::from).unwrap_or(Value::String(id.into())));
            }
            let v = api.send("POST", "/projects", body)?;
            Ok(HostedRepo {
                full_name: s(&v, "path_with_namespace"),
                web_url: s(&v, "web_url"),
                https_url: s(&v, "http_url_to_repo"),
                ssh_url: s(&v, "ssh_url_to_repo"),
            })
        }
        Provider::Bitbucket => {
            let ws = ns.ok_or_else(|| Error::Invalid("choose a Bitbucket workspace".into()))?;
            let slug = path_slug(name);
            let v = api.send(
                "POST",
                &format!("/repositories/{ws}/{slug}"),
                json!({ "scm": "git", "is_private": req.private, "description": req.description, "name": name }),
            )?;
            let links = v.get("links").cloned().unwrap_or(Value::Null);
            let clone = |kind: &str| {
                links
                    .get("clone")
                    .and_then(|c| c.as_array())
                    .and_then(|a| a.iter().find(|l| s(l, "name") == kind))
                    .map(|l| s(l, "href"))
                    .unwrap_or_default()
            };
            Ok(HostedRepo {
                full_name: s(&v, "full_name"),
                web_url: links.get("html").map(|h| s(h, "href")).unwrap_or_default(),
                // Drop the "user@" Bitbucket puts in clone URLs; the account supplies credentials.
                https_url: strip_userinfo(&clone("https")),
                ssh_url: clone("ssh"),
            })
        }
        Provider::Generic => unreachable!("rejected in Api::for_account"),
    }
}

/// Invites people to `repo` (`HostedRepo::full_name`). GitHub/Gitea take
/// usernames; GitLab takes usernames or email addresses. Each entry is
/// reported separately so one typo does not block the others.
pub fn invite(account: &Account, repo: &str, people: &[String], role: Role) -> Result<Vec<InviteResult>> {
    let people: Vec<(String, Role)> = people.iter().map(|p| (p.clone(), role)).collect();
    invite_each(account, repo, &people)
}

/// Like [`invite`], with an access level per person.
pub fn invite_each(account: &Account, repo: &str, people: &[(String, Role)]) -> Result<Vec<InviteResult>> {
    if !can_invite(account.provider) {
        return Err(Error::Verify(format!(
            "{} has no API for invitations – invite people on the website",
            account.provider.label()
        )));
    }
    let api = Api::for_account(account)?;
    let mut results = Vec::new();
    for (who, role) in people.iter().map(|(p, r)| (p.trim().trim_start_matches('@'), *r)).filter(|(p, _)| !p.is_empty()) {
        let r = invite_one(&api, account.provider, repo, who, role);
        results.push(match r {
            Ok(message) => InviteResult { who: who.into(), ok: true, message },
            Err(e) => InviteResult { who: who.into(), ok: false, message: e.to_string() },
        });
    }
    Ok(results)
}

fn invite_one(api: &Api, provider: Provider, repo: &str, who: &str, role: Role) -> Result<String> {
    match provider {
        Provider::GitHub => {
            let permission = match role {
                Role::Guest | Role::Read => "pull",
                Role::Triage => "triage",
                Role::Write => "push",
                Role::Maintain => "maintain",
                Role::Admin => "admin",
            };
            let v = api.send("PUT", &format!("/repos/{repo}/collaborators/{who}"), json!({ "permission": permission }))?;
            Ok(if v.is_null() { "already has access".into() } else { "invitation sent".into() })
        }
        Provider::Gitea => {
            let permission = match role {
                Role::Guest | Role::Read | Role::Triage => "read",
                Role::Write => "write",
                Role::Maintain | Role::Admin => "admin",
            };
            api.send("PUT", &format!("/repos/{repo}/collaborators/{who}"), json!({ "permission": permission }))?;
            Ok("added as collaborator".into())
        }
        Provider::GitLab => {
            let level = match role {
                Role::Guest => 10,
                Role::Read | Role::Triage => 20,
                Role::Write => 30,
                Role::Maintain | Role::Admin => 40,
            };
            let project = enc(repo);
            if who.contains('@') {
                let v = api.send("POST", &format!("/projects/{project}/invitations"), json!({ "email": who, "access_level": level }))?;
                // The invitations endpoint reports per-address failures with HTTP 201.
                if s(&v, "status") == "error" {
                    return Err(Error::Verify(error_message(&v)));
                }
                Ok("invitation email sent".into())
            } else {
                let users = api.get(&format!("/users?username={}", enc(who)))?;
                let id = users
                    .as_array()
                    .and_then(|a| a.first())
                    .and_then(|u| u.get("id"))
                    .and_then(|i| i.as_u64())
                    .ok_or_else(|| Error::Verify(format!("no GitLab user named {who}")))?;
                api.send("POST", &format!("/projects/{project}/members"), json!({ "user_id": id, "access_level": level }))?;
                Ok("added as member".into())
            }
        }
        _ => unreachable!("checked by can_invite"),
    }
}

/// A user account on a git host, as found by [`lookup_user`].
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HostUser {
    pub username: String,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    pub web_url: Option<String>,
}

/// Looks up a user by exact username on the account's host. `Ok(None)` if
/// there is no such user; an error if the host cannot tell (no API, offline).
pub fn lookup_user(account: &Account, username: &str) -> Result<Option<HostUser>> {
    let who = username.trim().trim_start_matches('@');
    if who.is_empty() || who.contains('@') || who.contains('/') {
        return Ok(None);
    }
    let api = Api::for_account(account)?;
    let user = match account.provider {
        Provider::GitHub => api.get_opt(&format!("/users/{}", enc(who)))?.map(|u| HostUser {
            username: s(&u, "login"),
            name: opt(&u, "name"),
            avatar_url: opt(&u, "avatar_url"),
            web_url: opt(&u, "html_url"),
        }),
        Provider::Gitea => api.get_opt(&format!("/users/{}", enc(who)))?.map(|u| HostUser {
            username: s(&u, "login"),
            name: opt(&u, "full_name"),
            avatar_url: opt(&u, "avatar_url"),
            web_url: opt(&u, "html_url"),
        }),
        Provider::GitLab => api
            .get(&format!("/users?username={}", enc(who)))?
            .as_array()
            .and_then(|a| a.first().cloned())
            .map(|u| HostUser {
                username: s(&u, "username"),
                name: opt(&u, "name"),
                avatar_url: opt(&u, "avatar_url"),
                web_url: opt(&u, "web_url"),
            }),
        Provider::Bitbucket => {
            return Err(Error::Verify("Bitbucket cannot look up users by name".into()));
        }
        Provider::Generic => unreachable!("rejected in Api::for_account"),
    };
    Ok(user.filter(|u| !u.username.is_empty()))
}

/// Someone with access to a repository (or invited to it).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Collaborator {
    /// Username on the host (GitLab pending invitations: the email address).
    pub login: String,
    pub name: Option<String>,
    pub avatar_url: Option<String>,
    pub web_url: Option<String>,
    /// Provider's own name for the access level, e.g. "admin", "Developer".
    pub role: Option<String>,
    /// Invited, but has not accepted yet.
    pub pending: bool,
    /// Pass back to [`remove_person`]: GitHub/Gitea pending invitation id,
    /// GitLab user id (members) or email address (pending invitations).
    pub id: Option<String>,
    /// False for owners and access inherited from a group/organisation, which
    /// cannot be taken away on the repository itself.
    pub removable: bool,
}

pub(crate) fn opt(v: &Value, key: &str) -> Option<String> {
    Some(s(v, key)).filter(|x| !x.is_empty())
}

fn gitlab_level(level: u64) -> String {
    match level {
        0..=9 => "No access",
        10 => "Guest",
        11..=19 => "Planner",
        20 => "Reporter",
        21..=39 => "Developer",
        40..=49 => "Maintainer",
        _ => "Owner",
    }
    .to_string()
}

/// People with access to `repo` (`owner/name`), plus pending invitations where
/// the provider shows them to the account. Listing usually needs push access;
/// pending invitations need admin rights and are left out silently otherwise.
pub fn collaborators(account: &Account, repo: &str) -> Result<Vec<Collaborator>> {
    let api = Api::for_account(account)?;
    let mut out = Vec::new();
    match account.provider {
        Provider::GitHub => {
            let v = api.get(&format!("/repos/{repo}/collaborators?per_page=100&affiliation=all"))?;
            // Only direct collaborators can be removed here; organisation members
            // and teams get their access elsewhere.
            let direct: Vec<String> = api
                .get(&format!("/repos/{repo}/collaborators?per_page=100&affiliation=direct"))
                .ok()
                .and_then(|d| d.as_array().map(|a| a.iter().map(|u| s(u, "login").to_lowercase()).collect()))
                .unwrap_or_default();
            let owner = repo.split('/').next().unwrap_or_default().to_lowercase();
            for u in v.as_array().into_iter().flatten() {
                let login = s(u, "login");
                let removable = direct.contains(&login.to_lowercase()) && login.to_lowercase() != owner;
                out.push(Collaborator {
                    login,
                    name: None,
                    avatar_url: opt(u, "avatar_url"),
                    web_url: opt(u, "html_url"),
                    role: opt(u, "role_name"),
                    pending: false,
                    id: None,
                    removable,
                });
            }
            if let Ok(Value::Array(invites)) = api.get(&format!("/repos/{repo}/invitations?per_page=100")) {
                for i in invites {
                    let u = i.get("invitee").cloned().unwrap_or(Value::Null);
                    out.push(Collaborator {
                        login: s(&u, "login"),
                        name: None,
                        avatar_url: opt(&u, "avatar_url"),
                        web_url: opt(&u, "html_url"),
                        role: opt(&i, "permissions"),
                        pending: true,
                        id: i.get("id").map(|x| x.to_string().trim_matches('"').to_string()),
                        removable: true,
                    });
                }
            }
        }
        Provider::Gitea => {
            // The owner is not part of the collaborator list.
            let info = api.get(&format!("/repos/{repo}"))?;
            if let Some(owner) = info.get("owner") {
                out.push(Collaborator {
                    login: s(owner, "login"),
                    name: opt(owner, "full_name"),
                    avatar_url: opt(owner, "avatar_url"),
                    web_url: opt(owner, "html_url"),
                    role: Some("owner".into()),
                    pending: false,
                    id: None,
                    removable: false,
                });
            }
            let v = api.get(&format!("/repos/{repo}/collaborators?limit=50"))?;
            for u in v.as_array().into_iter().flatten() {
                out.push(Collaborator {
                    login: s(u, "login"),
                    name: opt(u, "full_name"),
                    avatar_url: opt(u, "avatar_url"),
                    web_url: opt(u, "html_url"),
                    role: Some("collaborator".into()),
                    pending: false,
                    id: None,
                    removable: true,
                });
            }
        }
        Provider::GitLab => {
            let project = enc(repo);
            let v = api.get(&format!("/projects/{project}/members/all?per_page=100"))?;
            // Members of the project itself; the rest is inherited from groups.
            let direct: Vec<u64> = api
                .get(&format!("/projects/{project}/members?per_page=100"))
                .ok()
                .and_then(|d| d.as_array().map(|a| a.iter().filter_map(|u| u.get("id").and_then(|i| i.as_u64())).collect()))
                .unwrap_or_default();
            for u in v.as_array().into_iter().flatten() {
                let level = u.get("access_level").and_then(|l| l.as_u64()).unwrap_or(0);
                let uid = u.get("id").and_then(|i| i.as_u64());
                out.push(Collaborator {
                    login: s(u, "username"),
                    name: opt(u, "name"),
                    avatar_url: opt(u, "avatar_url"),
                    web_url: opt(u, "web_url"),
                    role: Some(gitlab_level(level)),
                    pending: false,
                    id: uid.map(|i| i.to_string()),
                    removable: uid.is_some_and(|i| direct.contains(&i)) && level < 50,
                });
            }
            if let Ok(Value::Array(invites)) = api.get(&format!("/projects/{project}/invitations?per_page=100")) {
                for i in invites {
                    let level = i.get("access_level").and_then(|l| l.as_u64()).unwrap_or(0);
                    out.push(Collaborator {
                        login: s(&i, "invite_email"),
                        name: None,
                        avatar_url: None,
                        web_url: None,
                        role: Some(gitlab_level(level)),
                        pending: true,
                        id: opt(&i, "invite_email"),
                        removable: true,
                    });
                }
            }
        }
        Provider::Bitbucket => {
            let v = api.get(&format!("/repositories/{repo}/permissions-config/users?pagelen=100"))?;
            for item in v.get("values").and_then(|x| x.as_array()).into_iter().flatten() {
                let u = item.get("user").cloned().unwrap_or(Value::Null);
                let links = u.get("links").cloned().unwrap_or(Value::Null);
                out.push(Collaborator {
                    login: [s(&u, "nickname"), s(&u, "display_name")].into_iter().find(|x| !x.is_empty()).unwrap_or_default(),
                    name: opt(&u, "display_name"),
                    avatar_url: links.get("avatar").and_then(|a| opt(a, "href")),
                    web_url: links.get("html").and_then(|a| opt(a, "href")),
                    role: opt(item, "permission"),
                    pending: false,
                    id: None,
                    removable: false,
                });
            }
        }
        Provider::Generic => unreachable!("rejected in Api::for_account"),
    }
    // Same person listed twice (GitLab: inherited + direct membership).
    let mut seen = std::collections::HashSet::new();
    out.retain(|c| !c.login.is_empty() && seen.insert((c.login.to_lowercase(), c.pending)));
    Ok(out)
}

/// Takes away someone's access to `repo`, or withdraws a pending invitation.
/// `id` is [`Collaborator::id`].
pub fn remove_person(account: &Account, repo: &str, login: &str, pending: bool, id: Option<&str>) -> Result<()> {
    let api = Api::for_account(account)?;
    let who = enc(login.trim());
    match account.provider {
        Provider::GitHub if pending => {
            let id = id.ok_or_else(|| Error::Invalid("the invitation id is missing – reload the list".into()))?;
            api.delete(&format!("/repos/{repo}/invitations/{id}"))?;
        }
        Provider::GitHub | Provider::Gitea => {
            api.delete(&format!("/repos/{repo}/collaborators/{who}"))?;
        }
        Provider::GitLab => {
            let project = enc(repo);
            if pending {
                api.delete(&format!("/projects/{project}/invitations/{}", enc(id.unwrap_or(login))))?;
            } else {
                let uid = match id {
                    Some(i) => i.to_string(),
                    None => api
                        .get(&format!("/users?username={who}"))?
                        .as_array()
                        .and_then(|a| a.first())
                        .and_then(|u| u.get("id"))
                        .and_then(|i| i.as_u64())
                        .ok_or_else(|| Error::Verify(format!("no GitLab user named {login}")))?
                        .to_string(),
                };
                api.delete(&format!("/projects/{project}/members/{uid}"))?;
            }
        }
        Provider::Bitbucket => {
            return Err(Error::Verify("remove people from Bitbucket repositories on the website".into()));
        }
        Provider::Generic => unreachable!("rejected in Api::for_account"),
    }
    Ok(())
}

/// Repository path as GitLab/Bitbucket want it: lowercase, `-` for spaces.
pub fn path_slug(name: &str) -> String {
    let mut out = String::new();
    for c in name.trim().chars() {
        if c.is_ascii_alphanumeric() || c == '_' || c == '.' {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

fn strip_userinfo(url: &str) -> String {
    let Some((scheme, rest)) = url.split_once("://") else { return url.to_string() };
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    let host = authority.rsplit('@').next().unwrap_or(authority);
    format!("{scheme}://{host}/{path}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slugs_and_urls() {
        assert_eq!(path_slug("Moon Fall Demo"), "moon-fall-demo");
        assert_eq!(strip_userinfo("https://tim@bitbucket.org/ws/x.git"), "https://bitbucket.org/ws/x.git");
        assert_eq!(strip_userinfo("https://bitbucket.org/ws/x.git"), "https://bitbucket.org/ws/x.git");
        assert_eq!(enc("group/sub/x"), "group%2Fsub%2Fx");
    }

    #[test]
    fn error_messages_from_providers() {
        let gh = json!({"message": "Repository creation failed.", "errors": [{"message": "name already exists on this account"}]});
        assert_eq!(error_message(&gh), "Repository creation failed. – name already exists on this account");
        let gl = json!({"message": {"name": ["has already been taken"]}});
        assert_eq!(error_message(&gl), "name has already been taken");
    }
}
