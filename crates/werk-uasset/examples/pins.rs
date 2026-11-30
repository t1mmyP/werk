//! Debugging aid: `pins <file>` prints the pins of every graph node;
//! `pins --stats <dir>...` counts nodes whose pins could (not) be read, per version.
use std::collections::BTreeMap;
use std::path::Path;
fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() { walk(&p, out) } else if matches!(p.extension().and_then(|x| x.to_str()), Some("uasset" | "umap")) { out.push(p) }
    }
}
fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args[0] == "--stats" {
        let mut files = Vec::new();
        for d in &args[1..] { walk(Path::new(d), &mut files) }
        let mut stats: BTreeMap<(i32, i32), (usize, usize)> = BTreeMap::new();
        let mut bad: BTreeMap<String, (usize, String)> = BTreeMap::new();
        for f in &files {
            let Ok((u4, u5, nodes)) = werk_uasset::debug_pins(&std::fs::read(f).unwrap()) else { continue };
            for (path, class, pins) in nodes {
                let e = stats.entry((u4, u5)).or_default();
                e.0 += 1;
                if pins.is_none() {
                    e.1 += 1;
                    let b = bad.entry(class).or_insert((0, format!("{} :: {path}", f.display())));
                    b.0 += 1;
                }
            }
        }
        for ((u4, u5), (n, b)) in stats { println!("{u4} {u5:5}  nodes {n:7}  unreadable {b:6}") }
        let mut v: Vec<_> = bad.into_iter().collect();
        v.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
        for (c, (n, ex)) in v.into_iter().take(15) { println!("{n:6} {c}  e.g. {ex}") }
        return;
    }
    let (_, _, nodes) = werk_uasset::debug_pins(&std::fs::read(&args[0]).unwrap()).unwrap();
    for (path, class, pins) in nodes {
        println!("== {path} ({class})");
        match pins {
            Some(ps) => ps.iter().for_each(|p| println!("   {p}")),
            None => println!("   <pins unreadable>"),
        }
    }
}
