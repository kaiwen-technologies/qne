fn main() {
    println!("cargo:rerun-if-env-changed=QNE_SPIKE_OPEN_ACL");
    let mut attributes = tauri_build::Attributes::new();
    // "Open" reproduces Tauri's default, where app commands have no permissions.
    attributes = if std::env::var_os("QNE_SPIKE_OPEN_ACL").is_some() {
        attributes.capabilities_path_pattern("./capabilities-open/*.json")
    } else {
        attributes.app_manifest(tauri_build::AppManifest::new().commands(&[
            "privileged",
            "module_message",
            "open_module_webview",
            "close_module_webviews",
            "record",
            "finish",
        ]))
    };
    tauri_build::try_build(attributes).expect("tauri build failed");
}
