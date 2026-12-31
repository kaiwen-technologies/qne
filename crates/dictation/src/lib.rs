//! How dictated words are written down. The speech model gives small letters without punctuation.
//!
//! The user's own words are in the encrypted database of the profile. Functions that change them
//! expect to run inside [`qne_storage::Database::write`].

mod numbers;
mod write;

use std::collections::HashMap;

use qne_storage::Schema;
use rusqlite::{Connection, Transaction, params};
use serde::Serialize;

pub use write::{Style, write_down};

/// Pass this to the database so the table exists.
pub const SCHEMA: Schema = Schema {
    owner: "dictation",
    migrations: &[include_str!("schema_v1.sql")],
};

pub const MAX_WORDS: i64 = 1000;
/// In Unicode characters.
pub const MAX_LENGTH: usize = 100;
/// Words of speech that one entry can replace.
pub const MAX_HEARD: usize = 6;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Storage(#[from] qne_storage::Error),
    #[error(transparent)]
    Sqlite(#[from] rusqlite::Error),
    #[error("there are too many words")]
    Full,
    #[error("a word is empty, too long, or has characters that nobody can say or see")]
    Invalid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Word {
    /// What the model writes when the user says it.
    pub heard: String,
    pub written: String,
}

/// The user's words by what has to be heard.
#[derive(Debug, Default)]
pub struct Words(HashMap<String, String>);

/// The same for words that differ only in case. The capitals of i and ı are those of Turkish, where
/// "sinir" and "sınır" are two words.
fn sought(text: &str) -> String {
    let words: Vec<String> = text
        .split_whitespace()
        .map(|word| word.replace('İ', "i").replace('I', "ı").to_lowercase())
        .collect();
    words.join(" ")
}

pub fn list(connection: &Connection) -> Result<Vec<Word>, Error> {
    let mut statement =
        connection.prepare("SELECT heard, written FROM dictation_word ORDER BY sought")?;
    let words = statement.query_map([], |row| {
        Ok(Word {
            heard: row.get(0)?,
            written: row.get(1)?,
        })
    })?;
    Ok(words.collect::<Result<_, _>>()?)
}

/// For [`write_down`].
pub fn words(connection: &Connection) -> Result<Words, Error> {
    Ok(Words::new(list(connection)?))
}

impl Words {
    fn new(list: Vec<Word>) -> Self {
        let mut words = HashMap::new();
        // An I may also be the capital of an English i, unless that is another word of the user.
        for Word { heard, written } in list.iter().filter(|word| word.heard.contains('I')) {
            words.insert(sought(&heard.replace('I', "i")), written.clone());
        }
        for Word { heard, written } in list {
            words.insert(sought(&heard), written);
        }
        Self(words)
    }
}

/// Teaches a word, or changes what is written for it.
pub fn teach(tx: &Transaction<'_>, heard: &str, written: &str) -> Result<(), Error> {
    let (heard, written) = (heard.trim(), written.trim());
    let fits = |text: &str| {
        !text.is_empty()
            && text.chars().count() <= MAX_LENGTH
            && !text.chars().any(char::is_control)
    };
    let sought = sought(heard);
    let count = sought.split(' ').count();
    if !fits(heard) || !fits(written) || count > MAX_HEARD {
        return Err(Error::Invalid);
    }
    let others: i64 = tx.query_row(
        "SELECT count(*) FROM dictation_word WHERE sought <> ?1",
        [&sought],
        |row| row.get(0),
    )?;
    if others >= MAX_WORDS {
        return Err(Error::Full);
    }
    tx.execute(
        "INSERT INTO dictation_word (sought, heard, written) VALUES (?1, ?2, ?3)
         ON CONFLICT (sought) DO UPDATE SET heard = ?2, written = ?3",
        params![sought, heard, written],
    )?;
    Ok(())
}

pub fn forget(tx: &Transaction<'_>, heard: &str) -> Result<(), Error> {
    tx.execute(
        "DELETE FROM dictation_word WHERE sought = ?1",
        [sought(heard)],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Connection {
        let connection = Connection::open_in_memory().unwrap();
        connection.execute_batch(SCHEMA.migrations[0]).unwrap();
        connection
    }

    #[test]
    fn a_word_is_there_once_whatever_its_case() {
        let mut connection = database();
        let tx = connection.transaction().unwrap();
        teach(&tx, "kay ven", "Kaiwen").unwrap();
        teach(&tx, " KAY  VEN ", " Kaiwen Technologies ").unwrap();
        teach(&tx, "TAURİ", "Tauri").unwrap();
        teach(&tx, "tauri", "Tauri 2").unwrap();
        teach(&tx, "sinir", "Sinir").unwrap();
        teach(&tx, "SINIR", "Sınır").unwrap();
        let written: Vec<_> = list(&tx).unwrap().into_iter().map(|w| w.written).collect();
        assert_eq!(
            written,
            ["Kaiwen Technologies", "Sinir", "Sınır", "Tauri 2"]
        );
        forget(&tx, "Taurİ").unwrap();
        assert_eq!(list(&tx).unwrap().len(), 3);
    }

    #[test]
    fn words_have_limits() {
        let mut connection = database();
        let tx = connection.transaction().unwrap();
        let long = "a".repeat(MAX_LENGTH + 1);
        for (heard, written) in [
            ("", "a"),
            ("a", " "),
            (&long, "a"),
            ("a", &long),
            ("a", "b\nc"),
            ("a b c d e f g", "a"),
        ] {
            assert!(matches!(teach(&tx, heard, written), Err(Error::Invalid)));
        }
        for number in 0..MAX_WORDS {
            teach(&tx, &format!("w{number}"), "a").unwrap();
        }
        assert!(matches!(teach(&tx, "one more", "a"), Err(Error::Full)));
        teach(&tx, "w1", "still changes").unwrap();
    }
}
