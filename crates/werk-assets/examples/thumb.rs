//! Prints which file an asset's picture comes from and saves it.
//! `cargo run -p werk-assets --example thumb -- <repo> <member>... [-o out]`
fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.iter().position(|a| a == "-o").map(|i| {
        let o = args.remove(i + 1);
        args.remove(i);
        o
    });
    let repo = werk_git::Repo::open(std::path::Path::new(&args[0])).expect("repository");
    let t = std::time::Instant::now();
    let pic = werk_assets::thumbs::auto_picture(&repo, &args[1..]).expect("members");
    match pic {
        Some(p) => {
            println!("{} from {:?} ({} bytes, {:?})", p.mime, p.source, p.bytes.len(), t.elapsed());
            if let Some(o) = out {
                std::fs::write(o, p.bytes.as_slice()).unwrap();
            }
        }
        None => println!("no picture ({:?})", t.elapsed()),
    }
}
