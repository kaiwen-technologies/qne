//! A durable job queue and a transactional outbox in the profile database.
//!
//! Delivery is at least once. A local effect written through [`outbox::deliver_next`] commits
//! together with its delivery record, so it applies once. An external side effect can repeat
//! after a crash and needs a provider idempotency key or reconciliation.
//!
//! Only references are stored: `payload_ref` and `checkpoint` must never carry user content or
//! secrets.

mod clock;
pub mod outbox;
mod purge;
mod queue;
mod retry;
pub mod worker;

use qne_storage::Schema;

pub use clock::{Clock, SystemClock};
pub use purge::purge;
pub use queue::{JobId, JobRecord, JobState, Lease, MAX_OPEN_JOBS, NewJob, claim, enqueue, get};
pub use queue::{acknowledge_cancel, cancel, checkpoint, complete, fail, heartbeat};
pub use queue::{
    enqueue_at, network_restored, pause, recover_expired, release, remove, remove_module, resume,
};
pub use retry::{Backoff, ErrorClass};

/// Pass this to the database so the tables exist.
pub const SCHEMA: Schema = Schema {
    owner: "jobs",
    migrations: &[
        include_str!("schema_v1.sql"),
        include_str!("schema_v2.sql"),
        include_str!("schema_v3.sql"),
        include_str!("schema_v4.sql"),
    ],
};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Storage(#[from] qne_storage::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("no such job or delivery")]
    NotFound,
    #[error("the job is not in a state that allows this")]
    InvalidState,
    #[error("the job with this key is still being cancelled; enqueue again when it has stopped")]
    CancelPending(JobId),
    #[error("the module has too many jobs that have not ended")]
    TooMany,
    #[error("the lease is no longer held")]
    LeaseLost,
}
