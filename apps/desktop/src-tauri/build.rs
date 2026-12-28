fn main() {
    // Declaring commands makes Tauri refuse any that a capability does not grant.
    let manifest = tauri_build::AppManifest::new().commands(&[
        "app_info",
        "list_modules",
        "open_module",
        "close_module",
        "call_module_api",
        "network_access",
        "allow_network",
        "download_progress",
        "cancel_download",
        "check_updates",
        "install_module",
        "keep_update",
        "undo_update",
        "uninstall_module",
        "delete_module_data",
        "enable_module",
        "show_module",
        "load_preferences",
        "change_preferences",
        "profile_status",
        "create_profile",
        "recover_profile",
        "change_passphrase",
        "list_notifications",
        "read_notifications",
        "remove_notifications",
        "show_notification_text",
        "wait_for_notifications",
        "understand_command",
        "back_up",
        "pick_backup",
        "restore_backup",
    ]);
    tauri_build::try_build(tauri_build::Attributes::new().app_manifest(manifest))
        .expect("Tauri build configuration is valid");
}
