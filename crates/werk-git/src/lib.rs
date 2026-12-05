//! Git core for werk.
//!
//! Design: reads (status, history, branches, diffs) go through libgit2 via `git2`
//! because they are fast and need no output parsing. Everything that writes or
//! talks to the network (commit, stage, fetch, pull, push, ...) goes through the
//! `git` CLI so that hooks, credential helpers, config and Git LFS behave exactly
//! like the user's normal git installation. LFS is essential for Unity/Unreal.

pub mod assets;
mod cli;
mod diff;
mod error;
mod graph;
mod repo;
mod types;

pub use assets::{AssetSyncReport, AssetVersion, MemberSet};
pub use cli::{git_version, GitAuth, GitCli};
pub use error::{Error, Result};
pub use repo::Repo;
pub use types::*;
