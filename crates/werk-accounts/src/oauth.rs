//! Browser sign-in via the OAuth 2.0 Device Authorization Grant (RFC 8628).
//!
//! Flow: [`github_device_start`] returns a short user code; the user enters it
//! on github.com; meanwhile the app calls [`github_device_poll`] every
//! `interval` seconds until it yields a token. No client secret is involved,
//! so the OAuth App's client id can safely ship inside the app.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

/// Scopes needed to push/pull and create private repos, invite collaborators,
/// list the user's organisations and read the profile + email.
const GITHUB_SCOPES: &str = "repo read:org read:user user:email";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DeviceCode {
    /// Opaque code the app polls with (not shown to the user).
    pub device_code: String,
    /// Short code the user types on the website, e.g. `WDJB-MJHT`.
    pub user_code: String,
    pub verification_uri: String,
    /// Minimum seconds between polls.
    pub interval: u64,
    pub expires_in: u64,
}

#[derive(Debug, Clone)]
pub enum PollResult {
    /// User has not confirmed yet; poll again after `interval`.
    Pending,
    /// Polling too fast; increase the interval by 5 seconds.
    SlowDown,
    Token(String),
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(20)))
        .user_agent("werk")
        // GitHub answers OAuth errors with 4xx + JSON body; we want to read it.
        .http_status_as_error(false)
        .build()
        .into()
}

/// github.com or a GitHub Enterprise Server host.
fn github_base(host: &str) -> String {
    let host = host.trim().trim_end_matches('/');
    let host = if host.is_empty() { "github.com" } else { host };
    format!("https://{host}")
}

pub fn github_device_start(host: &str, client_id: &str) -> Result<DeviceCode> {
    #[derive(Deserialize)]
    struct Resp {
        device_code: Option<String>,
        user_code: Option<String>,
        verification_uri: Option<String>,
        interval: Option<u64>,
        expires_in: Option<u64>,
        error: Option<String>,
        error_description: Option<String>,
    }
    let url = format!("{}/login/device/code", github_base(host));
    let mut resp = agent()
        .post(&url)
        .header("Accept", "application/json")
        .send_form([("client_id", client_id.trim()), ("scope", GITHUB_SCOPES)])
        .map_err(|e| Error::Verify(format!("could not reach {url}: {e}")))?;
    let status = resp.status().as_u16();
    let r: Resp = resp
        .body_mut()
        .read_json()
        .map_err(|_| Error::Verify(format!("unexpected answer from GitHub (HTTP {status}) – is the Client ID correct?")))?;
    if let Some(err) = r.error {
        return Err(Error::Verify(match err.as_str() {
            "device_flow_disabled" => {
                "Device Flow is disabled for this OAuth App – enable it in the app's settings on GitHub".into()
            }
            "incorrect_client_credentials" | "Not Found" => {
                "GitHub does not know this Client ID – check it in the OAuth App's settings".into()
            }
            _ => r.error_description.unwrap_or(err),
        }));
    }
    match (r.device_code, r.user_code, r.verification_uri) {
        (Some(device_code), Some(user_code), Some(verification_uri)) => Ok(DeviceCode {
            device_code,
            user_code,
            verification_uri,
            interval: r.interval.unwrap_or(5),
            expires_in: r.expires_in.unwrap_or(900),
        }),
        _ => Err(Error::Verify(format!("unexpected answer from GitHub (HTTP {status})"))),
    }
}

pub fn github_device_poll(host: &str, client_id: &str, device_code: &str) -> Result<PollResult> {
    #[derive(Deserialize)]
    struct Resp {
        access_token: Option<String>,
        error: Option<String>,
        error_description: Option<String>,
    }
    let url = format!("{}/login/oauth/access_token", github_base(host));
    let mut resp = agent()
        .post(&url)
        .header("Accept", "application/json")
        .send_form([
            ("client_id", client_id.trim()),
            ("device_code", device_code),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
        ])
        .map_err(|e| Error::Verify(format!("could not reach {url}: {e}")))?;
    let r: Resp = resp
        .body_mut()
        .read_json()
        .map_err(|e| Error::Verify(format!("unexpected answer from GitHub: {e}")))?;
    if let Some(token) = r.access_token.filter(|t| !t.is_empty()) {
        return Ok(PollResult::Token(token));
    }
    match r.error.as_deref() {
        Some("authorization_pending") | None => Ok(PollResult::Pending),
        Some("slow_down") => Ok(PollResult::SlowDown),
        Some("expired_token") => Err(Error::Verify("the code expired – please start the sign-in again".into())),
        Some("access_denied") => Err(Error::Verify("sign-in was cancelled on GitHub".into())),
        Some(other) => Err(Error::Verify(r.error_description.unwrap_or_else(|| other.to_string()))),
    }
}
