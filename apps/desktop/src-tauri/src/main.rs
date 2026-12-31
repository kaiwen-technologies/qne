#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod background;
mod backup;
mod choices;
mod commands;
mod dictation;
mod download;
mod leave_key;
mod library;
mod memory_guard;
mod microphone;
mod module_api;
mod modules;
mod network;
mod preferences;
mod server_trust;
mod shell_window;
mod single_instance;
mod speech;
mod speech_model;
mod storage;
mod toast;
mod tray;
mod updater;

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

#[cfg(feature = "dev-modules")]
fn publisher() -> Result<Option<updater::Publisher>, Box<dyn std::error::Error>> {
    let Ok(url) = std::env::var("QNE_DEV_UPDATES_URL") else {
        return Ok(None);
    };
    let root = std::env::var_os("QNE_DEV_UPDATES_ROOT").ok_or("no root for updates")?;
    Ok(Some(updater::Publisher {
        root: std::fs::read(root)?,
        url: url.parse()?,
    }))
}

/// None until the owner has created the root key for Qne itself (ADR-0018).
#[cfg(not(feature = "dev-modules"))]
fn publisher() -> Result<Option<updater::Publisher>, Box<dyn std::error::Error>> {
    Ok(None)
}

/// Tests offer a toy instead of the real model, which CI never loads.
#[cfg(feature = "dev-modules")]
fn speech_offer() -> Result<speech_model::Offer, Box<dyn std::error::Error>> {
    match std::env::var_os("QNE_DEV_SPEECH_MODEL") {
        Some(file) => Ok(serde_json::from_slice(&std::fs::read(file)?)?),
        None => Ok(speech_model::Offer::chosen()),
    }
}

#[cfg(not(feature = "dev-modules"))]
fn speech_offer() -> Result<speech_model::Offer, Box<dyn std::error::Error>> {
    Ok(speech_model::Offer::chosen())
}

#[cfg(feature = "dev-modules")]
use speech::for_development as speech;

#[cfg(not(feature = "dev-modules"))]
fn speech(model: Arc<speech_model::SpeechModel>) -> speech::Speech {
    speech::Speech::new(model)
}

/// Makes a profile without asking, so that tests can start on the home page.
#[cfg(feature = "dev-modules")]
fn prepare(storage: &storage::Storage) {
    if let Ok(passphrase) = std::env::var("QNE_DEV_PROFILE")
        && storage.status() == storage::Status::None
        && let Err(error) = storage.create(&passphrase)
    {
        eprintln!("QNE_DEV_PROFILE: {error:?}");
    }
}

#[cfg(not(feature = "dev-modules"))]
fn prepare(_: &storage::Storage) {}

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
            library::enable_module,
            library::show_module,
            updater::qne_update,
            updater::wait_for_qne_update,
            updater::check_qne_update,
            updater::cancel_qne_update,
            updater::install_qne_update,
            preferences::load_preferences,
            preferences::change_preferences,
            tray::starts_with_windows,
            tray::start_with_windows,
            storage::profile_status,
            storage::create_profile,
            storage::recover_profile,
            storage::change_passphrase,
            background::list_notifications,
            background::read_notifications,
            background::remove_notifications,
            background::show_notification_text,
            background::wait_for_notifications,
            commands::understand_command,
            speech_model::speech_model,
            speech_model::load_speech_model,
            speech_model::cancel_speech_model,
            speech_model::remove_speech_model,
            speech::listen,
            speech::listening,
            speech::stop_listening,
            speech::cancel_listening,
            dictation::list_words,
            dictation::teach_word,
            dictation::forget_word,
            dictation::write_down,
            backup::back_up,
            backup::pick_backup,
            backup::restore_backup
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
            let modules = modules()?;
            modules.restore_choices(choices::Choices::load(&directory, choices::NETWORK));
            let storage = Arc::new(storage::Storage::with_work(directory.join("profile"), {
                let app = app.handle().clone();
                move || background::registry(app.clone())
            }));
            prepare(&storage);
            let library = library::Library::open(
                registry()?,
                &directory.join("modules"),
                &modules,
                storage.clone(),
            );
            // Windows remembers every program that sends one, so tests send none.
            let toast = if std::env::var_os("QNE_DATA_DIR").is_none() {
                Some(toast::sender(app.handle().clone()))
            } else {
                None
            };
            app.manage(background::Notices::new(&directory, move |message| {
                if let Some(send) = &toast {
                    send(message);
                }
            }));
            app.manage(storage.clone());
            let route = route()?;
            let updater = updater::Updater::open(publisher()?, &directory, route.clone());
            let updater = Arc::new(updater);
            updater.watch(directory.clone());
            app.manage(updater);
            app.manage(backup::Picked::default());
            app.manage(modules);
            app.manage(library);
            app.manage(download::Downloads::new(route.clone()));
            let model = speech_model::SpeechModel::new(speech_offer()?, &directory, route.clone());
            let model = Arc::new(model);
            app.manage(Arc::new(speech(model.clone())));
            app.manage(model);
            app.manage(network::Network::new(route));
            app.manage(preferences::Directory(directory));
            app.manage(memory_guard::Guard::default());
            // Now jobs find the modules and the network.
            storage.wake();
            tray::on_menu(app.handle());
            if let Err(error) = tray::update(app.handle()) {
                eprintln!("there is no icon beside the clock: {error}");
            }
            // Windows started it, and the user did not ask for a window. Without an open profile there
            // is nothing to do in the background, and only the window can ask for the passphrase.
            let hidden = std::env::args_os().any(|argument| argument == tray::BACKGROUND)
                && storage.status() == storage::Status::Open
                && tray::stays(app.handle());
            if !hidden {
                shell_window::open(app.handle())?;
            }
            // Only now, so that a call that came earlier finds a window.
            claim.hold(app.handle().clone());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the Qne window could not be started")
        .run(|app, event| match event {
            // Without a code it is because the last window was closed.
            tauri::RunEvent::ExitRequested {
                code: None, api, ..
            } if tray::stays(app) => api.prevent_exit(),
            tauri::RunEvent::Exit => {
                if let Some(storage) = app.try_state::<Arc<storage::Storage>>() {
                    storage.close();
                }
            }
            _ => {}
        });
}
