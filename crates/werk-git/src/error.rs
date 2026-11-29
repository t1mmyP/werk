use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("not a git repository: {0}")]
    NotARepository(PathBuf),
    #[error(transparent)]
    Git(#[from] git2::Error),
    #[error("git executable not found; please install git and make sure it is on PATH")]
    GitNotFound,
    #[error("`git {command}` failed: {stderr}")]
    Command { command: String, stderr: String },
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

pub type Result<T, E = Error> = std::result::Result<T, E>;
