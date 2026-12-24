//! F6 leaves a module. WebView2 reports the key to the host before any page sees it, so a module
//! can neither block nor imitate it, even while it hangs. The only `unsafe` in this crate.
#![allow(unsafe_code)]

use tauri::WebviewWindow;
use webview2_com::{
    AcceleratorKeyPressedEventHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_KEY_EVENT_KIND, COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN,
    },
};

const F6: u32 = 0x75;

pub fn install(window: &WebviewWindow) -> tauri::Result<()> {
    let shell = window.clone();
    window.with_webview(move |webview| {
        let handler = AcceleratorKeyPressedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_KEY_EVENT_KIND::default();
            let mut key = 0;
            // SAFETY: `args` is valid during this call, and both pointers are to live locals.
            unsafe {
                args.KeyEventKind(&mut kind)?;
                args.VirtualKey(&mut key)?;
                if kind == COREWEBVIEW2_KEY_EVENT_KIND_KEY_DOWN && key == F6 {
                    args.SetHandled(true)?;
                    let _ = shell.eval("window.dispatchEvent(new Event('qne:leave'))");
                }
            }
            Ok(())
        }));
        let mut token = 0;
        // SAFETY: called on the window's thread with a live controller, which keeps the handler.
        let added = unsafe {
            webview
                .controller()
                .add_AcceleratorKeyPressed(&handler, &mut token)
        };
        if let Err(error) = added {
            eprintln!("F6 is not available: {error}");
        }
    })
}
