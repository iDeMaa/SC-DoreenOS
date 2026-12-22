fn main() {
    // Reads tauri.conf.json, embeds ui/ into the program, and on Windows adds the icon resource.
    // tauri-build only re-runs when tauri.conf.json changes. Re-run when the icons change too,
    // so the .exe gets the new tray and window icon.
    println!("cargo:rerun-if-changed=icons");
    tauri_build::build()
}
