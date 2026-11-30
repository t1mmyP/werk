//! Debugging aid: graph statistics over all packages below the given folders.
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
    let (mut assets, mut graphs, mut nodes, mut links, mut dangling, mut unlinked_pins) = (0, 0, 0, 0, 0, 0);
    for f in &files {
        let Ok(info) = werk_uasset::read(&std::fs::read(f).unwrap()) else { continue };
        if info.graphs.is_empty() { continue }
        assets += 1;
        for g in &info.graphs {
            graphs += 1;
            nodes += g.nodes.len();
            links += g.links.len();
            for l in &g.links {
                let from = g.nodes.iter().find(|n| n.id == l.from);
                let to = g.nodes.iter().find(|n| n.id == l.to);
                match (from, to) {
                    (Some(a), Some(b)) => {
                        if !a.outputs.iter().any(|p| p.id == l.from_pin) || !b.inputs.iter().any(|p| p.id == l.to_pin) {
                            unlinked_pins += 1;
                            if unlinked_pins <= 12 {
                                let side = if a.outputs.iter().any(|p| p.id == l.from_pin) { format!("to {}.{} has {:?}", b.class, l.to_pin, b.inputs.iter().map(|p| &p.id).collect::<Vec<_>>()) } else { format!("from {}.{} has {:?}", a.class, l.from_pin, a.outputs.iter().map(|p| &p.id).collect::<Vec<_>>()) };
                                eprintln!("{} [{}]: {side}", f.file_name().unwrap().to_string_lossy(), g.name);
                            }
                        }
                    }
                    _ => dangling += 1,
                }
            }
        }
    }
    println!("{assets} assets with graphs, {graphs} graphs, {nodes} nodes, {links} links, {dangling} links to missing nodes, {unlinked_pins} links to missing pins");
}
