//! The main window, with the WebView restrictions required by ADR-0007.

use tauri::{
    App, Manager as _, WebviewUrl, WebviewWindowBuilder,
    webview::{NewWindowResponse, PageLoadEvent},
};

use crate::{leave_key, memory_guard, modules::Modules};

/// WebRTC ignores the content security policy, so it is removed from every frame.
const REMOVE_WEBRTC: &str =
    "for (const k of ['RTCPeerConnection', 'webkitRTCPeerConnection']) delete window[k];";

/// Answers the shell's heartbeat for the module, so a module needs no code for it. A module that
/// breaks this only gets itself stopped.
const ANSWER_HEARTBEAT: &str = "
if (location.hostname.startsWith('qne-module.')) {
  addEventListener('message', (event) => {
    const [port] = event.ports;
    if (event.source !== parent || event.data !== 'qne:connect' || !port) return;
    event.stopImmediatePropagation();
    port.onmessage = () => port.postMessage('pong');
  });
}";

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

pub fn open(app: &App) -> tauri::Result<()> {
    let window = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
        .title("Qne")
        .inner_size(1100.0, 720.0)
        .min_inner_size(480.0, 360.0)
        .initialization_script_for_all_frames(REMOVE_WEBRTC)
        .initialization_script_for_all_frames(ANSWER_HEARTBEAT)
        .on_page_load(|window, payload| {
            // A reloaded shell has forgotten what it had open.
            match payload.event() {
                PageLoadEvent::Started => window.state::<Modules>().close_all(),
                PageLoadEvent::Finished => {
                    memory_guard::diag("page finished");
                    if memory_guard::mode("load") {
                        memory_guard::refresh(&window);
                    } else if memory_guard::mode("infos") {
                        memory_guard::infos(&window);
                    } else if memory_guard::mode("later") {
                        let window = window.clone();
                        std::thread::spawn(move || {
                            std::thread::sleep(std::time::Duration::from_secs(1));
                            memory_guard::refresh(&window);
                        });
                    }
                }
            }
        })
        .additional_browser_args(&browser_args())
        .on_navigation(|url| {
            url.host_str() == Some("tauri.localhost")
                || (tauri::is_dev() && url.host_str() == Some("127.0.0.1"))
        })
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .build()?;
    leave_key::install(&window)
}
