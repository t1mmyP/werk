#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("could not read or write settings: {0}")]
    Io(#[from] std::io::Error),
    #[error("settings file is corrupt: {0}")]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Project(#[from] werk_project::Error),
    #[error("{0}")]
    Invalid(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
