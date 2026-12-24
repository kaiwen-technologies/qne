//! The recovery path: the database key sealed under a passphrase.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::{KeyInit, XChaCha20Poly1305, XNonce, aead::Aead};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

use crate::{
    DatabaseKey, Error,
    key::{KEY_LEN, random},
};

const VERSION: u32 = 1;
const KDF: &str = "argon2id-v19";
const AEAD: &str = "xchacha20poly1305";

// RFC 9106 recommends 64 MiB and 3 passes for memory-constrained environments.
const M_COST_KIB: u32 = 64 * 1024;
const T_COST: u32 = 3;
const P_COST: u32 = 1;
// Upper bounds on what a file may ask for, so a hostile one cannot exhaust the machine.
const MAX_M_COST_KIB: u32 = 1024 * 1024;
const MAX_T_COST: u32 = 16;
const MAX_P_COST: u32 = 16;

/// A versioned, self-describing envelope. It is safe to store next to the database: opening it
/// needs the passphrase.
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RecoveryEnvelope {
    version: u32,
    kdf: String,
    m_cost_kib: u32,
    t_cost: u32,
    p_cost: u32,
    salt: [u8; 16],
    aead: String,
    nonce: [u8; 24],
    ciphertext: Vec<u8>,
}

impl RecoveryEnvelope {
    pub fn seal(key: &DatabaseKey, passphrase: &str) -> Result<Self, Error> {
        if passphrase.is_empty() {
            return Err(Error::EmptyPassphrase);
        }
        let mut salt = [0; 16];
        random(&mut salt)?;
        let mut nonce = [0; 24];
        random(&mut nonce)?;
        let mut envelope = Self {
            version: VERSION,
            kdf: KDF.into(),
            m_cost_kib: M_COST_KIB,
            t_cost: T_COST,
            p_cost: P_COST,
            salt,
            aead: AEAD.into(),
            nonce,
            ciphertext: Vec::new(),
        };
        envelope.ciphertext = envelope
            .cipher(passphrase)?
            .encrypt(&XNonce::from(nonce), key.as_bytes().as_slice())
            .map_err(|_| Error::BadEnvelope)?;
        Ok(envelope)
    }

    pub fn open(&self, passphrase: &str) -> Result<DatabaseKey, Error> {
        let plaintext = Zeroizing::new(
            self.cipher(passphrase)?
                .decrypt(&XNonce::from(self.nonce), self.ciphertext.as_slice())
                .map_err(|_| Error::RecoveryFailed)?,
        );
        DatabaseKey::from_slice(&plaintext).ok_or(Error::BadEnvelope)
    }

    pub fn to_bytes(&self) -> Result<Vec<u8>, Error> {
        serde_json::to_vec(self).map_err(|_| Error::BadEnvelope)
    }

    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        serde_json::from_slice(bytes).map_err(|_| Error::BadEnvelope)
    }

    fn cipher(&self, passphrase: &str) -> Result<XChaCha20Poly1305, Error> {
        let supported = self.version == VERSION
            && self.kdf == KDF
            && self.aead == AEAD
            && self.m_cost_kib <= MAX_M_COST_KIB
            && self.t_cost <= MAX_T_COST
            && self.p_cost <= MAX_P_COST;
        if !supported {
            return Err(Error::BadEnvelope);
        }
        let params = Params::new(self.m_cost_kib, self.t_cost, self.p_cost, Some(KEY_LEN))
            .map_err(|_| Error::BadEnvelope)?;
        let mut kek = Zeroizing::new([0; KEY_LEN]);
        Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
            .hash_password_into(passphrase.as_bytes(), &self.salt, kek.as_mut())
            .map_err(|_| Error::BadEnvelope)?;
        XChaCha20Poly1305::new_from_slice(kek.as_ref()).map_err(|_| Error::BadEnvelope)
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const PASSPHRASE: &str = "correct horse battery staple";

    fn key() -> DatabaseKey {
        DatabaseKey::from_slice(&[7; KEY_LEN]).unwrap()
    }

    #[test]
    fn round_trips_and_rejects_the_wrong_passphrase_and_tampering() {
        let bytes = RecoveryEnvelope::seal(&key(), PASSPHRASE)
            .unwrap()
            .to_bytes()
            .unwrap();
        let envelope = RecoveryEnvelope::from_bytes(&bytes).unwrap();
        assert_eq!(envelope.open(PASSPHRASE).unwrap().as_bytes(), &[7; KEY_LEN]);
        assert!(matches!(envelope.open("wrong"), Err(Error::RecoveryFailed)));

        let mut tampered = RecoveryEnvelope::from_bytes(&bytes).unwrap();
        tampered.ciphertext[0] ^= 1;
        assert!(matches!(
            tampered.open(PASSPHRASE),
            Err(Error::RecoveryFailed)
        ));
    }

    #[test]
    fn refuses_unknown_formats_and_excessive_cost() {
        let sealed = RecoveryEnvelope::seal(&key(), PASSPHRASE).unwrap();
        let bytes = sealed.to_bytes().unwrap();
        for change in [
            |e: &mut RecoveryEnvelope| e.version = 2,
            |e: &mut RecoveryEnvelope| e.kdf = "scrypt".into(),
            |e: &mut RecoveryEnvelope| e.aead = "none".into(),
            |e: &mut RecoveryEnvelope| e.m_cost_kib = u32::MAX,
            |e: &mut RecoveryEnvelope| e.t_cost = u32::MAX,
        ] {
            let mut envelope = RecoveryEnvelope::from_bytes(&bytes).unwrap();
            change(&mut envelope);
            assert!(matches!(envelope.open(PASSPHRASE), Err(Error::BadEnvelope)));
        }
        assert!(matches!(
            RecoveryEnvelope::from_bytes(b"{}"),
            Err(Error::BadEnvelope)
        ));
        assert!(matches!(
            RecoveryEnvelope::seal(&key(), ""),
            Err(Error::EmptyPassphrase)
        ));
    }

    #[test]
    fn does_not_contain_the_key() {
        let bytes = RecoveryEnvelope::seal(&key(), PASSPHRASE)
            .unwrap()
            .ciphertext;
        assert!(!bytes.windows(KEY_LEN).any(|w| w == [7; KEY_LEN]));
    }
}
