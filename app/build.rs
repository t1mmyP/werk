fn main() {
    // The icons are embedded at compile time (in `tauri dev` the dock icon comes
    // from icons/icon.png), so a changed icon has to trigger a rebuild.
    println!("cargo:rerun-if-changed=icons");
    println!("cargo:rerun-if-changed=Info.plist");
    // Release channel baked into the binary (see `build_channel` in lib.rs).
    println!("cargo:rerun-if-env-changed=WERK_CHANNEL");
    tauri_build::build()
}
