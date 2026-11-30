//! Prints what werk-uasset reads from a package: `cargo run -p werk-uasset --example dump -- <file>`.
//! With a second file, prints the differences between the two.

fn load(path: &str) -> werk_uasset::AssetInfo {
    let data = std::fs::read(path).unwrap_or_else(|e| panic!("{path}: {e}"));
    werk_uasset::read(&data).unwrap_or_else(|e| panic!("{path}: {e}"))
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Some(first) = args.first() else {
        eprintln!("usage: dump <file.uasset> [<other.uasset>]");
        std::process::exit(2);
    };
    let a = load(first);
    if let Some(second) = args.get(1) {
        let b = load(second);
        println!("{}", serde_json::to_string_pretty(&werk_uasset::compare(Some(&a), Some(&b))).unwrap());
        return;
    }
    println!("{}", serde_json::to_string_pretty(&a).unwrap());
    if std::env::var_os("WERK_PROPS").is_some() {
        for o in &a.objects {
            println!("
== {} ({})", o.path, o.class);
            match &o.properties {
                Some(props) => props.iter().for_each(|(k, v)| println!("   {k} = {v}")),
                None => println!("   <properties unreadable>"),
            }
        }
    }
    if let Some(t) = &a.thumbnail {
        println!("thumbnail: {} {}x{} {:?} ({} bytes)", t.object_path, t.width, t.height, t.format, t.data.len());
        if let Some(out) = std::env::var_os("WERK_THUMB_OUT") {
            std::fs::write(out, &t.data).unwrap();
        }
    }
}
