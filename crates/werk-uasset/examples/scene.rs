//! Prints the actors of a level: `cargo run -p werk-uasset --example scene -- <file.umap> [<engine dir>]`.
//! With an engine directory (`.../UE_5.7`), also reads the bounds of `/Engine` meshes.

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(path) = args.first() else {
        eprintln!("usage: scene <file.umap> [<engine dir>]");
        std::process::exit(2);
    };
    let data = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    let info = werk_uasset::read(&data).unwrap_or_else(|e| panic!("{path}: {e}"));
    let Some(scene) = werk_uasset::Scene::read(&info) else {
        eprintln!("{path}: not a level");
        std::process::exit(1);
    };
    println!("{}", serde_json::to_string_pretty(&scene).unwrap());
    if let Some(engine) = args.get(1) {
        for mesh in scene.meshes() {
            let Some(rest) = mesh.split('.').next().and_then(|p| p.strip_prefix("/Engine/")) else {
                continue;
            };
            let file = format!("{engine}/Engine/Content/{rest}.uasset");
            let bounds = std::fs::read(&file)
                .ok()
                .and_then(|d| werk_uasset::read(&d).ok())
                .and_then(|i| werk_uasset::mesh_bounds(&i));
            println!("{mesh}: {bounds:?}");
        }
    }
}
