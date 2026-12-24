use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};

const MAX_LEN: usize = 128;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IdError {
    #[error("identifier must be 1 to {MAX_LEN} characters long")]
    Length,
    #[error("identifier needs at least {0} dot-separated segments")]
    TooFewSegments(usize),
    #[error("identifier segments must match [a-z][a-z0-9-]*")]
    Segment,
}

fn validate(value: &str, min_segments: usize) -> Result<(), IdError> {
    if value.is_empty() || value.len() > MAX_LEN {
        return Err(IdError::Length);
    }
    let mut count = 0;
    for segment in value.split('.') {
        let mut bytes = segment.bytes();
        if !bytes.next().is_some_and(|b| b.is_ascii_lowercase())
            || !bytes.all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(IdError::Segment);
        }
        count += 1;
    }
    if count < min_segments {
        return Err(IdError::TooFewSegments(min_segments));
    }
    Ok(())
}

macro_rules! id_type {
    ($(#[$doc:meta])* $name:ident, $min:expr) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(String);

        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl FromStr for $name {
            type Err = IdError;
            fn from_str(value: &str) -> Result<Self, IdError> {
                value.to_owned().try_into()
            }
        }

        impl TryFrom<String> for $name {
            type Error = IdError;
            fn try_from(value: String) -> Result<Self, IdError> {
                validate(&value, $min)?;
                Ok(Self(value))
            }
        }

        impl From<$name> for String {
            fn from(value: $name) -> Self {
                value.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

id_type!(
    /// A module's namespaced identity, such as `official.fitness`.
    ModuleId,
    2
);
id_type!(
    /// The identity of a route, action or widget, such as `official.fitness.workout.start`.
    ContributionId,
    3
);

impl ModuleId {
    /// Whether `id` lies in this module's namespace.
    pub fn owns(&self, id: &ContributionId) -> bool {
        id.0.strip_prefix(&self.0)
            .is_some_and(|rest| rest.starts_with('.'))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_malformed_ids() {
        for bad in [
            "",
            "fitness",
            "Official.fitness",
            "official..fitness",
            ".official.fitness",
            "official.fitness.",
            "official.1fitness",
            "official.fit ness",
            "official/../fitness",
            "official.fıtness",
        ] {
            assert!(bad.parse::<ModuleId>().is_err(), "{bad:?} was accepted");
        }
        assert_eq!(
            format!("official.{}", "a".repeat(128)).parse::<ModuleId>(),
            Err(IdError::Length)
        );
    }

    #[test]
    fn ownership_requires_a_segment_boundary() {
        let module: ModuleId = "official.fit".parse().unwrap();
        assert!(module.owns(&"official.fit.start".parse().unwrap()));
        assert!(!module.owns(&"official.fitness.start".parse().unwrap()));
    }
}
