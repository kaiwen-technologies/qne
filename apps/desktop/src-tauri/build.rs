fn main() {
    // Declaring commands makes Tauri refuse any that a capability does not grant.
    let manifest = tauri_build::AppManifest::new().commands(&[
        "app_info",
        "list_modules",
        "open_module",
        "close_module",
        "check_updates",
        "install_module",
        "confirm_module",
        "undo_update",
        "uninstall_module",
        "load_preferences",
        "change_preferences",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("Tauri build configuration is valid");
}
