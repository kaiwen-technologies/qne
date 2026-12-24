//! Ends the process of a module that fills the memory. Its messages wait in WebView2's browser
//! process, and so does the shell's request to remove its frame. A flood therefore delays its own
//! end, and only the host, which is not part of that queue, can act in time.
#![allow(unsafe_code)]

use std::{
    collections::BTreeSet,
    mem::size_of,
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use tauri::{AppHandle, Manager as _, Runtime, WebviewWindow};
use webview2_com::{
    GetProcessExtendedInfosCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_FRAME_KIND, COREWEBVIEW2_FRAME_KIND_MAIN_FRAME, COREWEBVIEW2_PROCESS_KIND,
        COREWEBVIEW2_PROCESS_KIND_RENDERER, ICoreWebView2Environment13, ICoreWebView2FrameInfo2,
        ICoreWebView2ProcessExtendedInfoCollection,
    },
};
use windows::{
    Win32::{
        Foundation::{CloseHandle, HANDLE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            },
            ProcessStatus::{
                GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
            },
            Threading::{
                OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
                PROCESS_TERMINATE, TerminateProcess, WaitForSingleObject,
            },
        },
    },
    core::Interface as _,
};

use crate::modules::{self, Modules};

const INTERVAL: Duration = Duration::from_millis(250);
/// How much the browser process may grow while a module is open. Working off a backlog takes
/// seconds, and Qne does not react meanwhile.
const MAX_BROWSER_GROWTH: usize = 256 << 20;
const MAX_MODULE: usize = 1 << 30;

/// The WebView2 processes that are not a module's.
#[derive(Default)]
pub struct Guard(Mutex<Processes>);

#[derive(Default)]
struct Processes {
    browser: u32,
    /// The shell's renderer and the helpers. Empty until WebView2 has told them.
    own: BTreeSet<u32>,
}

impl Guard {
    fn lock(&self) -> MutexGuard<'_, Processes> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn diag(text: &str) {
    use std::io::Write as _;
    if let Some(path) = std::env::var_os("QNE_DIAG_LOG")
        && let Ok(mut file) = std::fs::File::options()
            .create(true)
            .append(true)
            .open(path)
    {
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
        let _ = writeln!(
            file,
            "{} {text}",
            now.map_or(0, |n| n.as_millis() % 1_000_000)
        );
    }
}

pub fn mode(name: &str) -> bool {
    std::env::var("QNE_DIAG").is_ok_and(|mode| mode == name)
}

/// Only the synchronous list.
pub fn infos<R: Runtime>(window: &WebviewWindow<R>) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2Environment8;
    let _ = window.with_webview(|webview| unsafe {
        diag("infos: start");
        let result = (|| {
            let environment: ICoreWebView2Environment8 = webview.environment().cast()?;
            let list = environment.GetProcessInfos()?;
            let mut count = 0;
            list.Count(&mut count)?;
            let mut text = String::new();
            for index in 0..count {
                let info = list.GetValueAtIndex(index)?;
                let (mut id, mut kind) = (0, COREWEBVIEW2_PROCESS_KIND::default());
                info.ProcessId(&mut id)?;
                info.Kind(&mut kind)?;
                text += &format!(" {id}:{}", kind.0);
            }
            windows::core::Result::Ok(text)
        })();
        diag(&format!("infos: {result:?}"));
    });
}

/// Asks WebView2 which processes are Qne's own. The answer comes later, and has to be asked for
/// before a module can delay it.
pub fn refresh<R: Runtime>(window: &WebviewWindow<R>) {
    let app = window.app_handle().clone();
    diag("refresh: called");
    let asked = window.with_webview(move |webview| {
        diag("refresh: on the window thread");
        // SAFETY: called on the window's thread with a live controller and environment.
        let asked = unsafe {
            (|| {
                let mut browser = 0;
                let core = webview.controller().CoreWebView2()?;
                core.BrowserProcessId(&mut browser)?;
                let environment: ICoreWebView2Environment13 = webview.environment().cast()?;
                let answer = GetProcessExtendedInfosCompletedHandler::create(Box::new(
                    move |result, list| {
                        diag(&format!("refresh: answered {result:?}"));
                        result?;
                        if let Some(list) = list {
                            let own = own_processes(&list);
                            diag(&format!("refresh: own {own:?}"));
                            let own = own?;
                            *app.state::<Guard>().lock() = Processes { browser, own };
                        }
                        Ok(())
                    },
                ));
                environment.GetProcessExtendedInfos(&answer)
            })()
        };
        diag(&format!("refresh: asked {asked:?}"));
        if let Err(error) = asked {
            eprintln!("module memory is not limited: {error}");
        }
    });
    if let Err(error) = asked {
        eprintln!("module memory is not limited: {error}");
    }
}

/// Everything except renderers without a main frame. Those are a module's, or spare.
///
/// # Safety
/// Must be called on the thread that owns `list`.
unsafe fn own_processes(
    list: &ICoreWebView2ProcessExtendedInfoCollection,
) -> windows::core::Result<BTreeSet<u32>> {
    let mut own = BTreeSet::new();
    let mut count = 0;
    // SAFETY: the caller is on the right thread, and all pointers are to live locals.
    unsafe {
        list.Count(&mut count)?;
        for index in 0..count {
            let process = list.GetValueAtIndex(index)?;
            let info = process.ProcessInfo()?;
            let (mut id, mut kind) = (0, COREWEBVIEW2_PROCESS_KIND::default());
            info.ProcessId(&mut id)?;
            info.Kind(&mut kind)?;
            let mut is_own = kind != COREWEBVIEW2_PROCESS_KIND_RENDERER;
            let frames = process.AssociatedFrameInfos()?.GetIterator()?;
            let mut more = Default::default();
            frames.HasCurrent(&mut more)?;
            while more.as_bool() {
                let mut kind = COREWEBVIEW2_FRAME_KIND::default();
                let frame: ICoreWebView2FrameInfo2 = frames.GetCurrent()?.cast()?;
                frame.FrameKind(&mut kind)?;
                is_own |= kind == COREWEBVIEW2_FRAME_KIND_MAIN_FRAME;
                frames.MoveNext(&mut more)?;
            }
            if is_own {
                own.insert(u32::try_from(id).unwrap_or_default());
            }
        }
    }
    Ok(own)
}

/// Watches until `instance` is closed.
pub fn watch<R: Runtime>(app: AppHandle<R>, instance: u64) {
    thread::spawn(move || {
        let mut start = None;
        while app.state::<Modules>().is_current(instance) {
            let (browser, own) = {
                let processes = app.state::<Guard>().inner().lock();
                (processes.browser, processes.own.clone())
            };
            // Without the answer nobody knows which process may be ended.
            if !own.is_empty() {
                let mut modules = children(browser);
                modules.retain(|id| !own.contains(id));
                let used = private_memory(browser);
                let flooded = used.saturating_sub(*start.get_or_insert(used)) > MAX_BROWSER_GROWTH;
                // One that is still ending after its module was closed counts as well. It cannot be
                // told from a spare process that WebView2 has given to this module.
                if flooded || modules.iter().any(|&id| private_memory(id) > MAX_MODULE) {
                    diag(&format!("guard: ends {modules:?}, browser {used}"));
                    modules.into_iter().for_each(end);
                    diag("guard: ended");
                    modules::overloaded(&app, instance);
                    return;
                }
            }
            thread::sleep(INTERVAL);
        }
    });
}

/// A process handle that is closed when dropped.
struct Handle(HANDLE);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: the handle is open and owned by this value.
        let _ = unsafe { CloseHandle(self.0) };
    }
}

fn children(parent: u32) -> Vec<u32> {
    let mut found = Vec::new();
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    // SAFETY: `entry` is live and knows its size; the snapshot is closed by `Handle`.
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else {
            return found;
        };
        let snapshot = Handle(snapshot);
        let mut next = Process32FirstW(snapshot.0, &mut entry);
        while next.is_ok() {
            if entry.th32ParentProcessID == parent {
                found.push(entry.th32ProcessID);
            }
            next = Process32NextW(snapshot.0, &mut entry);
        }
    }
    found
}

/// Zero for a process that is gone.
fn private_memory(id: u32) -> usize {
    let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
    // SAFETY: Windows writes at most `size` bytes to `counters`, whose first part is the type that
    // the function names.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id) else {
            return 0;
        };
        let process = Handle(process);
        let counters = (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>();
        if GetProcessMemoryInfo(process.0, counters, size).is_err() {
            return 0;
        }
    }
    counters.PrivateUsage
}

fn end(id: u32) {
    // SAFETY: the handle is valid until `Handle` closes it.
    let ended = unsafe {
        OpenProcess(PROCESS_TERMINATE | PROCESS_SYNCHRONIZE, false, id).and_then(|process| {
            let process = Handle(process);
            TerminateProcess(process.0, 1)?;
            // Giving back much memory takes a moment.
            WaitForSingleObject(process.0, 2000);
            Ok(())
        })
    };
    if let Err(error) = ended {
        eprintln!("a module's process could not be ended: {error}");
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::process::{Command, Stdio, id};

    use super::*;

    #[test]
    fn a_child_process_is_found_measured_and_ended() {
        let mut child = Command::new("cmd")
            .args(["/c", "pause"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        assert!(children(id()).contains(&child.id()));
        assert!(private_memory(child.id()) > 0);
        assert!(private_memory(id()) > 0);
        end(child.id());
        assert_eq!(child.wait().unwrap().code(), Some(1));
        assert!(!children(id()).contains(&child.id()));
    }
}
