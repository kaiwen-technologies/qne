//! What the user chose for each module: whether it may use the network (ADR-0010), may run and is
//! shown. The files are not encrypted, like the list of installed modules itself.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, ErrorKind},
    path::Path,
};

use qne_core::ModuleId;
use serde::{Deserialize, Serialize};

/// Which modules may use the network.
pub const NETWORK: &str = "module-network.json";
/// Which modules may run.
pub const ENABLED: &str = "module-enabled.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choices {
    /// For modules without a choice of their own. False only after the choices were lost, because
    /// nobody knows then what the user had forbidden.
    others: bool,
    modules: BTreeMap<ModuleId, bool>,
}

impl Default for Choices {
    fn default() -> Self {
        Self {
            others: true,
            modules: BTreeMap::new(),
        }
    }
}

impl Choices {
    pub fn allows(&self, id: &ModuleId) -> bool {
        *self.modules.get(id).unwrap_or(&self.others)
    }

    /// Whether it is forbidden only because the choices were lost.
    pub fn lost(&self, id: &ModuleId) -> bool {
        !self.others && !self.modules.contains_key(id)
    }

    pub fn set(&mut self, id: &ModuleId, allowed: bool) {
        self.modules.insert(id.clone(), allowed);
    }

    /// If the file is there but cannot be used, nothing is allowed.
    pub fn load(directory: &Path, file: &str) -> Self {
        let read = match fs::read(directory.join(file)) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Self::default(),
            read => read,
        };
        let parsed = read.and_then(|bytes| Ok(serde_json::from_slice(&bytes)?));
        parsed.unwrap_or_else(|error| {
            eprintln!("{file} cannot be read, so it allows nothing: {error}");
            Self {
                others: false,
                modules: BTreeMap::new(),
            }
        })
    }

    pub fn save(&self, directory: &Path, file: &str) -> io::Result<()> {
        crate::preferences::replace(directory, file, &serde_json::to_vec_pretty(self)?)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;

    #[test]
    fn choices_survive() {
        let root = tempfile::tempdir().unwrap();
        let [one, two] = ["test.one", "test.two"].map(|id| id.parse().unwrap());
        let mut choices = Choices::load(root.path(), NETWORK);
        assert!(choices.allows(&one));
        choices.set(&one, false);
        choices.save(root.path(), NETWORK).unwrap();
        let mut choices = Choices::load(root.path(), NETWORK);
        assert!(!choices.allows(&one) && choices.allows(&two));
        choices.set(&one, true);
        choices.save(root.path(), NETWORK).unwrap();
        assert!(Choices::load(root.path(), NETWORK).allows(&one));
    }

    #[test]
    fn without_readable_choices_only_new_ones_allow_anything() {
        let [one, two] = ["test.one", "test.two"].map(|id| id.parse().unwrap());
        for damaged in [
            "",
            "\0\0\0",
            "{}",
            r#"{"others":true,"modules":{"test.one":fal"#,
            r#"{"others":true,"modules":{"test.one":"no"}}"#,
            r#"{"others":true,"modules":{},"later":1}"#,
        ] {
            let root = tempfile::tempdir().unwrap();
            fs::write(root.path().join(NETWORK), damaged).unwrap();
            let mut choices = Choices::load(root.path(), NETWORK);
            assert!(!choices.allows(&one) && !choices.allows(&two), "{damaged}");
            assert!(choices.lost(&one));
            choices.set(&one, true);
            choices.save(root.path(), NETWORK).unwrap();
            let choices = Choices::load(root.path(), NETWORK);
            assert!(!choices.lost(&one) && choices.lost(&two));
            assert!(choices.allows(&one) && !choices.allows(&two), "{damaged}");
        }
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join(NETWORK)).unwrap();
        assert!(
            !Choices::load(root.path(), NETWORK).allows(&one),
            "not a file"
        );
    }
}
