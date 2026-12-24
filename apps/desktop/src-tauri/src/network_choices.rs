//! Which modules the user lets use the network (ADR-0010). The file is not encrypted, like the
//! list of installed modules itself.

use std::{
    collections::BTreeMap,
    fs,
    io::{self, ErrorKind},
    path::Path,
};

use qne_core::ModuleId;
use serde::{Deserialize, Serialize};

const FILE: &str = "module-network.json";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choices {
    /// For modules without a choice of their own. False only after the choices were lost, because
    /// nobody knows then which modules the user had taken the network from.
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

    /// Whether the module is without the network only because the choices were lost.
    pub fn lost(&self, id: &ModuleId) -> bool {
        !self.others && !self.modules.contains_key(id)
    }

    pub fn set(&mut self, id: &ModuleId, allowed: bool) {
        self.modules.insert(id.clone(), allowed);
    }

    /// If the file is there but cannot be used, no module gets the network.
    pub fn load(directory: &Path) -> Self {
        let read = match fs::read(directory.join(FILE)) {
            Err(error) if error.kind() == ErrorKind::NotFound => return Self::default(),
            read => read,
        };
        let parsed = read.and_then(|bytes| Ok(serde_json::from_slice(&bytes)?));
        parsed.unwrap_or_else(|error| {
            eprintln!("modules have no network, their choices cannot be read: {error}");
            Self {
                others: false,
                modules: BTreeMap::new(),
            }
        })
    }

    pub fn save(&self, directory: &Path) -> io::Result<()> {
        crate::preferences::replace(directory, FILE, &serde_json::to_vec_pretty(self)?)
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
        let mut choices = Choices::load(root.path());
        assert!(choices.allows(&one));
        choices.set(&one, false);
        choices.save(root.path()).unwrap();
        let mut choices = Choices::load(root.path());
        assert!(!choices.allows(&one) && choices.allows(&two));
        choices.set(&one, true);
        choices.save(root.path()).unwrap();
        assert!(Choices::load(root.path()).allows(&one));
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
            fs::write(root.path().join(FILE), damaged).unwrap();
            let mut choices = Choices::load(root.path());
            assert!(!choices.allows(&one) && !choices.allows(&two), "{damaged}");
            assert!(choices.lost(&one));
            choices.set(&one, true);
            choices.save(root.path()).unwrap();
            let choices = Choices::load(root.path());
            assert!(!choices.lost(&one) && choices.lost(&two));
            assert!(choices.allows(&one) && !choices.allows(&two), "{damaged}");
        }
        let root = tempfile::tempdir().unwrap();
        fs::create_dir(root.path().join(FILE)).unwrap();
        assert!(!Choices::load(root.path()).allows(&one), "not a file");
    }
}
