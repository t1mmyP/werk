//! Prints the objects of a Unity scene or prefab:
//! `cargo run -p werk-unity --example scene -- <project folder> <scene file>`

use std::path::Path;

use werk_unity::{scene, GuidIndex, Location};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [project, file] = &args[..] else {
        eprintln!("usage: scene <project folder> <scene file>");
        std::process::exit(2);
    };
    let root = Path::new(project);
    let index = GuidIndex::build(root, &werk_unity::find_projects(root, 3));
    eprintln!("{} GUIDs indexed", index.len());
    let text = std::fs::read_to_string(file).expect("read scene");
    let mut loaded = 0;
    let mut load = |guid: &str| match index.get(guid) {
        Some(Location::Project(p)) if p.ends_with(".prefab") => {
            loaded += 1;
            std::fs::read_to_string(root.join(p)).ok()
        }
        _ => None,
    };
    let start = std::time::Instant::now();
    let s = scene::read(&text, &mut load);
    eprintln!("{} objects, {loaded} prefab reads, {:?}", s.objects.len(), start.elapsed());
    let name = |r: &scene::ObjectRef| match index.get(&r.guid) {
        Some(Location::Project(p)) | Some(Location::Package(p)) => p.clone(),
        None if werk_unity::is_builtin(&r.guid) => format!("built-in #{}", r.file_id),
        None => format!("? {}", r.guid),
    };
    for o in &s.objects {
        let depth = std::iter::successors(o.parent.as_deref(), |p| s.objects.iter().find(|x| x.id == *p)?.parent.as_deref()).count();
        println!(
            "{}{} [{}] pos {:?}{}{}{}",
            "  ".repeat(depth),
            o.name,
            o.components.join(", "),
            o.position,
            o.mesh.as_ref().map(|m| format!(" mesh {}", name(m))).unwrap_or_default(),
            o.prefab.as_ref().map(|p| format!(" prefab {} ({})", name(&scene::ObjectRef { file_id: 0, guid: p.guid.clone() }), if p.expanded { "expanded" } else { "single" })).unwrap_or_default(),
            if o.active { "" } else { " (inactive)" },
        );
    }
}
