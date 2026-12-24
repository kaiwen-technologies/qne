#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod leave_key;
mod memory_guard;
mod modules;
mod preferences;
mod shell_window;

use std::path::{Path, PathBuf};

use tauri::Manager as _;

#[derive(serde::Serialize)]
struct AppInfo {
    version: &'static str,
}

#[tauri::command]
fn app_info() -> AppInfo {
    AppInfo {
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[cfg(feature = "dev-modules")]
fn modules() -> std::io::Result<modules::Modules> {
    match std::env::var_os("QNE_DEV_MODULES") {
        Some(directory) => modules::Modules::from_directory(Path::new(&directory)),
        None => Ok(modules::Modules::default()),
    }
}

/// Empty until the package store is connected, which needs the owner's root key (ADR-0003).
#[cfg(not(feature = "dev-modules"))]
fn modules() -> std::io::Result<modules::Modules> {
    Ok(modules::Modules::default())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            app_info,
            modules::list_modules,
            modules::open_module,
            modules::close_module,
            preferences::load_preferences,
            preferences::change_preferences
        ])
        .register_asynchronous_uri_scheme_protocol(modules::SCHEME, modules::serve)
        .setup(|app| {
            // The variable lets tests run without touching the user's data.
            let directory = match std::env::var_os("QNE_DATA_DIR") {
                Some(directory) if Path::new(&directory).is_absolute() => PathBuf::from(directory),
                Some(_) => return Err("QNE_DATA_DIR must be an absolute path".into()),
                None => app.path().app_local_data_dir()?,
            };
            app.manage(preferences::Directory(directory));
            app.manage(modules()?);
            app.manage(memory_guard::Guard::default());
            shell_window::open(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the Qne window could not be started");
}
