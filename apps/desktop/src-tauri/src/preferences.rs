//! Settings of this Windows account that are needed before a profile is unlocked. The file is
//! not encrypted, so nothing private belongs in it.

use std::{
    fs::{self, File},
    io::{self, ErrorKind, Write as _},
    path::{Path, PathBuf},
};

use serde::{Deserialize, Deserializer, Serialize, de::DeserializeOwned};
use tauri::{AppHandle, State};

use crate::tray;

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

/// When Qne looks for a new version of itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Updates {
    #[default]
    Automatic,
    Manual,
}

/// What happens when the window is closed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Closing {
    #[default]
    Ends,
    /// Qne goes on without a window, so that reminders come.
    Stays,
}

/// Whether "comma" is written as a sign in dictation, and sentences begin with a capital.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Punctuation {
    #[default]
    Spoken,
    Off,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    #[serde(deserialize_with = "known_or_default")]
    theme: Theme,
    /// `None` follows Windows.
    #[serde(deserialize_with = "known_or_default")]
    language: Option<Language>,
    #[serde(deserialize_with = "known_or_default")]
    updates: Updates,
    #[serde(deserialize_with = "known_or_default")]
    punctuation: Punctuation,
    #[serde(deserialize_with = "known_or_default")]
    closing: Closing,
}

/// One value that this version does not know must not reset the others.
fn known_or_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Which language the host itself writes in, where the interface cannot.
pub fn is_turkish(directory: &Path) -> bool {
    match load(directory).map(|preferences| preferences.language) {
        Ok(Some(language)) => language == Language::Tr,
        _ => windows_is_turkish(),
    }
}

/// Whether Qne may look for a new version without being asked. A choice that cannot be read may have
/// been "no".
pub fn looks_for_updates(directory: &Path) -> bool {
    load(directory).is_ok_and(|preferences| preferences.updates == Updates::Automatic)
}

/// Whether Qne goes on without its window. If the choice cannot be read, it does what is expected of
/// every program.
pub fn stays(directory: &Path) -> bool {
    load(directory).is_ok_and(|preferences| preferences.closing == Closing::Stays)
}

#[allow(unsafe_code)]
fn windows_is_turkish() -> bool {
    const PRIMARY: u16 = 0x3ff;
    const TURKISH: u16 = 0x1f;
    // SAFETY: it takes nothing and always answers.
    unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() & PRIMARY == TURKISH }
}

/// The settings to change. Unlike the file, a request must be entirely valid.
#[derive(Clone, Copy, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Change {
    theme: Option<Theme>,
    language: Option<Language>,
    updates: Option<Updates>,
    punctuation: Option<Punctuation>,
    closing: Option<Closing>,
}

/// The directory that holds the preferences file.
pub struct Directory(pub PathBuf);

// Both commands are synchronous, so Tauri runs them in call order and the last choice wins.

#[tauri::command]
pub fn load_preferences(directory: State<'_, Directory>) -> Result<Preferences, String> {
    load(&directory.0).map_err(|error| error.to_string())
}

#[tauri::command]
pub fn change_preferences(
    app: AppHandle,
    directory: State<'_, Directory>,
    change: Change,
) -> Result<(), String> {
    apply(&directory.0, change).map_err(|error| error.to_string())?;
    if change.closing.is_some() || change.language.is_some() {
        tray::update(&app).map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// Changes only what was asked. If the file cannot be read, nothing is written, because that
/// would lose the other settings.
fn apply(directory: &Path, change: Change) -> io::Result<()> {
    let current = load(directory)?;
    save(
        directory,
        Preferences {
            theme: change.theme.unwrap_or(current.theme),
            language: change.language.or(current.language),
            updates: change.updates.unwrap_or(current.updates),
            punctuation: change.punctuation.unwrap_or(current.punctuation),
            closing: change.closing.unwrap_or(current.closing),
        },
    )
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

fn save(directory: &Path, preferences: Preferences) -> io::Result<()> {
    let bytes = serde_json::to_vec_pretty(&preferences)?;
    replace(directory, "preferences.json", &bytes)
}

/// Replaces a file in one step, so a crash leaves either the old or the new content.
pub fn replace(directory: &Path, name: &str, bytes: &[u8]) -> io::Result<()> {
    fs::create_dir_all(directory)?;
    let temporary = directory.join(name).with_extension("new.json");
    let mut file = File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    fs::rename(temporary, directory.join(name))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    const CHOSEN: Preferences = Preferences {
        theme: Theme::Dark,
        language: Some(Language::Tr),
        updates: Updates::Manual,
        punctuation: Punctuation::Off,
        closing: Closing::Stays,
    };

    #[test]
    fn choices_survive_and_can_be_replaced() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("not-created-yet");
        assert_eq!(load(&directory).unwrap(), Preferences::default());
        assert!(looks_for_updates(&directory));
        save(&directory, CHOSEN).unwrap();
        assert!(!looks_for_updates(&directory));
        assert_eq!(load(&directory).unwrap(), CHOSEN);
        save(&directory, Preferences::default()).unwrap();
        assert_eq!(load(&directory).unwrap(), Preferences::default());
    }

    #[test]
    fn a_damaged_file_gives_defaults_and_is_kept() {
        for damaged in ["", "\0\0\0", r#"{"theme":"dark","lang"#] {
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
        fs::write(
            file,
            r#"{"theme":"purple","language":"tr","updates":"manual","punctuation":"off","closing":"stays","later":1}"#,
        )
        .unwrap();
        let expected = Preferences {
            theme: Theme::System,
            ..CHOSEN
        };
        assert_eq!(load(root.path()).unwrap(), expected);
    }

    #[test]
    fn an_unreadable_file_is_an_error_not_a_reset() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join("preferences.json")).unwrap();
        assert!(load(root.path()).is_err());
        assert!(!looks_for_updates(root.path()));
    }

    #[test]
    fn a_change_keeps_the_other_settings_or_fails() {
        use std::os::windows::fs::OpenOptionsExt as _;

        let light = Change {
            theme: Some(Theme::Light),
            ..Change::default()
        };
        let root = tempfile::tempdir().unwrap();
        save(root.path(), CHOSEN).unwrap();
        // FILE_SHARE_DELETE only: nobody else can read the file, but it can still be replaced.
        let lock = File::options()
            .read(true)
            .share_mode(4)
            .open(root.path().join("preferences.json"))
            .unwrap();
        assert!(apply(root.path(), light).is_err());
        drop(lock);
        assert_eq!(load(root.path()).unwrap(), CHOSEN);

        apply(root.path(), light).unwrap();
        let expected = Preferences {
            theme: Theme::Light,
            ..CHOSEN
        };
        assert_eq!(load(root.path()).unwrap(), expected);
    }

    #[test]
    fn a_request_with_an_unknown_value_is_refused() {
        for request in [r#"{"theme":"purple"}"#, r#"{"other":1}"#] {
            assert!(serde_json::from_str::<Change>(request).is_err());
        }
    }
}
