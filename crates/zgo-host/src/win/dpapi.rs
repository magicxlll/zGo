//! Windows DPAPI (`CryptProtectData` / `CryptUnprotectData`) per-user BYOK key encryption.

use std::ffi::c_void;

use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Cryptography::{
    CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
};

use crate::vault::{SecretCrypto, VaultError};

/// Uses current Windows user credentials via DPAPI without prompting UI (`CRYPTPROTECT_UI_FORBIDDEN`).
#[derive(Debug, Default)]
pub struct DpapiCrypto;

impl SecretCrypto for DpapiCrypto {
    fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>, VaultError> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: plaintext.len() as u32,
            pbData: plaintext.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        let res = unsafe {
            CryptProtectData(
                &in_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if let Err(err) = res {
            return Err(VaultError::Encrypt(err.to_string()));
        }
        let bytes = unsafe {
            std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec()
        };
        unsafe {
            let _ = LocalFree(HLOCAL(out_blob.pbData as *mut c_void));
        }
        Ok(bytes)
    }

    fn decrypt(&self, ciphertext: &[u8]) -> Result<Vec<u8>, VaultError> {
        let in_blob = CRYPT_INTEGER_BLOB {
            cbData: ciphertext.len() as u32,
            pbData: ciphertext.as_ptr() as *mut u8,
        };
        let mut out_blob = CRYPT_INTEGER_BLOB::default();
        let res = unsafe {
            CryptUnprotectData(
                &in_blob,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out_blob,
            )
        };
        if let Err(err) = res {
            return Err(VaultError::Decrypt(err.to_string()));
        }
        let bytes = unsafe {
            std::slice::from_raw_parts(out_blob.pbData, out_blob.cbData as usize).to_vec()
        };
        unsafe {
            let _ = LocalFree(HLOCAL(out_blob.pbData as *mut c_void));
        }
        Ok(bytes)
    }
}
