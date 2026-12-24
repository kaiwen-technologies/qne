#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod shell_window;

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
        .invoke_handler(tauri::generate_handler![app_info])
        .setup(|app| {
            shell_window::open(app)?;
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the Qne window could not be started");
}
