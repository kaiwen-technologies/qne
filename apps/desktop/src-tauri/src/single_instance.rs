//! One Qne per data folder. Two would overwrite each other's settings and module store.
#![allow(unsafe_code)]

use std::{
    fs::{self, File, TryLockError},
    hash::{DefaultHasher, Hash as _, Hasher as _},
    io,
    os::windows::io::{AsRawHandle as _, FromRawHandle as _, OwnedHandle},
    path::Path,
    thread,
    time::{Duration, Instant},
};

use tauri::{AppHandle, Manager as _, Runtime};
use windows::{
    Win32::{
        Foundation::{HANDLE, WAIT_OBJECT_0},
        Globalization::GetUserDefaultUILanguage,
        System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
        UI::WindowsAndMessaging::{MB_ICONINFORMATION, MB_SETFOREGROUND, MessageBoxW},
    },
    core::{HSTRING, h},
};

const LANG_TURKISH: u32 = 0x1f;
/// How long a second Qne waits for the first, which may be busy, or just closing.
const PATIENCE: Duration = Duration::from_secs(5);

/// Windows frees the lock when the process ends, however it ends.
pub struct Claim {
    _lock: File,
    called: Event,
    shown: Event,
}

#[derive(Debug, PartialEq)]
pub enum Other {
    /// It shows its window now.
    Shown,
    /// It hangs, or belongs to another Windows session.
    Silent,
}

impl Claim {
    /// If another Qne uses `directory`, asks that one to show its window.
    pub fn new(directory: &Path, patience: Duration) -> io::Result<Result<Self, Other>> {
        fs::create_dir_all(directory)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(directory.join("qne.lock"))?;
        let mut hasher = DefaultHasher::new();
        directory.canonicalize()?.hash(&mut hasher);
        let id = hasher.finish();
        let called = Event::new(&format!("Local\\qne-{id:016x}-called"))?;
        let shown = Event::new(&format!("Local\\qne-{id:016x}-shown"))?;
        let start = Instant::now();
        let mut asked = false;
        loop {
            match lock.try_lock() {
                Ok(()) => {
                    return Ok(Ok(Self {
                        _lock: lock,
                        called,
                        shown,
                    }));
                }
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(error)) => return Err(error),
            }
            if !asked {
                shown.wait(0); // Left over from an earlier start.
                called.set()?;
                asked = true;
            }
            if shown.wait(50) {
                return Ok(Err(Other::Shown));
            }
            if start.elapsed() > patience {
                return Ok(Err(Other::Silent));
            }
        }
    }

    /// Holds the claim until the process ends, and shows the window whenever Qne is started again.
    pub fn hold<R: Runtime>(self, app: AppHandle<R>) {
        thread::spawn(move || {
            // Moves all of it: a closure takes only the fields it names, and would free the lock.
            let claim = self;
            while claim.called.wait(INFINITE) {
                let Some(window) = app.get_webview_window("main") else {
                    continue;
                };
                let _ = window.unminimize();
                let _ = window.set_focus();
                // Asks the window's thread, so there is no answer while it hangs.
                if window.is_minimized().is_ok() {
                    let _ = claim.shown.set();
                }
            }
            // Without its event Qne still needs the lock.
            loop {
                thread::park();
            }
        });
    }
}

/// Claims `directory`, or ends this Qne.
pub fn claim_or_exit(directory: &Path) -> io::Result<Claim> {
    match Claim::new(directory, PATIENCE)? {
        Ok(claim) => Ok(claim),
        Err(other) => {
            if other == Other::Silent {
                explain();
            }
            std::process::exit(0);
        }
    }
}

fn explain() {
    // SAFETY: has no requirements.
    let language = unsafe { GetUserDefaultUILanguage() };
    // The low ten bits name the language without its region.
    let text = if u32::from(language) & 0x3ff == LANG_TURKISH {
        h!(
            "Qne zaten açık, ama yanıt vermiyor. Biraz bekle ya da Görev Yöneticisi'nden kapatıp yeniden aç."
        )
    } else {
        h!(
            "Qne is already open but does not respond. Wait a moment, or end it in Task Manager and start it again."
        )
    };
    // SAFETY: both texts are constants.
    unsafe { MessageBoxW(None, text, h!("Qne"), MB_ICONINFORMATION | MB_SETFOREGROUND) };
}

/// Set by one process and seen once by another.
struct Event(OwnedHandle);

impl Event {
    fn new(name: &str) -> io::Result<Self> {
        // SAFETY: the name outlives the call, and the new handle is owned by nothing else.
        unsafe {
            let event = CreateEventW(None, false, false, &HSTRING::from(name))?;
            Ok(Self(OwnedHandle::from_raw_handle(event.0)))
        }
    }

    fn set(&self) -> io::Result<()> {
        // SAFETY: the handle is open.
        Ok(unsafe { SetEvent(HANDLE(self.0.as_raw_handle())) }?)
    }

    fn wait(&self, milliseconds: u32) -> bool {
        // SAFETY: the handle is open.
        unsafe {
            WaitForSingleObject(HANDLE(self.0.as_raw_handle()), milliseconds) == WAIT_OBJECT_0
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const SHORT: Duration = Duration::from_millis(300);

    #[test]
    fn a_folder_has_one_claim_and_the_second_calls_the_first() {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let first = Claim::new(one.path(), SHORT).unwrap().unwrap();
        assert!(Claim::new(two.path(), SHORT).unwrap().is_ok());
        let second = Claim::new(one.path(), SHORT).unwrap();
        assert_eq!(second.err(), Some(Other::Silent));
        assert!(first.called.wait(0));

        let answering = thread::spawn(move || {
            assert!(first.called.wait(10_000));
            first.shown.set().unwrap();
            first
        });
        let second = Claim::new(one.path(), Duration::from_secs(10)).unwrap();
        assert_eq!(second.err(), Some(Other::Shown));
        drop(answering.join().unwrap());
        assert!(Claim::new(one.path(), SHORT).unwrap().is_ok());
    }

    #[test]
    fn a_new_start_waits_for_one_that_is_closing() {
        let directory = tempfile::tempdir().unwrap();
        let first = Claim::new(directory.path(), SHORT).unwrap().unwrap();
        let closing = thread::spawn(move || {
            thread::sleep(SHORT);
            drop(first);
        });
        let second = Claim::new(directory.path(), Duration::from_secs(10)).unwrap();
        assert!(second.is_ok());
        closing.join().unwrap();
    }
}
