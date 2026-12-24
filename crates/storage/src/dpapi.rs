//! Windows Data Protection API, bound to the current user. The only `unsafe` in this crate.
#![allow(unsafe_code)]

use std::{ptr, slice};

use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zeroize::{Zeroize, Zeroizing};

use crate::Error;

pub(crate) fn protect(plaintext: &[u8]) -> Result<Vec<u8>, Error> {
    let input = blob(plaintext)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `input` points at `plaintext`, which outlives the call and is not written to.
    // `output` is a valid out-pointer. All optional arguments are absent.
    unsafe {
        CryptProtectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .map_err(|_| Error::OsKeyUnavailable)?;
    // SAFETY: the call succeeded, so `output` is a buffer allocated by DPAPI.
    Ok(unsafe { take(output) }.to_vec())
}

pub(crate) fn unprotect(protected: &[u8]) -> Result<Zeroizing<Vec<u8>>, Error> {
    let input = blob(protected)?;
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as in `protect`.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    }
    .map_err(|_| Error::OsKeyUnavailable)?;
    // SAFETY: the call succeeded, so `output` is a buffer allocated by DPAPI.
    Ok(unsafe { take(output) })
}

fn blob(bytes: &[u8]) -> Result<CRYPT_INTEGER_BLOB, Error> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(bytes.len()).map_err(|_| Error::OsKeyUnavailable)?,
        pbData: bytes.as_ptr().cast_mut(),
    })
}

/// Copies a DPAPI output buffer, then zeroes and frees the original.
///
/// # Safety
/// `blob` must be an output of a successful DPAPI call that has not been freed.
unsafe fn take(blob: CRYPT_INTEGER_BLOB) -> Zeroizing<Vec<u8>> {
    if blob.pbData.is_null() {
        return Zeroizing::default();
    }
    // SAFETY: DPAPI guarantees `pbData` is valid for `cbData` bytes, and nothing else refers
    // to it.
    let bytes = unsafe { slice::from_raw_parts_mut(blob.pbData, blob.cbData as usize) };
    let copy = Zeroizing::new(bytes.to_vec());
    bytes.zeroize();
    // SAFETY: DPAPI allocates output with LocalAlloc, and it is freed exactly once. The slice
    // above is not used again. A failure to free only leaks zeroed memory.
    let _ = unsafe { LocalFree(Some(HLOCAL(ptr::from_mut(bytes).cast()))) };
    copy
}
