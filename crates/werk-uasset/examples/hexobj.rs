//! Debugging aid: hex dump of every export, with FName pairs annotated.
//! `cargo run -p werk-uasset --example hexobj -- <file> [filter]`

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let data = std::fs::read(&args[0]).unwrap();
    let filter = args.get(1).cloned().unwrap_or_default();
    let (names, exports) = werk_uasset::debug_exports(&data).unwrap();
    println!("names: {:?}", names.iter().enumerate().map(|(i, n)| format!("{i}={n}")).collect::<Vec<_>>());
    for (path, class, bytes) in exports {
        if !path.contains(&filter) {
            continue;
        }
        println!("\n== {path} ({class}) {} bytes", bytes.len());
        for (i, chunk) in bytes.chunks(16).enumerate().take(std::env::var("ROWS").ok().and_then(|v| v.parse().ok()).unwrap_or(64)) {
            let hex: Vec<String> = chunk.iter().map(|b| format!("{b:02x}")).collect();
            let ascii: String = chunk.iter().map(|&b| if (32..127).contains(&b) { b as char } else { '.' }).collect();
            println!("{:5x}  {:<48} {ascii}", i * 16, hex.join(" "));
        }
    }
}
