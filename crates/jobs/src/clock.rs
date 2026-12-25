use std::time::{SystemTime, UNIX_EPOCH};

/// Wall-clock milliseconds since the Unix epoch. Injected so that tests control time.
pub trait Clock {
    fn now_ms(&self) -> i64;
}

pub struct SystemClock;

impl<T: Clock + ?Sized> Clock for std::sync::Arc<T> {
    fn now_ms(&self) -> i64 {
        (**self).now_ms()
    }
}

impl Clock for SystemClock {
    fn now_ms(&self) -> i64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |elapsed| millis(elapsed.as_millis()))
    }
}

pub(crate) fn millis(value: u128) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}
