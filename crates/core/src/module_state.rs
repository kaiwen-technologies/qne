//! Module state as independent dimensions (specification section 41).
//!
//! These are deliberately separate: a module can be installed, disabled, hidden
//! and have an update downloading at the same time.

use serde::{Deserialize, Serialize};

macro_rules! dimension {
    ($(#[$doc:meta])* $name:ident { $($variant:ident),+ $(,)? }) => {
        $(#[$doc])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        #[serde(rename_all = "kebab-case")]
        pub enum $name { $($variant),+ }
    };
}

dimension!(Installation {
    NotInstalled,
    Staging,
    Installed,
    Removing,
    Failed
});
dimension!(Activation { Enabled, Disabled });
dimension!(
    /// Launcher visibility only. A hidden module keeps working.
    Visibility { Visible, Hidden }
);
dimension!(Health {
    Healthy,
    Corrupted,
    Incompatible,
    MissingDependency,
    Revoked
});
dimension!(
    /// `Unknown` covers offline and stale catalogs; never report `Current` then.
    UpdateStatus { Unknown, Current, Available, Blocked }
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ModuleState {
    pub installation: Installation,
    pub activation: Activation,
    pub visibility: Visibility,
    pub health: Health,
    pub update: UpdateStatus,
}

impl ModuleState {
    /// Whether the module's code may run and its actions may execute.
    pub fn is_runnable(&self) -> bool {
        self.installation == Installation::Installed
            && self.activation == Activation::Enabled
            && self.health == Health::Healthy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const READY: ModuleState = ModuleState {
        installation: Installation::Installed,
        activation: Activation::Enabled,
        visibility: Visibility::Visible,
        health: Health::Healthy,
        update: UpdateStatus::Unknown,
    };

    #[test]
    fn hiding_does_not_stop_a_module() {
        let hidden = ModuleState {
            visibility: Visibility::Hidden,
            ..READY
        };
        assert!(hidden.is_runnable());
    }

    #[test]
    fn disabled_revoked_or_partly_installed_modules_never_run() {
        for state in [
            ModuleState {
                activation: Activation::Disabled,
                ..READY
            },
            ModuleState {
                health: Health::Revoked,
                ..READY
            },
            ModuleState {
                installation: Installation::Staging,
                ..READY
            },
        ] {
            assert!(!state.is_runnable(), "{state:?}");
        }
    }
}
