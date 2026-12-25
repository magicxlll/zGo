//! DPAPI-encrypted local API key vault stored at `%LOCALAPPDATA%\zGo\secrets.bin`.

use std::{collections::BTreeMap, env, fs, path::PathBuf, ptr};

use windows::Win32::{
    Foundation::{HLOCAL, LocalFree},
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
};
use zgo_translate::{ApiKeyLookup, TranslateProviderKind};

use crate::state::to_wide_null;

#[derive(Default)]
pub struct SecretVault {
    entries: BTreeMap<String, String>,
}

fn secrets_path() -> PathBuf {
    let base = env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .or_else(|| env::var_os("TEMP").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("zGo").join("secrets.bin")
}

fn dpapi_protect(plaintext: &[u8]) -> Result<Vec<u8>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: plaintext.len() as u32,
        pbData: plaintext.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    let descr = to_wide_null("zGo Secret Vault");
    unsafe {
        CryptProtectData(
            &input,
            windows::core::PCWSTR(descr.as_ptr()),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
        .map_err(|e| format!("Không mã hóa được khóa bảo mật: {e}"))?;
    }
    let slice = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) };
    let owned = slice.to_vec();
    unsafe {
        let _ = LocalFree(HLOCAL(output.pbData.cast()));
    }
    Ok(owned)
}

fn dpapi_unprotect(ciphertext: &[u8]) -> Result<Vec<u8>, String> {
    let input = CRYPT_INTEGER_BLOB {
        cbData: ciphertext.len() as u32,
        pbData: ciphertext.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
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
        .map_err(|e| format!("Không giải mã được kho khóa bảo mật: {e}"))?;
    }
    if output.pbData.is_null() {
        return Ok(Vec::new());
    }
    let slice = unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) };
    let owned = slice.to_vec();
    unsafe {
        ptr::write_bytes(output.pbData, 0, output.cbData as usize);
        let _ = LocalFree(HLOCAL(output.pbData.cast()));
    }
    Ok(owned)
}

impl SecretVault {
    pub fn load() -> Self {
        let path = secrets_path();
        let Ok(raw) = fs::read(&path) else {
            return Self::default();
        };
        if raw.is_empty() {
            return Self::default();
        }
        let Ok(plain) = dpapi_unprotect(&raw) else {
            return Self::default();
        };
        let entries =
            serde_json::from_slice::<BTreeMap<String, String>>(&plain).unwrap_or_default();
        Self { entries }
    }

    fn persist(&self) -> Result<(), String> {
        let path = secrets_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Không tạo được thư mục lưu khóa: {e}"))?;
        }
        if self.entries.is_empty() {
            let _ = fs::remove_file(&path);
            return Ok(());
        }
        let plain = serde_json::to_vec(&self.entries)
            .map_err(|e| format!("Không mã hóa JSON khóa: {e}"))?;
        let encrypted = dpapi_protect(&plain)?;
        fs::write(&path, encrypted).map_err(|e| format!("Không ghi được secrets.bin: {e}"))?;
        Ok(())
    }

    pub fn set_key(&mut self, provider_id: &str, api_key: &str) -> Result<(), String> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return self.clear_key(provider_id);
        }
        self.entries
            .insert(provider_id.to_string(), trimmed.to_string());
        self.persist()
    }

    pub fn clear_key(&mut self, provider_id: &str) -> Result<(), String> {
        self.entries.remove(provider_id);
        self.persist()
    }

    pub fn has_key(&self, provider_id: &str) -> bool {
        self.entries
            .get(provider_id)
            .is_some_and(|v| !v.trim().is_empty())
    }

    pub fn snapshot_map(&self) -> BTreeMap<String, String> {
        self.entries.clone()
    }
}

pub struct MapVaultLookup(pub BTreeMap<String, String>);

impl ApiKeyLookup for MapVaultLookup {
    fn api_key(&self, kind: TranslateProviderKind) -> Option<String> {
        self.0
            .get(kind.id())
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
    }
}
