//! Debugging aid: histogram of property read errors over all packages below a folder.
use std::collections::BTreeMap;
use std::path::Path;

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { walk(&p, out) } else if matches!(p.extension().and_then(|x| x.to_str()), Some("uasset" | "umap")) { out.push(p) }
    }
}

fn main() {
    let mut files = Vec::new();
    for d in std::env::args().skip(1) { walk(Path::new(&d), &mut files) }
    let mut hist: BTreeMap<(String, String), (usize, String)> = BTreeMap::new();
    for f in &files {
        let Ok(errs) = werk_uasset::debug_property_errors(&std::fs::read(f).unwrap()) else { continue };
        for (path, class, err) in errs {
            let e = hist.entry((class, err)).or_insert((0, format!("{} :: {path}", f.display())));
            e.0 += 1;
        }
    }
    let mut v: Vec<_> = hist.into_iter().collect();
    v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    for ((class, err), (n, ex)) in v.iter().take(40) { println!("{n:6} {class:40} {err}\n         e.g. {ex}") }
}
