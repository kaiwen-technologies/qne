#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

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

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            app_info,
            preferences::load_preferences,
            preferences::change_preferences
        ])
        .setup(|app| {
            // The variable lets tests run without touching the user's data.
            let directory = match std::env::var_os("QNE_DATA_DIR") {
                Some(directory) if Path::new(&directory).is_absolute() => PathBuf::from(directory),
                Some(_) => return Err("QNE_DATA_DIR must be an absolute path".into()),
                None => app.path().app_local_data_dir()?,
            };
            app.manage(preferences::Directory(directory));
            shell_window::open(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the Qne window could not be started");
}
