// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    // Git invokes this executable as a credential helper (see werk-accounts::helper).
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some(werk_accounts::helper::HELPER_ARG) {
        std::process::exit(werk_accounts::helper::run(&args[2..]));
    }
    werk_app::run()
}
