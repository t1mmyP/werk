#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("keychain error: {0}")]
    Keychain(#[from] keyring::Error),
    #[error("could not read or write settings: {0}")]
    Io(#[from] std::io::Error),
    #[error("settings file is corrupt: {0}")]
    Json(#[from] serde_json::Error),
    #[error("account not found: {0}")]
    AccountNotFound(String),
    #[error("{0}")]
    Verify(String),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
