use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Provider {
    GitHub,
    GitLab,
    Gitea,
    Bitbucket,
    /// Any other git server (self-hosted, Azure DevOps, ...).
    Generic,
}

impl Provider {
    pub fn default_host(self) -> &'static str {
        match self {
            Provider::GitHub => "github.com",
            Provider::GitLab => "gitlab.com",
            Provider::Bitbucket => "bitbucket.org",
            Provider::Gitea | Provider::Generic => "",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Provider::GitHub => "GitHub",
            Provider::GitLab => "GitLab",
            Provider::Gitea => "Gitea",
            Provider::Bitbucket => "Bitbucket",
            Provider::Generic => "Git",
        }
    }

    /// Username git should send together with a token if none is configured.
    pub fn token_username(self) -> &'static str {
        match self {
            Provider::GitHub => "x-access-token",
            Provider::GitLab => "oauth2",
            Provider::Bitbucket => "x-token-auth",
            Provider::Gitea | Provider::Generic => "git",
        }
    }
}

/// A git hosting account. Secrets are *not* part of this struct; see [`crate::secrets`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Account {
    pub id: String,
    /// User-facing name, e.g. "GitHub privat" or "GitLab Firma".
    pub label: String,
    pub provider: Provider,
    /// Host name, optionally with port, e.g. `github.com` or `gitlab.firma.de`.
    pub host: String,
    /// Login name on the host.
    pub username: String,
    /// Commit identity used for projects assigned to this account.
    #[serde(default)]
    pub author_name: String,
    #[serde(default)]
    pub author_email: String,
    /// Private key for SSH remotes; `None` uses the system's SSH configuration.
    #[serde(default)]
    pub ssh_key_path: Option<String>,
    /// Filled in when listing accounts; not persisted.
    #[serde(default, skip_deserializing)]
    pub has_token: bool,
}

/// Settings werk. keeps for a single repository.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectSettings {
    /// Account used for fetch/pull/push and as commit identity. `None` = system git defaults.
    #[serde(default)]
    pub account_id: Option<String>,
    /// Overrides the account's commit identity for this project only.
    #[serde(default)]
    pub author_name: Option<String>,
    #[serde(default)]
    pub author_email: Option<String>,
    /// Optional display name for the project (defaults to the folder name).
    #[serde(default)]
    pub display_name: Option<String>,
    /// Editor id ("vscode", "rider", …) for "Open in text editor".
    /// `None` = the default from Settings > General.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub editor: Option<String>,
    /// The user deliberately chose system git defaults (no account), so werk.
    /// must not assign one automatically when the project is opened.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub system_defaults: bool,
    /// Pinned to the top of the start screen.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub favorite: bool,
    /// Shown in the "Archived" section of the start screen, below active projects.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub archived: bool,
}

/// Global werk. settings that are not tied to an account or project.
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct AppSettings {
    /// Client id of the GitHub OAuth App used for "Sign in with browser".
    /// Falls back to the id baked in at build time (`WERK_GITHUB_CLIENT_ID`).
    #[serde(default)]
    pub github_client_id: Option<String>,
}

impl AppSettings {
    pub fn effective_github_client_id(&self) -> Option<String> {
        self.github_client_id
            .clone()
            .filter(|s| !s.trim().is_empty())
            .or_else(|| option_env!("WERK_GITHUB_CLIENT_ID").map(String::from))
    }
}
