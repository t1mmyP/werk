//! Issues and pull/merge requests on the hosting provider.
//!
//! One data model for GitHub, GitLab and Gitea; a GitLab merge request is a
//! [`Kind::Pull`] like a GitHub pull request. Bitbucket and generic git
//! servers are not supported here (see [`supports`]).

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::hosting::{enc, opt, s, Api};
use crate::model::{Account, Provider};

/// Items per list request.
const PAGE: usize = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kind {
    Issue,
    Pull,
}

/// Which items a list shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum StateFilter {
    Open,
    /// Closed and (pull requests) merged.
    Closed,
    All,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum MergeMethod {
    Merge,
    Squash,
    Rebase,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct User {
    pub login: String,
    pub avatar_url: Option<String>,
    pub web_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Label {
    pub name: String,
    /// `#rrggbb`, if the provider has one.
    pub color: Option<String>,
}

/// An issue or pull request as shown in a list.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub kind: Kind,
    /// GitHub/Gitea number, GitLab iid.
    pub number: u64,
    pub title: String,
    /// "open", "closed" or "merged".
    pub state: String,
    pub draft: bool,
    pub author: Option<User>,
    /// ISO 8601.
    pub created_at: String,
    pub updated_at: String,
    /// Not reported by every list endpoint (GitHub pull list).
    pub comments: Option<u64>,
    pub labels: Vec<Label>,
    pub assignees: Vec<User>,
    pub web_url: Option<String>,
    /// Pull requests: source and target branch.
    pub head: Option<String>,
    pub base: Option<String>,
    /// Pull requests: the source branch lives in another repository (fork).
    pub from_fork: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: String,
    pub author: Option<User>,
    pub body: String,
    pub created_at: String,
    pub web_url: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Detail {
    pub item: Item,
    pub body: String,
    pub comments: Vec<Comment>,
    /// Pull requests: the host's view of whether it can be merged
    /// (`None` while the host is still working it out).
    pub mergeable: Option<bool>,
    pub additions: Option<u64>,
    pub deletions: Option<u64>,
    pub changed_files: Option<u64>,
    pub commits: Option<u64>,
}

/// Changes to an issue or pull request; `None` leaves a field as it is.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Patch {
    pub title: Option<String>,
    pub body: Option<String>,
    /// "open" or "closed".
    pub state: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewItem {
    pub title: String,
    #[serde(default)]
    pub body: String,
    /// Pull requests only.
    pub head: Option<String>,
    pub base: Option<String>,
    #[serde(default)]
    pub draft: bool,
}

/// Whether werk can show issues and pull requests for this provider.
pub fn supports(provider: Provider) -> bool {
    matches!(provider, Provider::GitHub | Provider::GitLab | Provider::Gitea)
}

/// The merge methods the provider's API offers.
pub fn merge_methods(provider: Provider) -> Vec<MergeMethod> {
    match provider {
        Provider::GitLab => vec![MergeMethod::Merge, MergeMethod::Squash],
        _ => vec![MergeMethod::Merge, MergeMethod::Squash, MergeMethod::Rebase],
    }
}

pub(crate) fn api(account: &Account) -> Result<Api> {
    if !supports(account.provider) {
        return Err(Error::Verify(format!("issues and pull requests are not available for {}", account.provider.label())));
    }
    Api::for_account(account)
}

/// Percent-encodes a query value.
pub(crate) fn q(value: &str) -> String {
    let mut out = String::new();
    for b in value.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

pub(crate) fn u(v: &Value, key: &str) -> Option<u64> {
    v.get(key).and_then(|x| x.as_u64().or_else(|| x.as_str().and_then(|s| s.trim_end_matches('+').parse().ok())))
}

pub(crate) fn b(v: &Value, key: &str) -> bool {
    v.get(key).and_then(|x| x.as_bool()).unwrap_or(false)
}

fn color(c: &str) -> Option<String> {
    let c = c.trim().trim_start_matches('#');
    (!c.is_empty()).then(|| format!("#{c}"))
}

// ---- parsing ---------------------------------------------------------------------

pub(crate) fn user(provider: Provider, v: &Value) -> Option<User> {
    if !v.is_object() {
        return None;
    }
    let login = match provider {
        Provider::GitLab => s(v, "username"),
        _ => s(v, "login"),
    };
    if login.is_empty() {
        return None;
    }
    Some(User {
        login,
        avatar_url: opt(v, "avatar_url"),
        web_url: opt(v, if provider == Provider::GitLab { "web_url" } else { "html_url" }),
    })
}

fn users(provider: Provider, v: Option<&Value>) -> Vec<User> {
    v.and_then(|a| a.as_array()).into_iter().flatten().filter_map(|x| user(provider, x)).collect()
}

fn labels(v: Option<&Value>) -> Vec<Label> {
    v.and_then(|a| a.as_array())
        .into_iter()
        .flatten()
        .filter_map(|l| match l {
            // GitLab without label details: plain names
            Value::String(name) => Some(Label { name: name.clone(), color: None }),
            Value::Object(_) => Some(Label { name: s(l, "name"), color: color(&s(l, "color")) }),
            _ => None,
        })
        .filter(|l| !l.name.is_empty())
        .collect()
}

fn item(provider: Provider, kind: Kind, v: &Value) -> Item {
    match provider {
        Provider::GitLab => {
            let state = match s(v, "state").as_str() {
                "opened" => "open".to_string(),
                other => other.to_string(),
            };
            let pull = kind == Kind::Pull;
            Item {
                kind,
                number: u(v, "iid").unwrap_or(0),
                title: s(v, "title"),
                state,
                draft: b(v, "draft") || b(v, "work_in_progress"),
                author: v.get("author").and_then(|a| user(provider, a)),
                created_at: s(v, "created_at"),
                updated_at: s(v, "updated_at"),
                comments: u(v, "user_notes_count"),
                labels: labels(v.get("labels")),
                assignees: users(provider, v.get("assignees")),
                web_url: opt(v, "web_url"),
                head: pull.then(|| s(v, "source_branch")),
                base: pull.then(|| s(v, "target_branch")),
                from_fork: pull && u(v, "source_project_id") != u(v, "target_project_id"),
            }
        }
        _ => {
            let pull = kind == Kind::Pull;
            let merged = b(v, "merged") || v.get("merged_at").is_some_and(|m| m.is_string());
            let state = match s(v, "state").as_str() {
                "closed" if pull && merged => "merged".to_string(),
                other => other.to_string(),
            };
            let repo_id = |side: &str| v.get(side).and_then(|x| x.get("repo")).and_then(|r| u(r, "id"));
            Item {
                kind,
                number: u(v, "number").unwrap_or(0),
                title: s(v, "title"),
                state,
                draft: b(v, "draft"),
                author: v.get("user").and_then(|a| user(provider, a)),
                created_at: s(v, "created_at"),
                updated_at: s(v, "updated_at"),
                comments: u(v, "comments"),
                labels: labels(v.get("labels")),
                assignees: users(provider, v.get("assignees")),
                web_url: opt(v, "html_url"),
                head: pull.then(|| v.get("head").map(|h| s(h, "ref")).unwrap_or_default()),
                base: pull.then(|| v.get("base").map(|h| s(h, "ref")).unwrap_or_default()),
                from_fork: pull && repo_id("head") != repo_id("base"),
            }
        }
    }
}

fn comment(provider: Provider, v: &Value) -> Comment {
    let id = v.get("id").map(|x| x.to_string()).unwrap_or_default();
    match provider {
        Provider::GitLab => Comment {
            id,
            author: v.get("author").and_then(|a| user(provider, a)),
            body: s(v, "body"),
            created_at: s(v, "created_at"),
            web_url: None,
        },
        _ => Comment {
            id,
            author: v.get("user").and_then(|a| user(provider, a)),
            body: s(v, "body"),
            created_at: s(v, "created_at"),
            web_url: opt(v, "html_url"),
        },
    }
}

// ---- paths ------------------------------------------------------------------------

/// GitHub/Gitea: `/repos/{repo}`, GitLab: `/projects/{id}`.
pub(crate) fn root(provider: Provider, repo: &str) -> String {
    match provider {
        Provider::GitLab => format!("/projects/{}", enc(repo)),
        _ => format!("/repos/{repo}"),
    }
}

/// The item itself.
fn item_path(provider: Provider, repo: &str, kind: Kind, number: u64) -> String {
    let r = root(provider, repo);
    match (provider, kind) {
        (Provider::GitLab, Kind::Issue) => format!("{r}/issues/{number}"),
        (Provider::GitLab, Kind::Pull) => format!("{r}/merge_requests/{number}"),
        (_, Kind::Issue) => format!("{r}/issues/{number}"),
        (_, Kind::Pull) => format!("{r}/pulls/{number}"),
    }
}

/// Where conversation comments live (GitHub/Gitea: pull requests are issues too).
fn comments_path(provider: Provider, repo: &str, kind: Kind, number: u64) -> String {
    match provider {
        Provider::GitLab => format!("{}/notes", item_path(provider, repo, kind, number)),
        _ => format!("{}/issues/{number}/comments", root(provider, repo)),
    }
}

// ---- operations -------------------------------------------------------------------

/// Issues or pull requests of `repo` (`owner/name`), most recently updated first.
pub fn list(account: &Account, repo: &str, kind: Kind, state: StateFilter, search: Option<&str>) -> Result<Vec<Item>> {
    let api = api(account)?;
    let p = account.provider;
    let r = root(p, repo);
    let search = search.map(str::trim).filter(|s| !s.is_empty());
    let mut items: Vec<Item> = match p {
        Provider::GitHub => {
            if let Some(text) = search {
                let st = match state {
                    StateFilter::Open => " is:open",
                    StateFilter::Closed => " is:closed",
                    StateFilter::All => "",
                };
                let is = if kind == Kind::Pull { "pr" } else { "issue" };
                let query = format!("{text} repo:{repo} is:{is}{st}");
                let v = api.get(&format!("/search/issues?q={}&sort=updated&order=desc&per_page={PAGE}", q(&query)))?;
                v.get("items").and_then(|a| a.as_array()).into_iter().flatten().map(|x| github_search_item(kind, x)).collect()
            } else {
                let st = match state {
                    StateFilter::Open => "open",
                    StateFilter::Closed => "closed",
                    StateFilter::All => "all",
                };
                let path = match kind {
                    Kind::Issue => format!("{r}/issues?state={st}&sort=updated&direction=desc&per_page={PAGE}"),
                    Kind::Pull => format!("{r}/pulls?state={st}&sort=updated&direction=desc&per_page={PAGE}"),
                };
                let v = api.get(&path)?;
                v.as_array()
                    .into_iter()
                    .flatten()
                    // The issue list contains pull requests as well.
                    .filter(|x| kind == Kind::Pull || x.get("pull_request").is_none())
                    .map(|x| item(p, kind, x))
                    .collect()
            }
        }
        Provider::Gitea => {
            let st = match state {
                StateFilter::Open => "open",
                StateFilter::Closed => "closed",
                StateFilter::All => "all",
            };
            let path = match kind {
                Kind::Issue => {
                    let mut path = format!("{r}/issues?state={st}&type=issues&limit={PAGE}");
                    if let Some(text) = search {
                        path.push_str(&format!("&q={}", q(text)));
                    }
                    path
                }
                Kind::Pull => format!("{r}/pulls?state={st}&sort=recentupdate&limit={PAGE}"),
            };
            let v = api.get(&path)?;
            let mut items: Vec<Item> = v.as_array().into_iter().flatten().map(|x| item(p, kind, x)).collect();
            if kind == Kind::Pull {
                if let Some(text) = search {
                    let needle = text.to_lowercase();
                    items.retain(|i| i.title.to_lowercase().contains(&needle) || i.number.to_string() == needle);
                }
            }
            items
        }
        Provider::GitLab => {
            // "closed" in werk includes merged merge requests.
            let st = match (state, kind) {
                (StateFilter::Open, _) => "opened",
                (StateFilter::Closed, Kind::Issue) => "closed",
                (StateFilter::Closed, Kind::Pull) | (StateFilter::All, _) => "all",
            };
            let what = if kind == Kind::Pull { "merge_requests" } else { "issues" };
            let mut path =
                format!("{r}/{what}?state={st}&order_by=updated_at&sort=desc&per_page={PAGE}&with_labels_details=true");
            if let Some(text) = search {
                path.push_str(&format!("&search={}", q(text)));
            }
            let v = api.get(&path)?;
            let mut items: Vec<Item> = v.as_array().into_iter().flatten().map(|x| item(p, kind, x)).collect();
            if state == StateFilter::Closed {
                items.retain(|i| i.state != "open");
            }
            items
        }
        _ => unreachable!("rejected in api()"),
    };
    items.retain(|i| i.number > 0);
    Ok(items)
}

/// GitHub search results are issue-shaped, also for pull requests.
fn github_search_item(kind: Kind, v: &Value) -> Item {
    let mut it = item(Provider::GitHub, Kind::Issue, v);
    if kind == Kind::Pull {
        it.kind = Kind::Pull;
        let merged = v.get("pull_request").and_then(|p| p.get("merged_at")).is_some_and(|m| m.is_string());
        if it.state == "closed" && merged {
            it.state = "merged".into();
        }
    }
    it
}

/// One issue or pull request with its description and conversation.
pub fn detail(account: &Account, repo: &str, kind: Kind, number: u64) -> Result<Detail> {
    let api = api(account)?;
    let p = account.provider;
    let path = item_path(p, repo, kind, number);
    let mut v = api.get(&path)?;
    if p == Provider::GitLab && kind == Kind::Pull {
        // The plain MR endpoint has no line counts; `changes_count` comes with it though.
        if let Ok(full) = api.get(&format!("{path}?include_diverged_commits_count=true&with_labels_details=true")) {
            v = full;
        }
    }
    let it = item(p, kind, &v);
    let body = match p {
        Provider::GitLab => s(&v, "description"),
        _ => s(&v, "body"),
    };

    let mut comments: Vec<Comment> = Vec::new();
    let cpath = comments_path(p, repo, kind, number);
    let list = match p {
        Provider::GitLab => api.get(&format!("{cpath}?sort=asc&order_by=created_at&per_page=100"))?,
        Provider::Gitea => api.get(&format!("{cpath}?limit=100"))?,
        _ => api.get(&format!("{cpath}?per_page=100"))?,
    };
    for c in list.as_array().into_iter().flatten() {
        // GitLab mixes system notes ("changed the description") into the list.
        if p == Provider::GitLab && b(c, "system") {
            continue;
        }
        comments.push(comment(p, c));
    }

    let (mut mergeable, mut additions, mut deletions, mut changed_files, mut commits) = (None, None, None, None, None);
    if kind == Kind::Pull {
        match p {
            Provider::GitLab => {
                mergeable = match s(&v, "detailed_merge_status").as_str() {
                    "mergeable" => Some(true),
                    "checking" | "unchecked" | "preparing" | "" => match s(&v, "merge_status").as_str() {
                        "can_be_merged" => Some(true),
                        "cannot_be_merged" => Some(false),
                        _ => None,
                    },
                    _ => Some(false),
                };
                changed_files = u(&v, "changes_count");
            }
            _ => {
                mergeable = v.get("mergeable").and_then(|m| m.as_bool());
                additions = u(&v, "additions");
                deletions = u(&v, "deletions");
                changed_files = u(&v, "changed_files");
                commits = u(&v, "commits");
            }
        }
    }
    Ok(Detail { item: it, body, comments, mergeable, additions, deletions, changed_files, commits })
}

/// Adds a comment to the conversation.
pub fn add_comment(account: &Account, repo: &str, kind: Kind, number: u64, body: &str) -> Result<Comment> {
    let api = api(account)?;
    let v = api.send("POST", &comments_path(account.provider, repo, kind, number), json!({ "body": body }))?;
    Ok(comment(account.provider, &v))
}

/// Changes title, description and/or state.
pub fn update(account: &Account, repo: &str, kind: Kind, number: u64, patch: &Patch) -> Result<Item> {
    let api = api(account)?;
    let p = account.provider;
    let mut body = serde_json::Map::new();
    if let Some(t) = &patch.title {
        let t = t.trim();
        if t.is_empty() {
            return Err(Error::Verify("the title cannot be empty".into()));
        }
        body.insert("title".into(), json!(t));
    }
    if let Some(d) = &patch.body {
        body.insert(if p == Provider::GitLab { "description" } else { "body" }.into(), json!(d));
    }
    if let Some(st) = &patch.state {
        let open = st == "open";
        match p {
            Provider::GitLab => body.insert("state_event".into(), json!(if open { "reopen" } else { "close" })),
            _ => body.insert("state".into(), json!(if open { "open" } else { "closed" })),
        };
    }
    let method = if p == Provider::GitLab { "PUT" } else { "PATCH" };
    let v = api.send(method, &item_path(p, repo, kind, number), Value::Object(body))?;
    Ok(item(p, kind, &v))
}

/// Opens a new issue or pull request.
pub fn create(account: &Account, repo: &str, kind: Kind, new: &NewItem) -> Result<Item> {
    let api = api(account)?;
    let p = account.provider;
    let title = new.title.trim();
    if title.is_empty() {
        return Err(Error::Verify("the title cannot be empty".into()));
    }
    let r = root(p, repo);
    let v = match kind {
        Kind::Issue => {
            let field = if p == Provider::GitLab { "description" } else { "body" };
            api.send("POST", &format!("{r}/issues"), json!({ "title": title, field: new.body }))?
        }
        Kind::Pull => {
            let head = new.head.as_deref().filter(|h| !h.is_empty()).ok_or_else(|| Error::Verify("choose a source branch".into()))?;
            let base = new.base.as_deref().filter(|h| !h.is_empty()).ok_or_else(|| Error::Verify("choose a target branch".into()))?;
            if head == base {
                return Err(Error::Verify("source and target branch are the same".into()));
            }
            match p {
                Provider::GitLab => {
                    let title = if new.draft { format!("Draft: {title}") } else { title.to_string() };
                    api.send(
                        "POST",
                        &format!("{r}/merge_requests"),
                        json!({ "title": title, "description": new.body, "source_branch": head, "target_branch": base }),
                    )?
                }
                Provider::Gitea => {
                    let title = if new.draft { format!("WIP: {title}") } else { title.to_string() };
                    api.send("POST", &format!("{r}/pulls"), json!({ "title": title, "body": new.body, "head": head, "base": base }))?
                }
                _ => api.send(
                    "POST",
                    &format!("{r}/pulls"),
                    json!({ "title": title, "body": new.body, "head": head, "base": base, "draft": new.draft }),
                )?,
            }
        }
    };
    Ok(item(p, kind, &v))
}

/// Merges a pull request on the host.
pub fn merge(account: &Account, repo: &str, number: u64, method: MergeMethod, delete_branch: bool) -> Result<()> {
    let api = api(account)?;
    let p = account.provider;
    let path = item_path(p, repo, Kind::Pull, number);
    match p {
        Provider::GitLab => {
            if method == MergeMethod::Rebase {
                return Err(Error::Verify("GitLab cannot rebase-merge through the API; use merge or squash".into()));
            }
            api.send(
                "PUT",
                &format!("{path}/merge"),
                json!({ "squash": method == MergeMethod::Squash, "should_remove_source_branch": delete_branch }),
            )?;
        }
        Provider::Gitea => {
            let how = match method {
                MergeMethod::Merge => "merge",
                MergeMethod::Squash => "squash",
                MergeMethod::Rebase => "rebase",
            };
            api.send("POST", &format!("{path}/merge"), json!({ "Do": how, "delete_branch_after_merge": delete_branch }))?;
        }
        _ => {
            let how = match method {
                MergeMethod::Merge => "merge",
                MergeMethod::Squash => "squash",
                MergeMethod::Rebase => "rebase",
            };
            let v = api.send("PUT", &format!("{path}/merge"), json!({ "merge_method": how }))?;
            if v.get("merged").and_then(|m| m.as_bool()) == Some(false) {
                return Err(Error::Verify(s(&v, "message")));
            }
            if delete_branch {
                // Best effort: the merge itself succeeded.
                let pr = api.get(&path)?;
                let same_repo = pr.get("head").and_then(|h| h.get("repo")).and_then(|r| u(r, "id"))
                    == pr.get("base").and_then(|h| h.get("repo")).and_then(|r| u(r, "id"));
                let head = pr.get("head").map(|h| s(h, "ref")).unwrap_or_default();
                if same_repo && !head.is_empty() {
                    let _ = api.delete(&format!("{}/git/refs/heads/{}", root(p, repo), head));
                }
            }
        }
    }
    Ok(())
}

/// Labels defined in the repository.
pub fn repo_labels(account: &Account, repo: &str) -> Result<Vec<Label>> {
    let api = api(account)?;
    let r = root(account.provider, repo);
    let v = match account.provider {
        Provider::Gitea => api.get(&format!("{r}/labels?limit=100"))?,
        _ => api.get(&format!("{r}/labels?per_page=100"))?,
    };
    Ok(labels(Some(&v)))
}

/// Replaces the labels of an issue or pull request.
pub fn set_labels(account: &Account, repo: &str, kind: Kind, number: u64, names: &[String]) -> Result<()> {
    let api = api(account)?;
    let p = account.provider;
    match p {
        Provider::GitLab => {
            api.send("PUT", &item_path(p, repo, kind, number), json!({ "labels": names.join(",") }))?;
        }
        Provider::Gitea => {
            // Gitea wants label ids.
            let all = api.get(&format!("{}/labels?limit=100", root(p, repo)))?;
            let ids: Vec<u64> = all
                .as_array()
                .into_iter()
                .flatten()
                .filter(|l| names.iter().any(|n| *n == s(l, "name")))
                .filter_map(|l| u(l, "id"))
                .collect();
            api.send("PUT", &format!("{}/issues/{number}/labels", root(p, repo)), json!({ "labels": ids }))?;
        }
        _ => {
            api.send("PUT", &format!("{}/issues/{number}/labels", root(p, repo)), json!({ "labels": names }))?;
        }
    }
    Ok(())
}

/// The repository's default branch (target for new pull requests).
pub fn default_branch(account: &Account, repo: &str) -> Result<Option<String>> {
    let api = api(account)?;
    let v = api.get(&root(account.provider, repo))?;
    Ok(opt(&v, "default_branch"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_encoding() {
        assert_eq!(q("a b/c:d"), "a%20b%2Fc%3Ad");
        assert_eq!(q("ü"), "%C3%BC");
    }

    #[test]
    fn github_pull_state() {
        let v = json!({
            "number": 7, "title": "x", "state": "closed", "merged_at": "2026-01-01T00:00:00Z",
            "user": {"login": "a"}, "head": {"ref": "f", "repo": {"id": 1}}, "base": {"ref": "main", "repo": {"id": 1}},
            "labels": [{"name": "bug", "color": "ff0000"}]
        });
        let it = item(Provider::GitHub, Kind::Pull, &v);
        assert_eq!(it.state, "merged");
        assert_eq!(it.head.as_deref(), Some("f"));
        assert!(!it.from_fork);
        assert_eq!(it.labels[0].color.as_deref(), Some("#ff0000"));
    }

    #[test]
    fn gitlab_states() {
        let v = json!({"iid": 3, "title": "x", "state": "opened", "labels": ["a"], "author": {"username": "u"}});
        let it = item(Provider::GitLab, Kind::Issue, &v);
        assert_eq!((it.number, it.state.as_str()), (3, "open"));
        assert_eq!(it.author.unwrap().login, "u");
        assert_eq!(it.labels[0].name, "a");
    }
}
