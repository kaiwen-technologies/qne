//! The user's own words for dictation, for the interface.

use std::sync::Arc;

use qne_dictation::{Error, Style, Word};
use qne_storage::Database;
use tauri::State;

use crate::storage::Storage;

fn with<T>(
    storage: &Storage,
    operation: impl FnOnce(&Database) -> Result<T, Error>,
) -> Result<T, &'static str> {
    let profile = storage.profile().ok_or("unavailable")?;
    operation(profile.database()).map_err(|error| match error {
        Error::Full => "full",
        Error::Invalid => "invalid",
        // It says nothing about the words themselves.
        error => {
            eprintln!("dictation: {error}");
            "failed"
        }
    })
}

#[tauri::command(async)]
pub fn list_words(storage: State<'_, Arc<Storage>>) -> Result<Vec<Word>, &'static str> {
    with(&storage, |database| database.read(qne_dictation::list))
}

#[tauri::command(async)]
pub fn teach_word(
    storage: State<'_, Arc<Storage>>,
    heard: String,
    written: String,
) -> Result<(), &'static str> {
    with(&storage, |database| {
        database.write(move |tx| qne_dictation::teach(tx, &heard, &written))
    })
}

#[tauri::command(async)]
pub fn forget_word(storage: State<'_, Arc<Storage>>, heard: String) -> Result<(), &'static str> {
    with(&storage, |database| {
        database.write(move |tx| qne_dictation::forget(tx, &heard))
    })
}

/// What was heard, as it is written down. `begins` says that a sentence begins here. Signs do not need
/// the user's words, so without a profile there are only signs.
#[tauri::command(async)]
pub fn write_down(
    storage: State<'_, Arc<Storage>>,
    heard: String,
    punctuation: bool,
    begins: bool,
) -> String {
    let words = with(&storage, |database| database.read(qne_dictation::words)).unwrap_or_default();
    let style = Style {
        punctuation,
        begins,
    };
    qne_dictation::write_down(&heard, &words, style)
}
