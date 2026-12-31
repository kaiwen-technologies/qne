//! Qne without its window (ADR-0021). The window is gone then, together with everything of WebView2,
//! and the icon beside the clock says that Qne still runs.
#![allow(unsafe_code)]

use std::io;

use tauri::{
    AppHandle, Manager as _,
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_MORE_DATA, WIN32_ERROR},
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegGetValueW,
            RegSetKeyValueW,
        },
    },
    core::{HSTRING, h},
};

use crate::{preferences, shell_window};

const ID: &str = "qne";
const OPEN: &str = "open";
const END: &str = "end";
/// Starts Qne without a window.
pub const BACKGROUND: &str = "--background";
/// What Windows starts when the user signs in. The uninstaller removes it.
const RUN: &HSTRING = h!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");

/// Tests use a data folder of their own. Windows remembers each program with an icon and starts what
/// is in the registry, so they do neither.
fn is_test() -> bool {
    std::env::var_os("QNE_DATA_DIR").is_some()
}

/// Whether Qne goes on when its window is closed. Without an icon nobody could tell or end it.
pub fn stays(app: &AppHandle) -> bool {
    if !preferences::stays(&app.state::<preferences::Directory>().0) {
        return false;
    }
    if is_test() {
        // A published Qne never runs unseen, whatever is in its environment.
        return cfg!(feature = "dev-modules");
    }
    if has_icon(app) {
        return true;
    }
    // The bar of Windows may have been busy the first time.
    app.remove_tray_by_id(ID);
    update(app).is_ok() && has_icon(app)
}

/// Asks Windows. The library does not tell when Windows refused to add the icon, but only a change
/// of an icon that is there succeeds.
fn has_icon(app: &AppHandle) -> bool {
    app.tray_by_id(ID)
        .is_some_and(|icon| icon.set_tooltip(Some("Qne")).is_ok())
}

/// The entries of the icon's menu. Once, because handlers are never removed.
pub fn on_menu(app: &AppHandle) {
    app.on_menu_event(|app, event| match event.id().as_ref() {
        OPEN => shell_window::show_soon(app),
        END => app.exit(0),
        _ => {}
    });
}

/// Shows or removes the icon as the user wants it, in the language of now.
pub fn update(app: &AppHandle) -> tauri::Result<()> {
    let directory = &app.state::<preferences::Directory>().0;
    if is_test() {
        return Ok(());
    }
    if !preferences::stays(directory) {
        app.remove_tray_by_id(ID);
        return Ok(());
    }
    let (open, end) = if preferences::is_turkish(directory) {
        ("Qne'yi aç", "Qne'den çık")
    } else {
        ("Open Qne", "Quit Qne")
    };
    let open = MenuItem::with_id(app, OPEN, open, true, None::<&str>)?;
    let end = MenuItem::with_id(app, END, end, true, None::<&str>)?;
    let menu = Menu::with_items(app, &[&open, &end])?;
    if let Some(icon) = app.tray_by_id(ID) {
        return icon.set_menu(Some(menu));
    }
    let mut icon = TrayIconBuilder::with_id(ID)
        .tooltip("Qne")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_tray_icon_event(|icon, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                shell_window::show_soon(icon.app_handle());
            }
        });
    if let Some(image) = app.default_window_icon() {
        icon = icon.icon(image.clone());
    }
    icon.build(app)?;
    Ok(())
}

/// Whether Windows starts Qne. None if that is not possible here.
#[tauri::command(async)]
pub fn starts_with_windows() -> Result<Option<bool>, String> {
    if is_test() || tauri::is_dev() {
        return Ok(None);
    }
    let starts = command().and_then(|own| Ok(entry(RUN)? == Some(own)));
    starts.map(Some).map_err(|error| error.to_string())
}

#[tauri::command(async)]
pub fn start_with_windows(on: bool) -> Result<(), String> {
    if is_test() || tauri::is_dev() {
        return Err("not possible here".into());
    }
    let done = if on {
        command().and_then(|own| set_entry(RUN, &own))
    } else {
        remove_entry(RUN)
    };
    done.map_err(|error| error.to_string())
}

fn command() -> io::Result<String> {
    let program = std::env::current_exe()?;
    // Another file would be started for a path that cannot be written down exactly.
    let program = (program.to_str()).ok_or_else(|| io::Error::other("the path is not text"))?;
    Ok(format!("\"{program}\" {BACKGROUND}"))
}

fn done(result: WIN32_ERROR) -> io::Result<()> {
    Ok(result.ok()?)
}

fn entry(key: &HSTRING) -> io::Result<Option<String>> {
    let mut text = [0_u16; 1024];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: Windows writes at most `size` bytes into `text`, and ends them with a zero.
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key,
            h!("Qne"),
            RRF_RT_REG_SZ,
            None,
            Some(text.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    match result {
        // Something else, because it is longer than any that Qne writes.
        ERROR_FILE_NOT_FOUND | ERROR_MORE_DATA => Ok(None),
        result => {
            done(result)?;
            let length = (size as usize / 2).saturating_sub(1);
            Ok(Some(String::from_utf16_lossy(&text[..length])))
        }
    }
}

fn set_entry(key: &HSTRING, text: &str) -> io::Result<()> {
    let text: Vec<u16> = text.encode_utf16().chain([0]).collect();
    let size = size_of_val(text.as_slice()) as u32;
    // SAFETY: Windows reads `size` bytes from `text`.
    done(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            key,
            h!("Qne"),
            REG_SZ.0,
            Some(text.as_ptr().cast()),
            size,
        )
    })
}

fn remove_entry(key: &HSTRING) -> io::Result<()> {
    // SAFETY: both names are constants.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key, h!("Qne")) } {
        ERROR_FILE_NOT_FOUND => Ok(()),
        result => done(result),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    /// Only on CI, because it writes to the registry, though to a key of its own.
    #[test]
    #[ignore = "writes to the registry"]
    fn an_entry_in_the_registry_is_written_read_and_removed() {
        let key = h!("Software\\Kaiwen\\QneTest");
        assert_eq!(entry(key).unwrap(), None);
        let text = "\"C:\\Programlar ğ\\qne.exe\" --background";
        set_entry(key, text).unwrap();
        assert_eq!(entry(key).unwrap().as_deref(), Some(text));
        set_entry(key, "short").unwrap();
        assert_eq!(entry(key).unwrap().as_deref(), Some("short"));
        set_entry(key, &"a".repeat(2000)).unwrap();
        assert_eq!(entry(key).unwrap(), None);
        remove_entry(key).unwrap();
        remove_entry(key).unwrap();
        assert_eq!(entry(key).unwrap(), None);
    }
}
