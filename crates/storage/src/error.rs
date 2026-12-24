use std::io;

/// Messages never contain keys, passphrases or row values.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the key was rejected, or the file is not an intact encrypted database")]
    KeyRejected,
    #[error("the linked SQLite has no encryption support")]
    EncryptionUnavailable,
    #[error("schema `{owner}` is at version {found}, newer than this build supports ({supported})")]
    NewerSchema {
        owner: String,
        found: u32,
        supported: u32,
    },
    #[error("a database or profile already exists there")]
    AlreadyExists,
    #[error("there is profile data here but no CURRENT file; nothing was changed")]
    OrphanedData,
    #[error("CURRENT does not name a generation; restore from a backup")]
    DamagedPointer,
    #[error("the change could neither be finished nor undone; it takes effect at the next open")]
    PublicationPending,
    #[error("the recovery file is damaged or missing; repair it before backing up")]
    RecoveryDamaged,
    #[error("the source has a write-ahead log or journal, so it is not a finished backup")]
    SourceNotSelfContained,
    #[error("a migration left a foreign key pointing at nothing and was rolled back")]
    ForeignKeyViolation,
    #[error("no database or profile exists there")]
    NotFound,
    #[error("the profile is open elsewhere")]
    InUse,
    #[error("the operating system could not unprotect the key; recover with the passphrase")]
    OsKeyUnavailable,
    #[error("the passphrase is wrong or the recovery file was altered")]
    RecoveryFailed,
    #[error("the recovery file is malformed or uses an unsupported format")]
    BadEnvelope,
    #[error("the passphrase is empty")]
    EmptyPassphrase,
    #[error("the database was too busy to take a backup")]
    BackupBusy,
    #[error("the database failed its integrity check")]
    IntegrityCheckFailed,
    #[error("the write operation panicked and was rolled back")]
    WritePanicked,
    #[error("the writer thread has stopped")]
    WriterStopped,
    #[error("the system random generator failed")]
    Random,
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error(transparent)]
    Io(#[from] io::Error),
}
