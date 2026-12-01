//! Reads TouchDesigner projects (`.toe`) and components (`.tox`).
//!
//! Both are a compressed archive only TouchDesigner's own `toeexpand` tool
//! can unpack. Unpacked, every operator is a handful of small text files
//! (`name.n` for its type, tile and wires, `name.parm` for parameters, …),
//! which [`parse`] turns into a [`Project`] and [`compare`] into a [`ToeDiff`].

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};

mod dat;
mod diff;
mod expand;
mod parse;

pub use diff::{compare, DataChange, DiffLine, LinkDiff, NetworkDiff, NodeDiff, ParamChange, PropChange, Status, ToeDiff};
pub use expand::{expand, toeexpand};
pub use parse::{parse, DataFile, Input, Op, Param, Project, Rect};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("TouchDesigner is not installed — its toeexpand tool is needed to read .toe and .tox files")]
    NoTool,
    #[error("toeexpand could not unpack the file{0}")]
    Expand(String),
    #[error("{0}")]
    Io(#[from] std::io::Error),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Unpacks and reads one version of a `.toe` / `.tox` file. `ext` is the
/// file's extension (`toe` or `tox`), which toeexpand needs.
/// Versions read recently are kept, keyed by content hash: stepping through
/// commits or refreshing the changes list reads the same bytes again.
pub fn read(bytes: &[u8], ext: &str) -> Result<Arc<Project>> {
    type Cache = Vec<(u64, usize, Arc<Project>)>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    const CACHE_SIZE: usize = 8;

    let mut h = DefaultHasher::new();
    bytes.hash(&mut h);
    ext.to_ascii_lowercase().hash(&mut h);
    let key = (h.finish(), bytes.len());
    let cache = CACHE.get_or_init(Default::default);
    if let Some((_, _, p)) = cache.lock().unwrap().iter().find(|(k, len, _)| (*k, *len) == key) {
        return Ok(p.clone());
    }
    let project = Arc::new(parse(&expand(bytes, ext)?));
    let mut c = cache.lock().unwrap();
    c.retain(|(k, len, _)| (*k, *len) != key);
    c.insert(0, (key.0, key.1, project.clone()));
    c.truncate(CACHE_SIZE);
    Ok(project)
}

/// Whether `path` is a file this crate reads.
pub fn is_toe_path(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".toe") || lower.ends_with(".tox")
}

/// Reads a real file with the installed TouchDesigner:
/// `WERK_TOE=D:\path\to\Show.toe cargo test -p werk-toe -- --ignored --nocapture`
#[test]
#[ignore]
fn reads_real_file() {
    let path = std::env::var("WERK_TOE").expect("set WERK_TOE");
    let bytes = std::fs::read(&path).unwrap();
    let ext = path.rsplit('.').next().unwrap();
    let p = read(&bytes, ext).unwrap();
    println!("build {:?}, {} operators", p.build, p.ops.len());
    let d = compare(None, Some(&p));
    let wires: usize = d.networks.iter().map(|n| n.links.len()).sum();
    let external: usize = d.networks.iter().flat_map(|n| &n.links).filter(|l| l.external).count();
    println!("{} networks, {wires} wires ({external} external)", d.networks.len());
    for l in d.networks.iter().flat_map(|n| &n.links).filter(|l| l.external).take(10) {
        println!("  external: {} -> {}", l.from, l.to);
    }
    assert!(!p.ops.is_empty());
}

/// Writes the comparison of two real files as the JSON the app receives:
/// `WERK_TOE_BEFORE=a.toe WERK_TOE_AFTER=b.toe WERK_TOE_OUT=diff.json cargo test -p werk-toe -- --ignored dump`
#[test]
#[ignore]
fn dump_comparison() {
    let read_env = |k: &str| {
        let p = std::env::var(k).expect(k);
        let ext = p.rsplit('.').next().unwrap().to_string();
        read(&std::fs::read(&p).unwrap(), &ext).unwrap()
    };
    let (b, a) = (read_env("WERK_TOE_BEFORE"), read_env("WERK_TOE_AFTER"));
    let d = compare(Some(&b), Some(&a));
    let changed: usize = d.networks.iter().map(|n| n.changes).sum();
    println!("{} networks, {changed} changes", d.networks.len());
    for n in d.networks.iter().filter(|n| n.changes > 0) {
        println!("  /{}: {}", n.path, n.changes);
    }
    std::fs::write(std::env::var("WERK_TOE_OUT").unwrap(), serde_json::to_string(&d).unwrap()).unwrap();
}
