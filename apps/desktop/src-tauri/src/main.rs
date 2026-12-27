#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod download;
mod leave_key;
mod library;
mod memory_guard;
mod module_api;
mod modules;
mod network;
mod network_choices;
mod preferences;
mod server_trust;
mod shell_window;
mod single_instance;
mod storage;

use std::{
    path::{Path, PathBuf},
    sync::Arc,
};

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

#[cfg(not(feature = "dev-modules"))]
fn modules() -> std::io::Result<modules::Modules> {
    Ok(modules::Modules::default())
}

#[cfg(feature = "dev-modules")]
fn route() -> Result<network::Route, Box<dyn std::error::Error>> {
    match std::env::var("QNE_DEV_NETWORK") {
        Ok(target) => network::Route::for_development(&target),
        Err(_) => Ok(network::Route::default()),
    }
}

#[cfg(not(feature = "dev-modules"))]
fn route() -> Result<network::Route, Box<dyn std::error::Error>> {
    Ok(network::Route::default())
}

#[cfg(feature = "dev-modules")]
fn registry() -> Result<Option<library::Registry>, Box<dyn std::error::Error>> {
    let Some(directory) = std::env::var_os("QNE_DEV_STORE").map(PathBuf::from) else {
        return Ok(None);
    };
    let root = std::fs::read(directory.join("root.dsse.json"))?;
    let source = match std::env::var("QNE_DEV_STORE_URL") {
        Ok(url) => library::Source::Web(url.parse()?),
        Err(_) => library::Source::Folder(directory),
    };
    Ok(Some(library::Registry { root, source }))
}

/// None until the owner has created the root key (ADR-0003).
#[cfg(not(feature = "dev-modules"))]
fn registry() -> Result<Option<library::Registry>, Box<dyn std::error::Error>> {
    Ok(None)
}

/// An encrypted profile whose recovery passphrase is in QNE_DEV_PROFILE.
#[cfg(feature = "dev-modules")]
fn storage(directory: &Path) -> Result<storage::Storage, Box<dyn std::error::Error>> {
    use qne_storage::{Error, Profile};
    let Ok(passphrase) = std::env::var("QNE_DEV_PROFILE") else {
        return Ok(storage::Storage::closed(directory)?);
    };
    let schemas = [qne_module_data::SCHEMA];
    let profile = match Profile::open(directory, &schemas) {
        Err(Error::NotFound) => Profile::create(directory, &passphrase, &schemas),
        opened => opened,
    };
    Ok(storage::Storage::new(profile?))
}

/// None until the owner has decided the rule for recovery passphrases (ADR-0004).
#[cfg(not(feature = "dev-modules"))]
fn storage(directory: &Path) -> Result<storage::Storage, Box<dyn std::error::Error>> {
    Ok(storage::Storage::closed(directory)?)
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            app_info,
            modules::open_module,
            modules::close_module,
            module_api::call_module_api,
            network::network_access,
            network::allow_network,
            download::download_progress,
            download::cancel_download,
            library::list_modules,
            library::check_updates,
            library::install_module,
            library::keep_update,
            library::undo_update,
            library::uninstall_module,
            library::delete_module_data,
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
            let claim = single_instance::claim_or_exit(&directory)?;
            let data = directory.clone();
            let modules = modules()?;
            modules.restore_choices(network_choices::Choices::load(&directory));
            let storage = Arc::new(storage(&directory.join("profile"))?);
            let library = library::Library::open(
                registry()?,
                &directory.join("modules"),
                &modules,
                storage.clone(),
            );
            app.manage(storage);
            app.manage(preferences::Directory(directory));
            app.manage(modules);
            app.manage(library);
            let route = route()?;
            app.manage(download::Downloads::new(route.clone()));
            app.manage(network::Network::new(route));
            app.manage(memory_guard::Guard::default());
            shell_window::open(app, data)?;
            // Only now, so that a call that came earlier finds a window.
            claim.hold(app.handle().clone());
            Ok(())
        })
        .run(tauri::generate_context!())
        .expect("the Qne window could not be started");
}
