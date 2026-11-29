use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use serde::{de::DeserializeOwned, Serialize};

use crate::error::{Error, Result};
use crate::model::{Account, AppSettings, ProjectSettings, Provider};
use crate::verify::VerifiedIdentity;
use crate::remote::{host_of_url, hosts_match, owner_of_url};
use crate::secrets;

/// File-backed store for accounts and project settings in the app config dir.
#[derive(Debug, Clone)]
pub struct Store {
    dir: PathBuf,
}

impl Store {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    fn read<T: DeserializeOwned + Default>(&self, name: &str) -> Result<T> {
        match std::fs::read(self.dir.join(name)) {
            Ok(bytes) => Ok(serde_json::from_slice(&bytes)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
            Err(e) => Err(e.into()),
        }
    }

    /// Writes via a temp file + rename so a crash never leaves a half-written file.
    fn write<T: Serialize>(&self, name: &str, value: &T) -> Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let tmp = self.dir.join(format!("{name}.tmp"));
        std::fs::write(&tmp, serde_json::to_vec_pretty(value)?)?;
        std::fs::rename(&tmp, self.dir.join(name))?;
        Ok(())
    }

    // ---- accounts -----------------------------------------------------------

    /// All accounts, with `has_token` filled in from the keychain.
    pub fn accounts(&self) -> Result<Vec<Account>> {
        let mut accounts: Vec<Account> = self.read("accounts.json")?;
        for a in &mut accounts {
            a.has_token = secrets::get_token(&a.id).map(|t| t.is_some()).unwrap_or(false);
        }
        Ok(accounts)
    }

    pub fn account(&self, id: &str) -> Result<Account> {
        self.accounts()?
            .into_iter()
            .find(|a| a.id == id)
            .ok_or_else(|| Error::AccountNotFound(id.to_string()))
    }

    /// Creates (empty `id`) or updates an account. `token`: `Some("")` removes
    /// the stored token, `Some(t)` replaces it, `None` keeps it unchanged.
    pub fn save_account(&self, mut account: Account, token: Option<&str>) -> Result<Account> {
        account.label = account.label.trim().to_string();
        account.host = account.host.trim().trim_end_matches('/').to_ascii_lowercase();
        account.username = account.username.trim().to_string();
        for prefix in ["https://", "http://"] {
            if let Some(h) = account.host.strip_prefix(prefix) {
                account.host = h.to_string();
            }
        }
        if account.host.is_empty() {
            return Err(Error::Invalid("host must not be empty".into()));
        }
        if account.label.is_empty() {
            account.label = if account.host == account.provider.default_host() {
                format!("{} {}", account.provider.label(), account.username)
            } else {
                format!("{} @ {}", account.username, account.host)
            };
        }
        if account.ssh_key_path.as_deref().is_some_and(|p| p.trim().is_empty()) {
            account.ssh_key_path = None;
        }

        let mut accounts: Vec<Account> = self.read("accounts.json")?;
        if account.id.is_empty() {
            account.id = uuid::Uuid::new_v4().to_string();
            accounts.push(account.clone());
        } else {
            let slot = accounts
                .iter_mut()
                .find(|a| a.id == account.id)
                .ok_or_else(|| Error::AccountNotFound(account.id.clone()))?;
            *slot = account.clone();
        }
        match token {
            Some("") => secrets::delete_token(&account.id)?,
            Some(t) => secrets::set_token(&account.id, t.trim())?,
            None => {}
        }
        self.write("accounts.json", &accounts)?;
        self.account(&account.id)
    }

    /// Deletes an account, its token, and unassigns it from all projects.
    pub fn delete_account(&self, id: &str) -> Result<()> {
        let mut accounts: Vec<Account> = self.read("accounts.json")?;
        accounts.retain(|a| a.id != id);
        self.write("accounts.json", &accounts)?;
        secrets::delete_token(id)?;

        let mut projects: BTreeMap<String, ProjectSettings> = self.read("projects.json")?;
        for p in projects.values_mut() {
            if p.account_id.as_deref() == Some(id) {
                p.account_id = None;
            }
        }
        self.write("projects.json", &projects)
    }

    /// Stores a token obtained by browser sign-in or a pasted token and creates
    /// or updates the matching account. Updates `account_id` if given, else an
    /// existing account with the same provider, host and username, else creates one.
    pub fn upsert_from_token(
        &self,
        provider: Provider,
        host: &str,
        token: &str,
        identity: &VerifiedIdentity,
        account_id: Option<&str>,
    ) -> Result<Account> {
        let host = if host.trim().is_empty() { provider.default_host() } else { host.trim() };
        let existing = self.accounts()?.into_iter().find(|a| match account_id {
            Some(id) => a.id == id,
            None => a.provider == provider && hosts_match(&a.host, host) && a.username == identity.username,
        });
        let account = match existing {
            Some(mut a) => {
                a.username = identity.username.clone();
                if a.author_name.is_empty() {
                    a.author_name = identity.name.clone().unwrap_or_default();
                }
                if a.author_email.is_empty() {
                    a.author_email = identity.email.clone().unwrap_or_default();
                }
                a
            }
            None => Account {
                id: String::new(),
                label: String::new(),
                provider,
                host: host.to_string(),
                username: identity.username.clone(),
                author_name: identity.name.clone().unwrap_or_else(|| identity.username.clone()),
                author_email: identity.email.clone().unwrap_or_default(),
                ssh_key_path: None,
                has_token: false,
            },
        };
        self.save_account(account, Some(token))
    }

    // ---- app settings -------------------------------------------------------

    pub fn app_settings(&self) -> Result<AppSettings> {
        self.read("settings.json")
    }

    pub fn save_app_settings(&self, settings: &AppSettings) -> Result<()> {
        self.write("settings.json", settings)
    }

    // ---- projects -----------------------------------------------------------

    fn key(repo: &Path) -> String {
        let s = repo.to_string_lossy().replace('\\', "/");
        // Canonicalised Windows paths carry a verbatim prefix (`\\?\D:\...`).
        let s = s.strip_prefix("//?/").unwrap_or(&s);
        let s = s.trim_end_matches('/');
        // Windows paths are case-insensitive.
        if cfg!(windows) { s.to_lowercase() } else { s.to_string() }
    }

    pub fn project(&self, repo: &Path) -> Result<ProjectSettings> {
        let projects: BTreeMap<String, ProjectSettings> = self.read("projects.json")?;
        Ok(projects.get(&Self::key(repo)).cloned().unwrap_or_default())
    }

    pub fn save_project(&self, repo: &Path, settings: &ProjectSettings) -> Result<()> {
        let mut projects: BTreeMap<String, ProjectSettings> = self.read("projects.json")?;
        if settings == &ProjectSettings::default() {
            projects.remove(&Self::key(repo));
        } else {
            projects.insert(Self::key(repo), settings.clone());
        }
        self.write("projects.json", &projects)
    }

    /// Accounts whose host matches any of the given remote URLs.
    pub fn matching_accounts(&self, remote_urls: &[String]) -> Result<Vec<Account>> {
        let hosts: Vec<String> = remote_urls.iter().filter_map(|u| host_of_url(u)).collect();
        Ok(self
            .accounts()?
            .into_iter()
            .filter(|a| hosts.iter().any(|h| hosts_match(&a.host, h)))
            .collect())
    }

    /// Picks the account a repository most likely belongs to, for projects
    /// that have none assigned yet (cloned outside werk., created with `git init`).
    ///
    /// With remotes, only accounts on a remote's host qualify; among those the
    /// first wins of: username = repository owner, author email = `email`, the
    /// default account, the only candidate. Without remotes: author email =
    /// `email`, else `fallback_id` (the default account, for brand-new repos).
    pub fn guess_account(
        &self,
        remote_urls: &[String],
        email: Option<&str>,
        default_id: Option<&str>,
        fallback_id: Option<&str>,
    ) -> Result<Option<Account>> {
        let email_matches = |a: &Account| {
            email.is_some_and(|e| !e.trim().is_empty() && a.author_email.trim().eq_ignore_ascii_case(e.trim()))
        };
        let remote_hosts: Vec<String> = remote_urls.iter().filter_map(|u| host_of_url(u)).collect();
        if remote_hosts.is_empty() {
            let accounts = self.accounts()?;
            let by_email = accounts.iter().find(|a| email_matches(a)).cloned();
            return Ok(by_email.or_else(|| accounts.into_iter().find(|a| Some(a.id.as_str()) == fallback_id)));
        }

        let candidates = self.matching_accounts(remote_urls)?;
        let owners: Vec<String> = remote_urls.iter().filter_map(|u| owner_of_url(u)).collect();
        let pick = candidates
            .iter()
            .find(|a| owners.iter().any(|o| o.eq_ignore_ascii_case(a.username.trim())))
            .or_else(|| candidates.iter().find(|a| email_matches(a)))
            .or_else(|| candidates.iter().find(|a| Some(a.id.as_str()) == default_id))
            .or_else(|| if candidates.len() == 1 { candidates.first() } else { None });
        Ok(pick.cloned())
    }
}
