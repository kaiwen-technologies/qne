use std::fmt::{self, Write as _};

use zeroize::Zeroizing;

use crate::Error;

pub(crate) const KEY_LEN: usize = 32;

/// A raw 256-bit database key. Zeroed on drop and never printed.
#[derive(Clone)]
pub struct DatabaseKey(Zeroizing<[u8; KEY_LEN]>);

impl DatabaseKey {
    pub fn generate() -> Result<Self, Error> {
        let mut bytes = Zeroizing::new([0; KEY_LEN]);
        random(bytes.as_mut())?;
        Ok(Self(bytes))
    }

    pub(crate) fn from_slice(bytes: &[u8]) -> Option<Self> {
        let mut key = Zeroizing::new([0; KEY_LEN]);
        if bytes.len() != KEY_LEN {
            return None;
        }
        key.copy_from_slice(bytes);
        Some(Self(key))
    }

    pub(crate) fn as_bytes(&self) -> &[u8; KEY_LEN] {
        &self.0
    }

    /// The `PRAGMA key` statement. The `x'..'` form makes SQLCipher use the bytes as the key
    /// instead of deriving one from a passphrase.
    pub(crate) fn pragma(&self) -> Zeroizing<String> {
        // Sized up front so that no partial copy is left behind by a reallocation.
        let mut sql = Zeroizing::new(String::with_capacity(32 + 2 * KEY_LEN));
        sql.push_str("PRAGMA key = \"x'");
        for byte in self.0.iter() {
            // Writing to a String cannot fail.
            let _ = write!(*sql, "{byte:02x}");
        }
        sql.push_str("'\";");
        sql
    }
}

impl fmt::Debug for DatabaseKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DatabaseKey(redacted)")
    }
}

pub(crate) fn random(buffer: &mut [u8]) -> Result<(), Error> {
    getrandom::fill(buffer).map_err(|_| Error::Random)
}
