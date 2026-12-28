//! What modules may ask Qne for (ADR-0008). The shell passes a module's message on unread, with the
//! number of the opening it came from, and the answer depends on that module's manifest.
#![allow(unsafe_code)]

use std::sync::Arc;

use qne_core::manifest::{Capability, PermissionRequest};
use serde_json::{Value, json};
use tauri::{Manager as _, State, WebviewWindow};
use tokio::sync::oneshot;
use windows::{
    ApplicationModel::DataTransfer::{Clipboard, DataPackage},
    Win32::UI::WindowsAndMessaging::GetForegroundWindow,
    core::HSTRING,
};

use crate::{
    background,
    modules::Modules,
    network::{self, Network},
    storage::{self, Storage},
};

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

/// What a module may do, after its permission has been checked.
enum Call {
    WriteText(String),
    Fetch(network::Request),
    Store(storage::Call),
    Work(background::Call),
}

/// Answers one message of a module. An error means that the module breaks the rules of the
/// interface, and the shell then closes it. `acted` is whether the user has just clicked or typed
/// in the module, which the shell knows from the browser and not from the module.
#[tauri::command]
pub async fn call_module_api(
    window: WebviewWindow,
    modules: State<'_, Modules>,
    network: State<'_, Network>,
    storage: State<'_, Arc<Storage>>,
    instance: u64,
    message: String,
    acted: bool,
) -> Result<String, &'static str> {
    let (id, call) = read(&message, &modules.permissions(instance))?;
    let result = match call {
        Ok(Call::WriteText(text)) => copy(&window, text, acted).await.map(|()| Value::Null),
        Ok(Call::Fetch(request)) => fetch(&modules, &network, instance, request).await,
        Ok(Call::Store(call)) => {
            let run =
                move |modules: &Modules, storage: &Storage| storage.run(modules, instance, call);
            blocking(&window, &storage, run).await
        }
        Ok(Call::Work(call)) => {
            let run = move |modules: &Modules, storage: &Storage| {
                background::run(storage, modules, instance, call)
            };
            blocking(&window, &storage, run).await
        }
        Err(error) => Err(error),
    };
    Ok(match result {
        Ok(result) => json!({ "id": id, "result": result }),
        Err(error) => json!({ "id": id, "error": error }),
    }
    .to_string())
}

/// The number of the call, and the call or why the module may not make it. An error means that the
/// message is malformed.
fn read(
    message: &str,
    permissions: &[PermissionRequest],
) -> Result<(u32, Result<Call, &'static str>), &'static str> {
    let Message { id, name, args } = serde_json::from_str(message).map_err(|_| "malformed")?;
    let granted = |capability| permissions.iter().find(|p| p.capability == capability);
    let call = match name.as_str() {
        "clipboard.writeText" => {
            let WriteText { text } = serde_json::from_value(args).map_err(|_| "malformed")?;
            granted(Capability::ClipboardWrite).map(|_| Call::WriteText(text))
        }
        "network.fetch" => {
            let request = serde_json::from_value(args).map_err(|_| "malformed")?;
            granted(Capability::NetworkFetch).map(|_| Call::Fetch(request))
        }
        // The permission for these is checked when they run.
        "storage.get" => {
            let call = serde_json::from_value(args).map_err(|_| "malformed")?;
            Some(Call::Store(storage::Call::Get(call)))
        }
        "storage.page" => {
            let call = serde_json::from_value(args).map_err(|_| "malformed")?;
            Some(Call::Store(storage::Call::Page(call)))
        }
        "storage.write" => {
            let call = serde_json::from_value(args).map_err(|_| "malformed")?;
            Some(Call::Store(storage::Call::Write(call)))
        }
        "notifications.show" => {
            let call = serde_json::from_value(args).map_err(|_| "malformed")?;
            Some(Call::Work(background::Call::Notify(call)))
        }
        "notifications.cancel" => {
            let call = serde_json::from_value(args).map_err(|_| "malformed")?;
            Some(Call::Work(background::Call::CancelNotification(call)))
        }
        "jobs.fetch" => {
            let call = serde_json::from_value(args).map_err(|_| "malformed")?;
            Some(Call::Work(background::Call::Fetch(call)))
        }
        "jobs.state" => {
            let call = serde_json::from_value(args).map_err(|_| "malformed")?;
            Some(Call::Work(background::Call::FetchState(call)))
        }
        "jobs.cancel" => {
            let call = serde_json::from_value(args).map_err(|_| "malformed")?;
            Some(Call::Work(background::Call::CancelFetch(call)))
        }
        // Not a reason to close it: a newer Qne may know the call.
        _ => return Ok((id, Err("unknown"))),
    };
    Ok((id, call.ok_or("denied")))
}

async fn fetch(
    modules: &Modules,
    network: &Network,
    instance: u64,
    request: network::Request,
) -> Result<Value, &'static str> {
    let grant = modules.network(instance).ok_or("denied")?;
    match network.fetch(request, &grant).await {
        Ok(response) => Ok(json!(response)),
        Err(failure) => Err(failure.code()),
    }
}

/// On a thread of its own, because it waits for the disk.
async fn blocking(
    window: &WebviewWindow,
    storage: &Arc<Storage>,
    call: impl FnOnce(&Modules, &Storage) -> Result<Value, &'static str> + Send + 'static,
) -> Result<Value, &'static str> {
    let (app, storage) = (window.app_handle().clone(), storage.clone());
    let run = move || call(&app.state::<Modules>(), &storage);
    (tauri::async_runtime::spawn_blocking(run).await).map_err(|_| "failed")?
}

async fn copy(window: &WebviewWindow, text: String, acted: bool) -> Result<(), &'static str> {
    let (done, result) = oneshot::channel();
    let shell = window.clone();
    // The clipboard needs the window's thread.
    let started = window.run_on_main_thread(move || {
        // Otherwise a module could replace at any time what the user copied elsewhere.
        let result = if acted && is_active(&shell) {
            write_clipboard(&text).map_err(|error| {
                eprintln!("the clipboard was not written: {error}");
                "failed"
            })
        } else {
            Err("inactive")
        };
        let _ = done.send(result);
    });
    started.map_err(|_| "failed")?;
    result.await.map_err(|_| "failed")?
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

    use super::*;

    fn permission(capability: Capability, hosts: &[&str]) -> PermissionRequest {
        PermissionRequest {
            capability,
            reason_key: "reason".into(),
            hosts: hosts.iter().map(ToString::to_string).collect(),
        }
    }

    const WRITE: &str = r#"{"id":7,"name":"clipboard.writeText","args":{"text":"hi"}}"#;
    const FETCH: &str = r#"{"id":8,"name":"network.fetch","args":{"url":"https://a.com/","method":"GET","headers":{}}}"#;

    #[test]
    fn a_call_needs_exactly_its_own_permission() {
        let write = permission(Capability::ClipboardWrite, &[]);
        let fetch = permission(Capability::NetworkFetch, &["a.com"]);
        let read_clipboard = permission(Capability::ClipboardRead, &[]);

        let (id, call) = read(WRITE, &[fetch.clone(), write.clone()]).unwrap();
        assert!(id == 7 && matches!(call, Ok(Call::WriteText(text)) if text == "hi"));
        let (id, call) = read(FETCH, &[write.clone(), fetch.clone()]).unwrap();
        assert!(id == 8 && matches!(call, Ok(Call::Fetch(_))));
        for (message, others) in [
            (WRITE, vec![]),
            (WRITE, vec![read_clipboard.clone(), fetch]),
            (FETCH, vec![]),
            (FETCH, vec![read_clipboard, write]),
        ] {
            assert_eq!(read(message, &others).unwrap().1.err(), Some("denied"));
        }
    }

    #[test]
    fn calls_for_storage_are_read_strictly() {
        let call = |name: &str, args: &str| {
            let message = format!(r#"{{"id":1,"name":"storage.{name}","args":{args}}}"#);
            read(&message, &[]).map(|(_, call)| matches!(call, Ok(Call::Store(_))))
        };
        assert_eq!(call("get", r#"{"key":"a"}"#), Ok(true));
        assert_eq!(call("page", r#"{"prefix":"a","after":null}"#), Ok(true));
        assert_eq!(call("write", r#"{"changes":{"a":"1","b":null}}"#), Ok(true));
        for (name, args) in [
            ("get", "{}"),
            ("get", r#"{"key":"a","module":"test.two"}"#),
            ("page", r#"{"prefix":1}"#),
            ("write", r#"{"changes":{"a":1}}"#),
            ("write", r#"{"changes":["a"]}"#),
        ] {
            assert_eq!(call(name, args), Err("malformed"), "{name} {args}");
        }
    }

    #[test]
    fn calls_for_later_are_read_strictly() {
        let call = |name: &str, args: &str| {
            let message = format!(r#"{{"id":1,"name":"{name}","args":{args}}}"#);
            read(&message, &[]).map(|(_, call)| matches!(call, Ok(Call::Work(_))))
        };
        let show = r#"{"title":"a","body":"","at":5,"key":null}"#;
        assert_eq!(call("notifications.show", show), Ok(true));
        assert_eq!(call("notifications.cancel", r#"{"key":"a"}"#), Ok(true));
        let load = r#"{"url":"u","key":"a","headers":{},"at":null}"#;
        assert_eq!(call("jobs.fetch", load), Ok(true));
        assert_eq!(call("jobs.state", r#"{"key":"a"}"#), Ok(true));
        assert_eq!(call("jobs.cancel", r#"{"key":"a"}"#), Ok(true));
        for (name, args) in [
            ("notifications.show", r#"{"title":"a"}"#),
            (
                "notifications.show",
                r#"{"title":"a","body":"","at":1.5,"key":null}"#,
            ),
            (
                "notifications.show",
                r#"{"title":"a","body":"","at":5,"module":"test.two"}"#,
            ),
            (
                "jobs.fetch",
                r#"{"url":"u","key":"a","headers":{},"method":"POST"}"#,
            ),
            ("jobs.state", "{}"),
        ] {
            assert_eq!(call(name, args), Err("malformed"), "{name} {args}");
        }
    }

    #[test]
    fn an_unknown_call_is_answered_and_a_malformed_message_is_not() {
        let all = [
            permission(Capability::ClipboardWrite, &[]),
            permission(Capability::NetworkFetch, &["a.com"]),
        ];
        let (id, call) = read(r#"{"id":1,"name":"files.read","args":{}}"#, &all).unwrap();
        assert_eq!((id, call.err()), (1, Some("unknown")));
        for message in [
            "",
            "pong",
            "{}",
            r#"{"id":-1,"name":"clipboard.writeText","args":{"text":"hi"}}"#,
            r#"{"id":1,"name":"clipboard.writeText","args":{"text":1}}"#,
            r#"{"id":1,"name":"clipboard.writeText","args":{"text":"hi","instance":2}}"#,
            r#"{"id":1,"name":"clipboard.writeText","args":{"text":"hi"},"instance":2}"#,
            r#"{"id":1,"name":"network.fetch","args":{"url":"https://a.com/"}}"#,
        ] {
            assert_eq!(read(message, &all).err(), Some("malformed"), "{message}");
        }
    }
}
