//! Unit tests live inside the crate so that the failpoints exist only in the
//! test build. Keys are generated at run time.

mod app;
mod archive;
mod crash;
mod kit;
mod resolve;
mod review;
mod store;
mod trust;
mod vectors;

pub(crate) mod failpoints {
    use std::{cell::RefCell, io};

    /// Every place where a crash or a failed write is injected.
    pub(crate) const STEPS: &[&str] = &[
        "write.before-rename",
        "install.staging",
        "install.copied",
        "install.extracting",
        "install.verified",
        "install.moved",
        "hook.mid-migrate",
        "install.migrated",
        "install.activated",
        "install.cleaned",
        "abort.restored",
        "abort.discarded",
        "confirm.journal",
        "confirm.marked",
        "confirm.discarded",
        "rollback.journal",
        "rollback.restored",
        "rollback.activated",
        "rollback.discarded",
        "uninstall.journal",
        "uninstall.retained",
        "uninstall.deactivated",
        "delete.marked",
        "delete.discarded",
        "delete.data",
        "record.quarantined",
        "restore.journal",
        "restore.dropping",
        "abandon.marked",
        "restore.preserved",
        "restore.kept",
        "restore.restored",
        "restore.recorded",
        "trust.saved",
    ];

    #[derive(Clone, Copy, PartialEq)]
    pub(crate) enum Action {
        /// Kill the process: no destructors, no cleanup.
        Abort,
        /// Return "disk full" once.
        Fail,
    }

    type Armed = Option<(String, usize, Action)>;

    thread_local! {
        static ARMED: RefCell<Armed> = const { RefCell::new(None) };
    }

    /// Triggers on the `nth` time (from 1) this thread reaches `step`.
    pub(crate) fn arm(step: &str, nth: usize, action: Action) {
        assert!(STEPS.contains(&step), "unknown step {step}");
        ARMED.set(Some((step.to_owned(), nth, action)));
    }

    /// Whether the armed failpoint is still waiting.
    pub(crate) fn disarm() -> bool {
        ARMED.take().is_some()
    }

    pub(crate) fn hit(name: &str) -> io::Result<()> {
        assert!(STEPS.contains(&name), "unlisted step {name}");
        ARMED.with_borrow_mut(|armed| {
            let Some((step, left, action)) = armed else {
                return Ok(());
            };
            if step != name {
                return Ok(());
            }
            *left -= 1;
            if *left > 0 {
                return Ok(());
            }
            if *action == Action::Abort {
                std::process::abort();
            }
            *armed = None;
            Err(io::Error::from(io::ErrorKind::StorageFull))
        })
    }
}
