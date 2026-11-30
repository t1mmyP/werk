//! Git accounts and per-project settings for werk.
//!
//! * Account metadata (provider, host, username, commit identity, SSH key) lives
//!   in `accounts.json` in the app's config directory.
//! * Secrets (personal access tokens) never touch that file: they are stored in
//!   the OS keychain (Windows Credential Manager, macOS Keychain, Linux Secret
//!   Service) keyed by the account id.
//! * Per-project settings live in `projects.json`, keyed by repository path.
//! * When git talks to a remote, [`git_auth`] pins the project's account via a
//!   dedicated credential helper (HTTPS) and/or `GIT_SSH_COMMAND` (SSH), so two
//!   projects on the same host can use different accounts.

mod error;
pub mod helper;
pub mod hosting;
mod model;
pub mod oauth;
pub mod releases;
mod remote;
pub mod secrets;
mod store;
pub mod tracker;
mod verify;

pub use error::{Error, Result};
pub use helper::git_auth;
pub use model::*;
pub use remote::{host_of_url, hosts_match, repo_path_of_url};
pub use store::Store;
pub use verify::{verify_token, VerifiedIdentity};
