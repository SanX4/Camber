//! Windows Data Protection (DPAPI), scoped to the current user. Secrets never leave the user's profile in clear.

use anyhow::{Context, Result, bail};
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};

fn blob(data: &[u8]) -> CRYPT_INTEGER_BLOB {
    CRYPT_INTEGER_BLOB { cbData: data.len() as u32, pbData: data.as_ptr() as *mut u8 }
}

fn take(output: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if output.pbData.is_null() {
        return Vec::new();
    }
    // SAFETY: DPAPI returned a LocalAlloc'd buffer of cbData bytes, freed exactly once below.
    unsafe {
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        std::ptr::write_bytes(output.pbData, 0, output.cbData as usize);
        let _ = LocalFree(Some(HLOCAL(output.pbData.cast())));
        bytes
    }
}

pub fn protect(data: &[u8]) -> Result<Vec<u8>> {
    let input = blob(data);
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: input points at live memory for the duration of the call; output is owned by `take`.
    unsafe { CryptProtectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output) }
        .context("Windows could not protect Camber's private data")?;
    Ok(take(output))
}

pub fn unprotect(data: &[u8]) -> Result<Vec<u8>> {
    if data.is_empty() {
        bail!("Protected data is empty");
    }
    let input = blob(data);
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: as in `protect`.
    unsafe { CryptUnprotectData(&input, None, None, None, None, CRYPTPROTECT_UI_FORBIDDEN, &mut output) }
        .context("Windows could not unlock Camber's private data")?;
    Ok(take(output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_detects_tampering() {
        let secret = b"camber secret";
        let mut sealed = protect(secret).unwrap();
        assert_ne!(sealed.as_slice(), secret);
        assert_eq!(unprotect(&sealed).unwrap(), secret);
        let last = sealed.len() - 1;
        sealed[last] ^= 0xFF;
        assert!(unprotect(&sealed).is_err());
    }
}
