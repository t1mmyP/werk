//! `cargo run -p werk-unity --example unity-dump -- <file-or-folder>…`
//! `cargo run -p werk-unity --example unity-dump -- --compare <before> <after> <unity-project>`
//!
//! For a file: its objects and flattened values. For a folder: reads every
//! Unity YAML file below it and reports failures, warnings and timing.

use std::path::Path;
use std::time::Instant;

const EXTS: &[&str] = &[
    "unity", "prefab", "mat", "asset", "controller", "overridecontroller", "anim", "mask", "physicmaterial",
    "playable", "mixer", "lighting", "terrainlayer", "signal", "spriteatlas", "spriteatlasv2", "preset", "meta",
];

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.first().map(String::as_str) == Some("--compare") {
        let [_, before, after, project] = args.as_slice() else { panic!("--compare <before> <after> <unity-project>") };
        let read = |p: &str| werk_unity::read(&std::fs::read(p).expect("read"), p).expect("parse");
        let index = werk_unity::GuidIndex::scan(Path::new(project));
        let d = werk_unity::compare(Some(&read(before)), Some(&read(after)), Some(&index));
        for o in d.objects {
            println!("{:?} {} {:?} #{}", o.status, o.class, o.name, o.id);
            for c in o.changes {
                let tag = if c.noise { " (auto)" } else { "" };
                println!("  {}{tag}: {} -> {}", c.name, c.before.unwrap_or("—".into()), c.after.unwrap_or("—".into()));
            }
        }
        if d.guid_changed {
            println!("GUID changed");
        }
        return;
    }
    for arg in std::env::args().skip(1) {
        let path = Path::new(&arg);
        if path.is_dir() {
            scan(path);
        } else {
            dump(path);
        }
    }
}

fn dump(path: &Path) {
    let bytes = std::fs::read(path).expect("read");
    match werk_unity::read(&bytes, &path.to_string_lossy()) {
        Ok(f) => {
            println!("{:?} {:?} guid={:?}", f.main_class, f.main_name, f.guid);
            let d = werk_unity::compare(None, Some(&f), None);
            for o in d.objects {
                println!("--- {} {} {:?}", o.id, o.class, o.name);
                for c in o.changes {
                    println!("  {} = {}", c.name, c.after.unwrap_or_default());
                }
            }
            for w in f.warnings {
                println!("warning: {w}");
            }
        }
        Err(e) => println!("error: {e}"),
    }
}

fn scan(root: &Path) {
    let mut files = Vec::new();
    walk(root, &mut files);
    let (mut ok, mut binary, mut failed, mut bytes) = (0, 0, 0, 0usize);
    let start = Instant::now();
    let mut slowest = (0.0f64, String::new());
    for f in &files {
        let data = std::fs::read(f).unwrap_or_default();
        bytes += data.len();
        let t = Instant::now();
        match werk_unity::read(&data, &f.to_string_lossy()) {
            Ok(file) => {
                let _ = werk_unity::compare(Some(&file), Some(&file), None);
                ok += 1;
                for w in &file.warnings {
                    println!("{}: {w}", f.display());
                }
            }
            Err(werk_unity::Error::Binary) => binary += 1,
            Err(e) => {
                failed += 1;
                println!("{}: {e}", f.display());
            }
        }
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        if ms > slowest.0 {
            slowest = (ms, f.display().to_string());
        }
    }
    println!(
        "{} files ({:.1} MB): {ok} ok, {binary} binary, {failed} failed in {:.0} ms; slowest {:.1} ms {}",
        files.len(),
        bytes as f64 / 1e6,
        start.elapsed().as_secs_f64() * 1000.0,
        slowest.0,
        slowest.1
    );
}

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| EXTS.contains(&x.to_string_lossy().to_ascii_lowercase().as_str())) {
            out.push(p);
        }
    }
}
