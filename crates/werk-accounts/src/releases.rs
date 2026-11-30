//! Releases on the hosting provider (GitHub, GitLab, Gitea).
//!
//! GitLab has no drafts or pre-releases and identifies a release by its tag;
//! GitHub and Gitea use a numeric id. [`Release::id`] carries whichever the
//! provider wants back.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::error::{Error, Result};
use crate::hosting::{enc, opt, s, Api};
use crate::model::{Account, Provider};
use crate::tracker::{api, b, root, u, user, User};

const PAGE: usize = 30;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Asset {
    pub name: String,
    pub size: Option<u64>,
    pub downloads: Option<u64>,
    pub url: String,
    /// Generated source archive rather than an uploaded file.
    pub source: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Release {
    pub id: String,
    pub tag: String,
    /// Falls back to the tag when the release has no title.
    pub name: String,
    pub body: String,
    pub draft: bool,
    pub prerelease: bool,
    /// The newest published, non-pre-release release.
    pub latest: bool,
    pub created_at: String,
    pub published_at: Option<String>,
    pub author: Option<User>,
    pub web_url: Option<String>,
    /// Branch or commit the tag was created from (when the host reports it).
    pub target: Option<String>,
    pub assets: Vec<Asset>,
}

/// A new release, or the new state of an existing one.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ReleaseInput {
    pub tag: String,
    /// Branch or commit to create the tag from if it does not exist yet.
    pub target: Option<String>,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub body: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GeneratedNotes {
    pub name: String,
    pub body: String,
}

/// Whether the provider can draft releases and mark pre-releases.
pub fn supports_drafts(provider: Provider) -> bool {
    provider != Provider::GitLab
}

/// Whether the host can write release notes from the merged pull requests.
pub fn can_generate_notes(provider: Provider) -> bool {
    provider == Provider::GitHub
}

fn parse(provider: Provider, host_web: Option<&str>, v: &Value) -> Release {
    let tag = s(v, "tag_name");
    match provider {
        Provider::GitLab => {
            let mut assets = Vec::new();
            let a = v.get("assets").cloned().unwrap_or(Value::Null);
            for l in a.get("links").and_then(|x| x.as_array()).into_iter().flatten() {
                let url = [s(l, "direct_asset_url"), s(l, "url")].into_iter().find(|x| !x.is_empty()).unwrap_or_default();
                assets.push(Asset { name: s(l, "name"), size: None, downloads: None, url, source: false });
            }
            for src in a.get("sources").and_then(|x| x.as_array()).into_iter().flatten() {
                let format = s(src, "format");
                if format == "zip" || format == "tar.gz" {
                    assets.push(Asset {
                        name: format!("Source code ({format})"),
                        size: None,
                        downloads: None,
                        url: s(src, "url"),
                        source: true,
                    });
                }
            }
            let name = s(v, "name");
            Release {
                id: tag.clone(),
                name: if name.is_empty() { tag.clone() } else { name },
                tag,
                body: s(v, "description"),
                draft: false,
                prerelease: b(v, "upcoming_release"),
                latest: false,
                created_at: s(v, "created_at"),
                published_at: opt(v, "released_at"),
                author: v.get("author").and_then(|a| user(provider, a)),
                web_url: v.get("_links").and_then(|l| opt(l, "self")),
                target: v.get("commit").and_then(|c| opt(c, "short_id")),
                assets,
            }
        }
        _ => {
            let mut assets: Vec<Asset> = v
                .get("assets")
                .and_then(|x| x.as_array())
                .into_iter()
                .flatten()
                .map(|a| Asset {
                    name: s(a, "name"),
                    size: u(a, "size"),
                    downloads: u(a, "download_count"),
                    url: s(a, "browser_download_url"),
                    source: false,
                })
                .collect();
            // The API's zipball/tarball URLs need a token; the web archive links work in a browser.
            let draft = b(v, "draft");
            if !draft && !tag.is_empty() {
                let web = host_web.map(|w| w.trim_end_matches('/').to_string());
                let (zip, tgz) = match (provider, web) {
                    (Provider::GitHub, Some(w)) => (
                        format!("{w}/archive/refs/tags/{tag}.zip"),
                        format!("{w}/archive/refs/tags/{tag}.tar.gz"),
                    ),
                    _ => (s(v, "zipball_url"), s(v, "tarball_url")),
                };
                for (fmt, url) in [("zip", zip), ("tar.gz", tgz)] {
                    if !url.is_empty() {
                        assets.push(Asset { name: format!("Source code ({fmt})"), size: None, downloads: None, url, source: true });
                    }
                }
            }
            let name = s(v, "name");
            Release {
                id: v.get("id").map(|x| x.to_string()).unwrap_or_default(),
                name: if name.is_empty() { tag.clone() } else { name },
                tag,
                body: s(v, "body"),
                draft,
                prerelease: b(v, "prerelease"),
                latest: false,
                created_at: s(v, "created_at"),
                published_at: opt(v, "published_at"),
                author: v.get("author").and_then(|a| user(provider, a)),
                web_url: opt(v, "html_url"),
                target: opt(v, "target_commitish"),
                assets,
            }
        }
    }
}

fn web_base(account: &Account, repo: &str) -> Option<String> {
    let host = account.host.trim().trim_end_matches('/');
    (!host.is_empty()).then(|| format!("https://{host}/{repo}"))
}

fn release_path(provider: Provider, repo: &str, id: &str) -> String {
    match provider {
        Provider::GitLab => format!("{}/releases/{}", root(provider, repo), enc(id)),
        _ => format!("{}/releases/{id}", root(provider, repo)),
    }
}

fn one(api: &Api, account: &Account, repo: &str, path: &str) -> Result<Release> {
    let v = api.get(path)?;
    Ok(parse(account.provider, web_base(account, repo).as_deref(), &v))
}

/// Releases of `repo`, newest first.
pub fn list(account: &Account, repo: &str) -> Result<Vec<Release>> {
    let api = api(account)?;
    let p = account.provider;
    let r = root(p, repo);
    let v = match p {
        Provider::Gitea => api.get(&format!("{r}/releases?limit={PAGE}"))?,
        Provider::GitLab => api.get(&format!("{r}/releases?per_page={PAGE}&order_by=released_at&sort=desc"))?,
        _ => api.get(&format!("{r}/releases?per_page={PAGE}"))?,
    };
    let web = web_base(account, repo);
    let mut out: Vec<Release> =
        v.as_array().into_iter().flatten().map(|x| parse(p, web.as_deref(), x)).collect();
    if let Some(latest) = out.iter_mut().find(|r| !r.draft && !r.prerelease) {
        latest.latest = true;
    }
    Ok(out)
}

/// Creates a release; the tag is created from `target` if it does not exist.
pub fn create(account: &Account, repo: &str, input: &ReleaseInput) -> Result<Release> {
    let api = api(account)?;
    let p = account.provider;
    let tag = input.tag.trim();
    if tag.is_empty() {
        return Err(Error::Verify("choose a tag for the release".into()));
    }
    let target = input.target.as_deref().map(str::trim).filter(|t| !t.is_empty());
    let r = root(p, repo);
    let v = match p {
        Provider::GitLab => {
            let mut body = json!({ "tag_name": tag, "name": input.name, "description": input.body });
            if let Some(t) = target {
                body["ref"] = json!(t);
            }
            api.send("POST", &format!("{r}/releases"), body)?
        }
        _ => {
            let mut body = json!({
                "tag_name": tag, "name": input.name, "body": input.body,
                "draft": input.draft, "prerelease": input.prerelease,
            });
            if let Some(t) = target {
                body["target_commitish"] = json!(t);
            }
            api.send("POST", &format!("{r}/releases"), body)?
        }
    };
    Ok(parse(p, web_base(account, repo).as_deref(), &v))
}

/// Changes title, notes, tag (GitHub/Gitea) and draft/pre-release state.
pub fn update(account: &Account, repo: &str, id: &str, input: &ReleaseInput) -> Result<Release> {
    let api = api(account)?;
    let p = account.provider;
    let path = release_path(p, repo, id);
    match p {
        Provider::GitLab => {
            api.send("PUT", &path, json!({ "name": input.name, "description": input.body }))?;
            one(&api, account, repo, &path)
        }
        _ => {
            let mut body = json!({
                "name": input.name, "body": input.body,
                "draft": input.draft, "prerelease": input.prerelease,
            });
            if !input.tag.trim().is_empty() {
                body["tag_name"] = json!(input.tag.trim());
            }
            if let Some(t) = input.target.as_deref().map(str::trim).filter(|t| !t.is_empty()) {
                body["target_commitish"] = json!(t);
            }
            let v = api.send("PATCH", &path, body)?;
            Ok(parse(p, web_base(account, repo).as_deref(), &v))
        }
    }
}

/// Deletes the release. The git tag stays.
pub fn delete(account: &Account, repo: &str, id: &str) -> Result<()> {
    let api = api(account)?;
    api.delete(&release_path(account.provider, repo, id))?;
    Ok(())
}

/// GitHub's generated release notes (merged pull requests and contributors
/// since `previous`, or since the last release).
pub fn generate_notes(
    account: &Account,
    repo: &str,
    tag: &str,
    target: Option<&str>,
    previous: Option<&str>,
) -> Result<GeneratedNotes> {
    if !can_generate_notes(account.provider) {
        return Err(Error::Verify(format!("{} cannot generate release notes", account.provider.label())));
    }
    let api = api(account)?;
    let mut body = json!({ "tag_name": tag.trim() });
    if let Some(t) = target.filter(|t| !t.trim().is_empty()) {
        body["target_commitish"] = json!(t.trim());
    }
    if let Some(p) = previous.filter(|t| !t.trim().is_empty()) {
        body["previous_tag_name"] = json!(p.trim());
    }
    let v = api.send("POST", &format!("{}/releases/generate-notes", root(account.provider, repo)), body)?;
    Ok(GeneratedNotes { name: s(&v, "name"), body: s(&v, "body") })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn github_release() {
        let v = json!({
            "id": 42, "tag_name": "v1.0", "name": "", "body": "notes", "draft": false, "prerelease": false,
            "created_at": "2026-01-01T00:00:00Z", "published_at": "2026-01-01T00:00:00Z",
            "author": {"login": "a"}, "html_url": "https://github.com/o/r/releases/tag/v1.0",
            "assets": [{"name": "app.zip", "size": 10, "download_count": 3, "browser_download_url": "https://x/app.zip"}]
        });
        let r = parse(Provider::GitHub, Some("https://github.com/o/r"), &v);
        assert_eq!((r.id.as_str(), r.name.as_str()), ("42", "v1.0"));
        assert_eq!(r.assets.len(), 3);
        assert_eq!(r.assets[1].url, "https://github.com/o/r/archive/refs/tags/v1.0.zip");
    }

    #[test]
    fn gitlab_release() {
        let v = json!({
            "tag_name": "v2", "name": "Two", "description": "d", "upcoming_release": true,
            "author": {"username": "u"}, "_links": {"self": "https://gitlab.com/o/r/-/releases/v2"},
            "assets": {"links": [{"name": "bin", "url": "https://x/bin"}], "sources": [{"format": "zip", "url": "https://x/s.zip"}, {"format": "tar.bz2", "url": "y"}]}
        });
        let r = parse(Provider::GitLab, None, &v);
        assert_eq!(r.id, "v2");
        assert!(r.prerelease);
        assert_eq!(r.assets.len(), 2);
    }
}
