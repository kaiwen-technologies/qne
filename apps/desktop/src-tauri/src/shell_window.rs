//! The main window, with the WebView restrictions required by ADR-0007.

use std::{path::PathBuf, sync::Arc};

use tauri::{
    App, Manager as _, WebviewUrl, WebviewWindowBuilder,
    webview::{NewWindowResponse, PageLoadEvent},
};

use crate::{leave_key, memory_guard, modules::Modules, speech::Speech};

/// WebRTC ignores the content security policy, so it is removed from every frame.
const REMOVE_WEBRTC: &str =
    "for (const k of ['RTCPeerConnection', 'webkitRTCPeerConnection']) delete window[k];";

/// Gives a module `window.qne` and answers the shell's heartbeat for it.
const MODULE_HOST: &str = include_str!("module_host.js");

/// Sends all WebView traffic to a dead proxy. Rust performs all network access.
/// Development builds keep loopback open for the Vite server.
fn browser_args() -> String {
    // Setting any argument replaces Tauri's defaults, so its first two are repeated.
    let mut args = String::from(
        "--disable-features=msWebOOUI,msPdfOOUI,msSmartScreenProtection \
         --proxy-server=http://127.0.0.1:9 \
         --force-webrtc-ip-handling-policy=disable_non_proxied_udp",
    );
    if !tauri::is_dev() {
        args.push_str(" --proxy-bypass-list=<-loopback>");
    }
    args
}

pub fn open(app: &App, data: PathBuf) -> tauri::Result<()> {
    let handle = app.handle().clone();
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title("Qne")
        // Two Qne with different data must not share WebView2's processes either.
        .data_directory(data)
        .inner_size(1100.0, 720.0)
        .min_inner_size(480.0, 360.0)
        .initialization_script_for_all_frames(REMOVE_WEBRTC)
        .initialization_script_for_all_frames(MODULE_HOST)
        .on_page_load(|window, payload| {
            if payload.event() == PageLoadEvent::Started {
                // A reloaded shell has forgotten what it had open.
                window.state::<Modules>().close_all();
                // Nor does it show the microphone any more.
                window.state::<Arc<Speech>>().cancel();
            } else if window.state::<memory_guard::Guard>().has_modules() {
                // A refused reload also ends here.
                return;
            }
            memory_guard::spare_all(&window);
        })
        .additional_browser_args(&browser_args())
        .on_navigation(move |url| {
            // A reload may give the shell a module's process, and then neither could be ended.
            let reload = handle.state::<memory_guard::Guard>().has_modules();
            (url.host_str() == Some("tauri.localhost") && !reload)
                || (tauri::is_dev() && url.host_str() == Some("127.0.0.1"))
        })
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
    memory_guard::install(&window)?;
    leave_key::install(&window)
}
