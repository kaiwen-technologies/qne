use std::time::Duration;

/// Why an attempt failed. It decides what happens next. It is stored; error messages are not,
/// because they can quote user data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorClass {
    /// Retried with backoff.
    Transient,
    /// Waits for [`crate::network_restored`].
    Network,
    /// Waits for the user to authorize again.
    Auth,
    /// The module has [too many jobs](crate::MAX_OPEN_JOBS). Tried again after the longest delay,
    /// but not for ever: jobs that can only end by adding others would never make room.
    Full,
    /// Not retried.
    Permanent,
}

impl ErrorClass {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Transient => "transient",
            Self::Network => "network",
            Self::Auth => "auth",
            Self::Full => "full",
            Self::Permanent => "permanent",
        }
    }
}

impl From<rusqlite::Error> for ErrorClass {
    fn from(_: rusqlite::Error) -> Self {
        Self::Transient
    }
}

impl From<crate::Error> for ErrorClass {
    fn from(error: crate::Error) -> Self {
        match error {
            crate::Error::TooMany => Self::Full,
            _ => Self::Transient,
        }
    }
}

/// Exponential backoff with jitter. The defaults follow specification section 22.
#[derive(Debug, Clone, Copy)]
pub struct Backoff {
    pub base: Duration,
    pub cap: Duration,
}

impl Default for Backoff {
    fn default() -> Self {
        Self {
            base: Duration::from_secs(2),
            cap: Duration::from_secs(300),
        }
    }
}

impl Backoff {
    pub(crate) fn delay_after(&self, class: ErrorClass, attempt: u32) -> Duration {
        match class {
            ErrorClass::Full => self.cap,
            _ => self.delay(attempt),
        }
    }

    /// The delay after failed attempt number `attempt` (from 1): between half of and the whole
    /// of `base * 2^(attempt - 1)`, at most `cap`.
    pub fn delay(&self, attempt: u32) -> Duration {
        let doublings = attempt.saturating_sub(1).min(31);
        let ceiling = self.base.saturating_mul(1 << doublings).min(self.cap);
        let mut random = [0; 4];
        // Without randomness the delay is still valid, only not spread out.
        let _ = getrandom::fill(&mut random);
        let fraction = f64::from(u32::from_le_bytes(random)) / f64::from(u32::MAX);
        ceiling / 2 + (ceiling / 2).mul_f64(fraction)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delays_double_with_jitter_up_to_the_cap() {
        let backoff = Backoff::default();
        for (attempt, seconds) in [(1, 2), (2, 4), (3, 8), (8, 256), (9, 300), (u32::MAX, 300)] {
            let ceiling = Duration::from_secs(seconds);
            for _ in 0..100 {
                let delay = backoff.delay(attempt);
                assert!(
                    delay >= ceiling / 2 && delay <= ceiling,
                    "{attempt}: {delay:?}"
                );
            }
        }
        let spread: std::collections::HashSet<_> = (0..100).map(|_| backoff.delay(5)).collect();
        assert!(spread.len() > 1);
    }
}
