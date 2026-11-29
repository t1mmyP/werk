//! Access tokens in the operating system's keychain.

use crate::error::Result;

const SERVICE: &str = "dev.werk.app";
/// Keychain service used before the rename from "Strata" to "werk.".
const LEGACY_SERVICE: &str = "dev.strata.app";

fn entry_in(service: &str, account_id: &str) -> Result<keyring::Entry> {
    Ok(keyring::Entry::new(service, &format!("account:{account_id}"))?)
}

fn entry(account_id: &str) -> Result<keyring::Entry> {
    entry_in(SERVICE, account_id)
}

pub fn set_token(account_id: &str, token: &str) -> Result<()> {
    entry(account_id)?.set_password(token)?;
    Ok(())
}

pub fn get_token(account_id: &str) -> Result<Option<String>> {
    match entry(account_id)?.get_password() {
        Ok(t) => Ok(Some(t)),
        Err(keyring::Error::NoEntry) => migrate_legacy(account_id),
        Err(e) => Err(e.into()),
    }
}

/// Moves a token stored under the old service name to the current one.
fn migrate_legacy(account_id: &str) -> Result<Option<String>> {
    let legacy = entry_in(LEGACY_SERVICE, account_id)?;
    match legacy.get_password() {
        Ok(t) => {
            set_token(account_id, &t)?;
            let _ = legacy.delete_credential();
            Ok(Some(t))
        }
        Err(keyring::Error::NoEntry) => Ok(None),
        Err(e) => Err(e.into()),
    }
}

pub fn delete_token(account_id: &str) -> Result<()> {
    if let Ok(legacy) = entry_in(LEGACY_SERVICE, account_id) {
        let _ = legacy.delete_credential();
    }
    match entry(account_id)?.delete_credential() {
        Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
        Err(e) => Err(e.into()),
    }
}
