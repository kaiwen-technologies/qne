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
        System::Threading::{CreateEventW, INFINITE, SetEvent, WaitForSingleObject},
    },
    core::HSTRING,
};

/// How long a second Qne waits for the first, which may just be closing.
const PATIENCE: Duration = Duration::from_secs(2);

/// Windows frees the lock when the process ends, however it ends.
pub struct Claim {
    _lock: File,
    called: OwnedHandle,
}

impl Claim {
    /// None if another Qne uses `directory`. That one is then asked to show its window.
    pub fn new(directory: &Path) -> io::Result<Option<Self>> {
        fs::create_dir_all(directory)?;
        let lock = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(directory.join("qne.lock"))?;
        let mut hasher = DefaultHasher::new();
        directory.canonicalize()?.hash(&mut hasher);
        let name = HSTRING::from(format!("Local\\qne-{:016x}", hasher.finish()));
        // SAFETY: the name outlives the call, and the new handle is owned by nothing else.
        let called = unsafe {
            let event = CreateEventW(None, false, false, &name)?;
            OwnedHandle::from_raw_handle(event.0)
        };
        let start = Instant::now();
        let mut asked = false;
        loop {
            match lock.try_lock() {
                Ok(()) => {
                    return Ok(Some(Self {
                        _lock: lock,
                        called,
                    }));
                }
                Err(TryLockError::WouldBlock) if start.elapsed() > PATIENCE => return Ok(None),
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(error)) => return Err(error),
            }
            if !asked {
                // SAFETY: the handle is open.
                unsafe { SetEvent(HANDLE(called.as_raw_handle())) }?;
                asked = true;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    fn wait(&self) -> bool {
        // SAFETY: the handle is open.
        unsafe {
            WaitForSingleObject(HANDLE(self.called.as_raw_handle()), INFINITE) == WAIT_OBJECT_0
        }
    }

    /// Holds the claim until the process ends, and shows the window whenever Qne is started again.
    pub fn hold<R: Runtime>(self, app: AppHandle<R>) {
        thread::spawn(move || {
            while self.wait() {
                if let Some(window) = app.get_webview_window("main") {
                    let _ = window.unminimize();
                    let _ = window.set_focus();
                }
            }
            // Without its event Qne still needs the lock.
            loop {
                thread::park();
            }
        });
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn a_folder_has_one_claim_and_the_second_calls_the_first() {
        let (one, two) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let first = Claim::new(one.path()).unwrap().unwrap();
        assert!(Claim::new(two.path()).unwrap().is_some());
        assert!(Claim::new(one.path()).unwrap().is_none());
        assert!(first.wait());
        drop(first);
        assert!(Claim::new(one.path()).unwrap().is_some());
    }

    #[test]
    fn a_new_start_waits_for_one_that_is_closing() {
        let directory = tempfile::tempdir().unwrap();
        let first = Claim::new(directory.path()).unwrap().unwrap();
        let closing = thread::spawn(move || {
            thread::sleep(Duration::from_millis(300));
            drop(first);
        });
        assert!(Claim::new(directory.path()).unwrap().is_some());
        closing.join().unwrap();
    }
}
