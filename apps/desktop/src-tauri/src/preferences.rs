//! Settings of this Windows account that are needed before a profile is unlocked. The file is
//! not encrypted, so nothing private belongs in it.

use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write as _},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use tauri::State;

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Language {
    En,
    Tr,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    theme: Theme,
    /// `None` follows Windows.
    language: Option<Language>,
}

/// The directory that holds the preferences file.
pub struct Directory(pub PathBuf);

// Both commands are synchronous, so Tauri runs them in call order and the last choice wins.

#[tauri::command]
pub fn load_preferences(directory: State<'_, Directory>) -> Result<Preferences, String> {
    load(&directory.0).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn save_preferences(
    directory: State<'_, Directory>,
    preferences: Preferences,
) -> Result<(), String> {
    save(&directory.0, preferences).map_err(|error| error.to_string())
}

/// A missing file gives the defaults. So does a damaged one, which is set aside.
fn load(directory: &Path) -> io::Result<Preferences> {
    let path = directory.join("preferences.json");
    let bytes = match fs::read(&path) {
        Ok(bytes) => bytes,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Preferences::default()),
        Err(error) => return Err(error),
    };
    match serde_json::from_slice(&bytes) {
        Ok(preferences) => Ok(preferences),
        Err(_) => {
            fs::rename(path, directory.join("preferences.damaged.json"))?;
            Ok(Preferences::default())
        }
    }
}

/// Replaces the file in one step, so a crash leaves either the old or the new settings.
fn save(directory: &Path, preferences: Preferences) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let temporary = directory.join("preferences.new.json");
    let mut file = File::create(&temporary)?;
    file.write_all(&serde_json::to_vec_pretty(&preferences)?)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, directory.join("preferences.json"))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const CHOSEN: Preferences = Preferences {
        theme: Theme::Dark,
        language: Some(Language::Tr),
    };

    #[test]
    fn choices_survive_and_can_be_replaced() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("not-created-yet");
        assert_eq!(load(&directory).unwrap(), Preferences::default());
        save(&directory, CHOSEN).unwrap();
        assert_eq!(load(&directory).unwrap(), CHOSEN);
        save(&directory, Preferences::default()).unwrap();
        assert_eq!(load(&directory).unwrap(), Preferences::default());
    }

    #[test]
    fn a_damaged_file_gives_defaults_and_is_kept() {
        for damaged in ["", "{", r#"{"theme":"purple"}"#] {
            let root = tempfile::tempdir().unwrap();
            fs::write(root.path().join("preferences.json"), damaged).unwrap();
            assert_eq!(load(root.path()).unwrap(), Preferences::default());
            let kept = fs::read_to_string(root.path().join("preferences.damaged.json")).unwrap();
            assert_eq!(kept, damaged);
            save(root.path(), CHOSEN).unwrap();
            assert_eq!(load(root.path()).unwrap(), CHOSEN);
        }
    }

    #[test]
    fn a_file_from_another_version_keeps_what_is_known() {
        let root = tempfile::tempdir().unwrap();
        let file = root.path().join("preferences.json");
        fs::write(file, r#"{"theme":"dark","later":1}"#).unwrap();
        let expected = Preferences {
            language: None,
            ..CHOSEN
        };
        assert_eq!(load(root.path()).unwrap(), expected);
    }

    #[test]
    fn an_unreadable_file_is_an_error_not_a_reset() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("preferences.json")).unwrap();
        assert!(load(root.path()).is_err());
    }
}
