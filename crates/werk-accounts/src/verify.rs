//! Checks a token against the provider's API and reads the account's identity.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::model::Provider;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VerifiedIdentity {
    pub username: String,
    pub name: Option<String>,
    pub email: Option<String>,
}

/// Calls the provider's "current user" endpoint with `token`.
/// For Bitbucket, `username` is required (app passwords use basic auth).
pub fn verify_token(provider: Provider, host: &str, username: &str, token: &str) -> Result<VerifiedIdentity> {
    let host = host.trim().trim_end_matches('/');
    let token = token.trim();
    if token.is_empty() {
        return Err(Error::Verify("no token given".into()));
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .user_agent("Werk")
        .build()
        .into();

    match provider {
        Provider::GitHub => {
            #[derive(Deserialize)]
            struct User {
                id: u64,
                login: String,
                name: Option<String>,
                email: Option<String>,
            }
            let api = if host == "github.com" {
                "https://api.github.com".to_string()
            } else {
                format!("https://{host}/api/v3") // GitHub Enterprise Server
            };
            let u: User = get_json(&agent, &format!("{api}/user"), ("Authorization", &format!("Bearer {token}")))?;
            // Fall back to the private no-reply address GitHub uses for web commits.
            let email = u.email.or_else(|| Some(format!("{}+{}@users.noreply.github.com", u.id, u.login)));
            Ok(VerifiedIdentity { username: u.login, name: u.name, email })
        }
        Provider::GitLab => {
            #[derive(Deserialize)]
            struct User {
                username: String,
                name: Option<String>,
                commit_email: Option<String>,
                public_email: Option<String>,
                email: Option<String>,
            }
            let u: User = get_json(&agent, &format!("https://{host}/api/v4/user"), ("PRIVATE-TOKEN", token))?;
            let email = [u.commit_email, u.email, u.public_email]
                .into_iter()
                .flatten()
                .find(|e| !e.is_empty());
            Ok(VerifiedIdentity { username: u.username, name: u.name, email })
        }
        Provider::Gitea => {
            #[derive(Deserialize)]
            struct User {
                login: String,
                full_name: Option<String>,
                email: Option<String>,
            }
            let u: User = get_json(&agent, &format!("https://{host}/api/v1/user"), ("Authorization", &format!("token {token}")))?;
            Ok(VerifiedIdentity {
                username: u.login,
                name: u.full_name.filter(|n| !n.is_empty()),
                email: u.email,
            })
        }
        Provider::Bitbucket => {
            #[derive(Deserialize)]
            struct User {
                username: String,
                display_name: Option<String>,
            }
            if username.trim().is_empty() {
                return Err(Error::Verify("Bitbucket needs your username together with an app password".into()));
            }
            let basic = base64(&format!("{}:{token}", username.trim()));
            let u: User = get_json(&agent, "https://api.bitbucket.org/2.0/user", ("Authorization", &format!("Basic {basic}")))?;
            Ok(VerifiedIdentity { username: u.username, name: u.display_name, email: None })
        }
        Provider::Generic => Err(Error::Verify(
            "token check is not available for generic servers; it will be used on the next fetch/push".into(),
        )),
    }
}

fn get_json<T: for<'de> Deserialize<'de>>(agent: &ureq::Agent, url: &str, auth: (&str, &str)) -> Result<T> {
    let mut resp = agent.get(url).header(auth.0, auth.1).call().map_err(|e| match e {
        ureq::Error::StatusCode(401) => Error::Verify("token was rejected (401) – check that it is valid and not expired".into()),
        ureq::Error::StatusCode(403) => Error::Verify("access denied (403) – the token may lack the required scopes".into()),
        ureq::Error::StatusCode(404) => Error::Verify(format!("API not found at {url} – check the host")),
        other => Error::Verify(format!("could not reach {url}: {other}")),
    })?;
    resp.body_mut()
        .read_json()
        .map_err(|e| Error::Verify(format!("unexpected response from {url}: {e}")))
}

pub(crate) fn base64(input: &str) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.as_bytes().chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (b[0] as u32) << 16 | (b[1] as u32) << 8 | b[2] as u32;
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_matches_reference() {
        assert_eq!(super::base64("user:pass"), "dXNlcjpwYXNz");
        assert_eq!(super::base64("ab"), "YWI=");
        assert_eq!(super::base64("a"), "YQ==");
    }
}
