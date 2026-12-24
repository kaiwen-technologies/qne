//! What modules may ask Qne for (ADR-0008). The shell passes a module's message on unread, with the
//! number of the opening it came from, and the answer depends on that module's manifest.
#![allow(unsafe_code)]

use qne_core::manifest::Capability;
use serde_json::{Value, json};
use tauri::{State, WebviewWindow};
use windows::{
    ApplicationModel::DataTransfer::{Clipboard, DataPackage},
    Win32::UI::WindowsAndMessaging::GetForegroundWindow,
    core::HSTRING,
};

use crate::modules::Modules;

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Message {
    id: u32,
    name: String,
    args: Value,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct WriteText {
    text: String,
}

/// Answers one message of a module. An error means that the module breaks the rules of the
/// interface, and the shell then closes it. Not async, so it runs on the window's thread, which
/// the clipboard needs. `acted` is whether the user has just clicked or typed in the module, which
/// the shell knows from the browser and not from the module.
#[tauri::command]
pub fn call_module_api(
    window: WebviewWindow,
    modules: State<'_, Modules>,
    instance: u64,
    message: &str,
    acted: bool,
) -> Result<String, &'static str> {
    answer(
        message,
        |capability| modules.permits(instance, capability),
        |text| {
            // Otherwise a module could replace at any time what the user copied elsewhere.
            if acted && is_active(&window) {
                write_clipboard(text).map_err(|error| {
                    eprintln!("the clipboard was not written: {error}");
                    "failed"
                })
            } else {
                Err("inactive")
            }
        },
    )
}

fn answer(
    message: &str,
    permits: impl Fn(Capability) -> bool,
    write_clipboard: impl FnOnce(&str) -> Result<(), &'static str>,
) -> Result<String, &'static str> {
    let Message { id, name, args } = serde_json::from_str(message).map_err(|_| "malformed")?;
    let result = match name.as_str() {
        "clipboard.writeText" => {
            let WriteText { text } = serde_json::from_value(args).map_err(|_| "malformed")?;
            if permits(Capability::ClipboardWrite) {
                write_clipboard(&text)
            } else {
                Err("denied")
            }
        }
        // Not a reason to close it: a newer Qne may know the call.
        _ => Err("unknown"),
    };
    Ok(match result {
        Ok(()) => json!({ "id": id }),
        Err(error) => json!({ "id": id, "error": error }),
    }
    .to_string())
}

/// Tauri's `is_focused` is false while WebView2 inside the window has the focus, so always.
fn is_active(window: &WebviewWindow) -> bool {
    // SAFETY: has no requirements.
    let active = unsafe { GetForegroundWindow() };
    window.hwnd().is_ok_and(|own| own == active)
}

fn write_clipboard(text: &str) -> windows::core::Result<()> {
    let package = DataPackage::new()?;
    package.SetText(&HSTRING::from(text))?;
    Clipboard::SetContent(&package)?;
    // So that the text stays when Qne ends.
    Clipboard::Flush()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::cell::RefCell;

    use super::*;

    /// The answer, and what was written to the clipboard.
    fn ask(message: &str, granted: &[Capability]) -> (Result<String, &'static str>, Vec<String>) {
        let written = RefCell::new(Vec::new());
        let result = answer(
            message,
            |capability| granted.contains(&capability),
            |text| {
                written.borrow_mut().push(text.to_owned());
                Ok(())
            },
        );
        (result, written.into_inner())
    }

    const WRITE: &str = r#"{"id":7,"name":"clipboard.writeText","args":{"text":"hi"}}"#;

    #[test]
    fn a_call_needs_exactly_its_own_permission() {
        let (answer, written) = ask(WRITE, &[Capability::ClipboardWrite]);
        assert_eq!(
            (answer, written),
            (Ok(r#"{"id":7}"#.into()), vec!["hi".into()])
        );
        for granted in [&[][..], &[Capability::ClipboardRead]] {
            let (answer, written) = ask(WRITE, granted);
            assert_eq!(answer.unwrap(), r#"{"error":"denied","id":7}"#);
            assert!(written.is_empty());
        }
    }

    #[test]
    fn an_unknown_call_is_answered_and_a_malformed_message_is_not() {
        let unknown = r#"{"id":1,"name":"files.read","args":{}}"#;
        let (answer, _) = ask(unknown, &[Capability::ClipboardWrite]);
        assert_eq!(answer.unwrap(), r#"{"error":"unknown","id":1}"#);
        for message in [
            "",
            "pong",
            "{}",
            r#"{"id":-1,"name":"clipboard.writeText","args":{"text":"hi"}}"#,
            r#"{"id":1,"name":"clipboard.writeText","args":{"text":1}}"#,
            r#"{"id":1,"name":"clipboard.writeText","args":{"text":"hi","instance":2}}"#,
            r#"{"id":1,"name":"clipboard.writeText","args":{"text":"hi"},"instance":2}"#,
        ] {
            let (answer, written) = ask(message, &[Capability::ClipboardWrite]);
            assert_eq!(answer, Err("malformed"), "{message}");
            assert!(written.is_empty());
        }
    }
}
