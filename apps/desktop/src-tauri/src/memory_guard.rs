//! Ends the process of a module that fills the memory, blocks the window, or outlives its module.
//! Messages wait in WebView2's browser process, and so does the shell's request to remove the
//! frame. A flood therefore delays its own end, and only the host, which is not part of that queue,
//! can act.
#![allow(unsafe_code)]

use std::{
    collections::{BTreeMap, BTreeSet},
    mem::size_of,
    os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Manager as _, Runtime, WebviewWindow};
use webview2_com::{
    CallDevToolsProtocolMethodCompletedHandler,
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_PROCESS_KIND, COREWEBVIEW2_PROCESS_KIND_BROWSER,
        COREWEBVIEW2_PROCESS_KIND_RENDERER, ICoreWebView2Environment, ICoreWebView2Environment8,
    },
    ProcessInfosChangedEventHandler,
};
use windows::{
    Win32::{
        Foundation::HANDLE,
        System::{
            JobObjects::{
                AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_PRIORITY_CLASS,
                JOBOBJECT_BASIC_LIMIT_INFORMATION, JobObjectBasicLimitInformation,
                SetInformationJobObject,
            },
            ProcessStatus::{
                GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
            },
            Threading::{
                BELOW_NORMAL_PRIORITY_CLASS, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
                PROCESS_SET_QUOTA, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE, TerminateProcess,
                WaitForSingleObject,
            },
        },
    },
    core::{Interface as _, w},
};

use crate::modules::{self, Modules};

const INTERVAL: Duration = Duration::from_millis(250);
/// How much the browser process may grow within `GROWTH_WINDOW` while a module is open. Working
/// off a backlog takes seconds, and Qne does not react meanwhile.
const MAX_BROWSER_GROWTH: usize = 256 << 20;
const GROWTH_WINDOW: Duration = Duration::from_secs(30);
const MAX_MODULE: usize = 1 << 30;
/// Checks in a row without an answer from the shell's page. Counted, so that sleep does no harm.
/// On a slow machine a flood can block the window long before it fills the memory.
const MAX_SILENT: u32 = 16;
/// WebView2 normally ends the process of a closed module within this time.
const GRACE: Duration = Duration::from_secs(2);
/// How long a process keeps its normal priority. Some that lost it while they started hung.
const START: Duration = Duration::from_secs(1);

/// The processes that WebView2 reports. Holding a handle keeps Windows from giving a process's
/// number to another program.
#[derive(Default)]
pub struct Guard(Mutex<Processes>);

#[derive(Default)]
struct Processes {
    browser: Option<(u32, Process)>,
    /// Never ended.
    shell: BTreeSet<u32>,
    /// All other renderers, and the opening of a module that each one is for.
    renderers: BTreeMap<u32, (Process, Option<u64>)>,
}

impl Guard {
    /// Whether a process of an open module, or of one just closed, still runs.
    pub fn has_modules(&self) -> bool {
        (self.lock().renderers.values()).any(|(_, owner)| owner.is_some())
    }

    /// Ends what still runs for modules, because the window is gone, and forgets the rest.
    pub fn end_all(&self) {
        let all = std::mem::take(&mut *self.lock());
        let modules = (all.renderers.values()).filter(|(_, owner)| owner.is_some());
        modules.for_each(|(process, _)| process.end());
    }

    fn lock(&self) -> MutexGuard<'_, Processes> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Processes {
    /// `newest` is the opening that a new renderer is for.
    fn update(&mut self, browser: u32, renderers: &BTreeSet<u32>, newest: Option<u64>) {
        if self.browser.as_ref().is_none_or(|(id, _)| *id != browser) {
            self.browser = Process::open(browser).map(|process| (browser, process));
        }
        self.shell.retain(|id| renderers.contains(id));
        self.renderers.retain(|id, _| renderers.contains(id));
        for &id in renderers {
            if !self.shell.contains(&id)
                && !self.renderers.contains_key(&id)
                && let Some(process) = Process::open(id)
            {
                self.renderers.insert(id, (process, None));
            }
        }
        // Without an open module it is a spare one, which the next module may get.
        for (_, owner) in self.renderers.values_mut() {
            if owner.is_none() && newest.is_some() {
                *owner = newest;
            }
        }
    }

    /// Called when the shell's page starts to load and when it has loaded. It may get another
    /// process then, which nothing tells from a module's. So none of them is ended any more.
    fn spare_all(&mut self) {
        self.shell.extend(self.renderers.keys());
        self.renderers.clear();
    }

    fn of(&self, instance: u64) -> Vec<Process> {
        (self.renderers.values())
            .filter(|(_, owner)| *owner == Some(instance))
            .map(|(process, _)| process.clone())
            .collect()
    }
}

/// Starts to follow WebView2's processes.
pub fn install(window: &WebviewWindow) -> tauri::Result<()> {
    let app = window.app_handle().clone();
    window.with_webview(move |webview| {
        let changed = ProcessInfosChangedEventHandler::create(Box::new(move |environment, _| {
            if let Some(environment) = environment {
                update(&app, &environment)?;
            }
            Ok(())
        }));
        let mut token = 0;
        let environment = webview.environment().cast::<ICoreWebView2Environment8>();
        // SAFETY: called on the window's thread with a live environment, which keeps the handler.
        let added =
            environment.and_then(|e| unsafe { e.add_ProcessInfosChanged(&changed, &mut token) });
        if let Err(error) = added {
            eprintln!("WebView2 does not report its processes: {error}");
        }
    })
}

/// Asks WebView2 for its processes now. False if it does not tell, and then no module may run.
/// Must be called on the window's thread.
fn refresh<R: Runtime>(window: &WebviewWindow<R>) -> bool {
    let app = window.app_handle().clone();
    let known = Arc::new(Mutex::new(false));
    let result = Arc::clone(&known);
    let asked = window.with_webview(move |webview| match update(&app, &webview.environment()) {
        Ok(()) => *result.lock().unwrap_or_else(PoisonError::into_inner) = true,
        Err(error) => eprintln!("WebView2 does not report its processes: {error}"),
    });
    asked.is_ok() && *known.lock().unwrap_or_else(PoisonError::into_inner)
}

fn update<R: Runtime>(
    app: &AppHandle<R>,
    environment: &ICoreWebView2Environment,
) -> windows::core::Result<()> {
    let mut browser = 0;
    let mut renderers = BTreeSet::new();
    let mut count = 0;
    // SAFETY: all callers are on the window's thread, and all pointers are to live locals.
    unsafe {
        let list = environment
            .cast::<ICoreWebView2Environment8>()?
            .GetProcessInfos()?;
        list.Count(&mut count)?;
        for index in 0..count {
            let info = list.GetValueAtIndex(index)?;
            let (mut id, mut kind) = (0, COREWEBVIEW2_PROCESS_KIND::default());
            info.ProcessId(&mut id)?;
            info.Kind(&mut kind)?;
            let id = u32::try_from(id).unwrap_or_default();
            match kind {
                COREWEBVIEW2_PROCESS_KIND_BROWSER => browser = id,
                COREWEBVIEW2_PROCESS_KIND_RENDERER => {
                    renderers.insert(id);
                }
                _ => {}
            }
        }
    }
    let newest = app.state::<Modules>().newest();
    app.state::<Guard>()
        .lock()
        .update(browser, &renderers, newest);
    Ok(())
}

/// Must be called whenever the shell's page starts to load and when it has loaded.
pub fn spare_all<R: Runtime>(window: &WebviewWindow<R>) {
    refresh(window);
    window.state::<Guard>().lock().spare_all();
}

/// Watches the opening `instance` until its process has ended. False if that is not possible.
/// Must be called on the window's thread, before the module can start.
pub fn watch<R: Runtime>(window: &WebviewWindow<R>, instance: u64) -> bool {
    let (app, shell) = (window.app_handle().clone(), window.clone());
    if !refresh(window) {
        return false;
    }
    let browser = (app.state::<Guard>().lock().browser.as_ref()).map(|(_, b)| b.clone());
    let Some(browser) = browser else {
        return false;
    };
    let processes = move |app: &AppHandle<R>| app.state::<Guard>().lock().of(instance);
    thread::spawn(move || {
        let (mut since, mut before) = (Instant::now(), browser.private_memory());
        let answered = Arc::new(AtomicBool::new(true));
        let mut silent = 0;
        let mut yielded: Vec<Process> = Vec::new();
        while app.state::<Modules>().is_current(instance) {
            silent += 1;
            // The question takes the same way as the user's input, and waits behind the same queue.
            // Asked every time, because a single answer can get lost.
            if answered.swap(false, Ordering::Relaxed) {
                silent = 0;
            }
            ask(&shell, Arc::clone(&answered));
            let used = browser.private_memory();
            let modules = processes(&app);
            for process in modules.iter().filter(|m| m.seen.elapsed() >= START) {
                // Tried once for each process.
                if yielded
                    .iter()
                    .any(|y| Arc::ptr_eq(&y.handle, &process.handle))
                {
                    continue;
                }
                yielded.push(process.clone());
                if let Err(error) = process.yield_to_qne() {
                    eprintln!("a module keeps its normal priority: {error}");
                }
            }
            // Without a process to end, closing the module would change nothing.
            if !modules.is_empty()
                && (silent >= MAX_SILENT
                    || used.saturating_sub(before) > MAX_BROWSER_GROWTH
                    || modules.iter().any(|m| m.private_memory() > MAX_MODULE))
            {
                modules.iter().for_each(Process::end);
                modules::overloaded(&app, instance);
                return;
            }
            if since.elapsed() > GROWTH_WINDOW {
                (since, before) = (Instant::now(), used);
            }
            thread::sleep(INTERVAL);
        }
        thread::sleep(GRACE);
        // Whatever still runs hangs, or its end is stuck behind its own messages.
        processes(&app).iter().for_each(Process::end);
    });
    true
}

/// Sets `answered` once the shell's page has run a script. Not with `eval`: WebView2 counts that as
/// input of the user, and the shell could no longer tell whether a module may write the clipboard.
fn ask<R: Runtime>(shell: &WebviewWindow<R>, answered: Arc<AtomicBool>) {
    let _ = shell.with_webview(move |webview| {
        let handler =
            CallDevToolsProtocolMethodCompletedHandler::create(Box::new(move |result, _| {
                if result.is_ok() {
                    answered.store(true, Ordering::Relaxed);
                }
                Ok(())
            }));
        // SAFETY: called on the window's thread with a live controller, which keeps the handler.
        let asked = unsafe {
            webview.controller().CoreWebView2().and_then(|view| {
                let (method, script) = (w!("Runtime.evaluate"), w!(r#"{"expression":"0"}"#));
                view.CallDevToolsProtocolMethod(method, script, &handler)
            })
        };
        if let Err(error) = asked {
            eprintln!("the shell's page could not be asked: {error}");
        }
    });
}

#[derive(Clone)]
struct Process {
    handle: Arc<OwnedHandle>,
    seen: Instant,
}

impl Process {
    fn open(id: u32) -> Option<Self> {
        let rights = PROCESS_QUERY_LIMITED_INFORMATION
            | PROCESS_TERMINATE
            | PROCESS_SYNCHRONIZE
            | PROCESS_SET_QUOTA;
        // SAFETY: the new handle is owned by nothing else.
        let handle =
            unsafe { OwnedHandle::from_raw_handle(OpenProcess(rights, false, id).ok()?.0) };
        Some(Self {
            handle: Arc::new(handle),
            seen: Instant::now(),
        })
    }

    fn handle(&self) -> HANDLE {
        HANDLE(self.handle.as_raw_handle())
    }

    /// Lets Qne and WebView2 go first when the processor is busy. A job object, because the browser
    /// process sets the priority of its renderers again and again, and a job overrules it.
    fn yield_to_qne(&self) -> windows::core::Result<()> {
        let limits = JOBOBJECT_BASIC_LIMIT_INFORMATION {
            LimitFlags: JOB_OBJECT_LIMIT_PRIORITY_CLASS,
            PriorityClass: BELOW_NORMAL_PRIORITY_CLASS.0,
            ..Default::default()
        };
        let size = size_of::<JOBOBJECT_BASIC_LIMIT_INFORMATION>() as u32;
        // SAFETY: both handles are open, and Windows reads `size` bytes from `limits`. The job lives
        // on after its handle is closed, for as long as it has a process.
        unsafe {
            let job = OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0);
            let job = HANDLE(job.as_raw_handle());
            SetInformationJobObject(
                job,
                JobObjectBasicLimitInformation,
                (&raw const limits).cast(),
                size,
            )?;
            AssignProcessToJobObject(job, self.handle())
        }
    }

    /// Zero for a process that has ended.
    fn private_memory(&self) -> usize {
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        let size = size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        // SAFETY: the handle is open, and Windows writes at most `size` bytes to `counters`, whose
        // first part is the type that the function names.
        let read = unsafe {
            let counters = (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>();
            GetProcessMemoryInfo(self.handle(), counters, size)
        };
        read.map_or(0, |()| counters.PrivateUsage)
    }

    fn end(&self) {
        // SAFETY: the handle is open.
        unsafe {
            // Fails if it has already ended.
            if TerminateProcess(self.handle(), 1).is_ok() {
                // Giving back much memory takes a moment.
                WaitForSingleObject(self.handle(), 2000);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::process::{Child, Command, Stdio};

    use windows::Win32::System::Threading::GetPriorityClass;

    use super::*;

    fn child() -> Child {
        Command::new("cmd")
            .args(["/c", "pause"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap()
    }

    #[test]
    fn a_process_is_measured_and_ended() {
        let mut child = child();
        let process = Process::open(child.id()).unwrap();
        assert!(process.private_memory() > 0);
        process.yield_to_qne().unwrap();
        // SAFETY: the handle is open.
        let priority = unsafe { GetPriorityClass(process.handle()) };
        assert_eq!(priority, BELOW_NORMAL_PRIORITY_CLASS.0);
        process.end();
        assert_eq!(child.wait().unwrap().code(), Some(1));
        process.end();
    }

    #[test]
    fn only_a_modules_own_renderers_are_its_processes() {
        let mut children: Vec<_> = (0..5).map(|_| child()).collect();
        let [browser, shell, spare, one, two] = children
            .iter()
            .map(Child::id)
            .collect::<Vec<_>>()
            .try_into()
            .unwrap();
        let mut processes = Processes::default();
        let owned = |processes: &Processes, instance| -> Vec<u32> {
            (processes.renderers.iter())
                .filter(|(_, (_, owner))| *owner == Some(instance))
                .map(|(id, _)| *id)
                .collect()
        };
        processes.update(browser, &[shell].into(), None);
        processes.spare_all();
        processes.update(browser, &[shell, spare].into(), None);
        assert!(processes.of(1).is_empty());

        processes.update(browser, &[shell, spare].into(), Some(1));
        assert_eq!(owned(&processes, 1), [spare], "it may get the spare one");
        processes.update(browser, &[shell, spare, one].into(), Some(1));
        assert_eq!(processes.of(1).len(), 2);

        // The first module has been closed, but its process is still there.
        processes.update(browser, &[shell, one, two].into(), Some(2));
        assert_eq!(owned(&processes, 1), [one]);
        assert_eq!(owned(&processes, 2), [two]);
        // The shell may have moved to any of them by a reload.
        processes.spare_all();
        assert!(processes.of(1).is_empty() && processes.of(2).is_empty());
        processes.update(browser, &[shell, one, two].into(), Some(3));
        assert!(processes.of(3).is_empty());
        for child in &mut children {
            child.kill().unwrap();
            child.wait().unwrap();
        }
    }
}
