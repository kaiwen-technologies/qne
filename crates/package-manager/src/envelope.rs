//! DSSE envelopes signed with Ed25519 (ADR-0003).

use std::collections::{BTreeMap, BTreeSet};

use base64::{Engine, engine::general_purpose::STANDARD};
use ed25519_dalek::{Signature, VerifyingKey};
use serde::Deserialize;
use sha2::{Digest, Sha256};

use crate::TrustError;

const MAX_SIGNATURES: usize = 32;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Wire {
    payload_type: String,
    payload: String,
    signatures: Vec<WireSignature>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct WireSignature {
    keyid: String,
    sig: String,
}

/// A decoded envelope. Nothing in it is trusted until [`Envelope::verify`].
pub(crate) struct Envelope {
    payload_type: &'static str,
    pub payload: Vec<u8>,
    signatures: Vec<(String, Signature)>,
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn key_id(public_key: &[u8]) -> String {
    hex(&Sha256::digest(public_key))
}

/// DSSE pre-authentication encoding.
pub(crate) fn pae(payload_type: &str, payload: &[u8]) -> Vec<u8> {
    let mut out = format!(
        "DSSEv1 {} {payload_type} {} ",
        payload_type.len(),
        payload.len()
    )
    .into_bytes();
    out.extend_from_slice(payload);
    out
}

impl Envelope {
    pub fn decode(
        bytes: &[u8],
        max: usize,
        payload_type: &'static str,
    ) -> Result<Self, TrustError> {
        if bytes.len() > max {
            return Err(TrustError::TooLarge);
        }
        let wire: Wire = serde_json::from_slice(bytes).map_err(TrustError::malformed)?;
        if wire.payload_type != payload_type {
            return Err(TrustError::PayloadType);
        }
        if wire.signatures.len() > MAX_SIGNATURES {
            return Err(TrustError::Malformed("too many signatures".into()));
        }
        let payload = STANDARD
            .decode(&wire.payload)
            .map_err(TrustError::malformed)?;
        let signatures = wire
            .signatures
            .into_iter()
            .map(|s| {
                let bytes = STANDARD.decode(&s.sig).map_err(TrustError::malformed)?;
                let signature = Signature::from_slice(&bytes).map_err(TrustError::malformed)?;
                Ok((s.keyid, signature))
            })
            .collect::<Result<_, TrustError>>()?;
        Ok(Self {
            payload_type,
            payload,
            signatures,
        })
    }

    /// Requires valid signatures from `threshold` distinct keys of the role.
    /// Signatures by other keys are ignored, which is what allows rotation.
    pub fn verify(
        &self,
        keys: &BTreeMap<String, VerifyingKey>,
        role: &BTreeSet<String>,
        threshold: usize,
    ) -> Result<(), TrustError> {
        let message = pae(self.payload_type, &self.payload);
        let signed: BTreeSet<&str> = self
            .signatures
            .iter()
            .filter(|(id, signature)| {
                role.contains(id)
                    && keys
                        .get(id)
                        .is_some_and(|key| key.verify_strict(&message, signature).is_ok())
            })
            .map(|(id, _)| id.as_str())
            .collect();
        if threshold == 0 || signed.len() < threshold {
            return Err(TrustError::Threshold {
                valid: signed.len(),
                required: threshold,
            });
        }
        Ok(())
    }
}
