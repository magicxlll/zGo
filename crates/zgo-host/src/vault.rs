//! Encrypted API key vault (Windows DPAPI `CryptProtectData` + redacted `Debug` + zero plaintext).

use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::RwLock;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use zgo_translate::{ApiKeyLookup, ProviderKind};

#[derive(Debug, Error)]
pub enum VaultError {
    #[error("encryption failed: {0}")]
    Encrypt(String),
    #[error("decryption failed: {0}")]
    Decrypt(String),
    #[error("vault i/o error: {0}")]
    Io(#[from] std::io::Error),
    #[error("vault format error: {0}")]
    Json(#[from] serde_json::Error),
}

/// Platform cryptographic seal abstraction (`DpapiCrypto` on Windows).
pub trait SecretCrypto: Send + Sync {
    fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>, VaultError>;
    fn decrypt(&self, ciphertext: &[u8]) -> Result<Vec<u8>, VaultError>;
}

/// Deterministic cipher for non-Windows development and unit tests (NEVER used as Windows release crypto).
#[derive(Debug, Default)]
pub struct InMemoryTestCrypto;

const TEST_TAG: &[u8; 4] = b"ZGV1";
const TEST_KEY: u8 = 0xA7;

impl SecretCrypto for InMemoryTestCrypto {
    fn encrypt(&self, plaintext: &[u8]) -> Result<Vec<u8>, VaultError> {
        let mut out = Vec::with_capacity(TEST_TAG.len() + plaintext.len());
        out.extend_from_slice(TEST_TAG);
        for &b in plaintext {
            out.push(b ^ TEST_KEY);
        }
        Ok(out)
    }

    fn decrypt(&self, ciphertext: &[u8]) -> Result<Vec<u8>, VaultError> {
        if ciphertext.len() < TEST_TAG.len() || &ciphertext[..4] != TEST_TAG {
            return Err(VaultError::Decrypt("invalid test ciphertext header".into()));
        }
        Ok(ciphertext[4..].iter().map(|b| b ^ TEST_KEY).collect())
    }
}

#[derive(Debug, Serialize, Deserialize, Default)]
struct SerializedVault {
    version: u32,
    entries: HashMap<String, String>,
}

/// Encrypted BYOK API key store persisting strictly ciphertext base64 strings.
pub struct KeyVault<C: SecretCrypto> {
    crypto: C,
    storage_path: Option<PathBuf>,
    encrypted_keys: RwLock<HashMap<ProviderKind, Vec<u8>>>,
}

impl<C: SecretCrypto> fmt::Debug for KeyVault<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let count = self.encrypted_keys.read().map(|g| g.len()).unwrap_or(0);
        f.debug_struct("KeyVault")
            .field("storage_path", &self.storage_path)
            .field("stored_provider_count", &count)
            .field("keys", &"[REDACTED]")
            .finish()
    }
}

impl<C: SecretCrypto> KeyVault<C> {
    pub fn new(crypto: C, storage_path: Option<PathBuf>) -> Result<Self, VaultError> {
        let vault = Self {
            crypto,
            storage_path,
            encrypted_keys: RwLock::new(HashMap::new()),
        };
        vault.reload()?;
        Ok(vault)
    }

    pub fn set_key(&self, kind: ProviderKind, api_key: &str) -> Result<(), VaultError> {
        let trimmed = api_key.trim();
        if trimmed.is_empty() {
            return self.remove_key(kind);
        }
        let ciphertext = self.crypto.encrypt(trimmed.as_bytes())?;
        if let Ok(mut guard) = self.encrypted_keys.write() {
            guard.insert(kind, ciphertext);
        }
        self.persist()
    }

    pub fn remove_key(&self, kind: ProviderKind) -> Result<(), VaultError> {
        if let Ok(mut guard) = self.encrypted_keys.write() {
            guard.remove(&kind);
        }
        self.persist()
    }

    pub fn reload(&self) -> Result<(), VaultError> {
        let Some(ref path) = self.storage_path else {
            return Ok(());
        };
        if !path.exists() {
            return Ok(());
        }
        let raw = fs::read_to_string(path)?;
        let parsed: SerializedVault = serde_json::from_str(&raw)?;
        let mut map = HashMap::new();
        for (id, b64) in parsed.entries {
            if let Some(kind) = kind_from_id(&id) {
                let bytes = base64_decode(&b64).map_err(VaultError::Decrypt)?;
                map.insert(kind, bytes);
            }
        }
        if let Ok(mut guard) = self.encrypted_keys.write() {
            *guard = map;
        }
        Ok(())
    }

    pub fn persist_to(&self, path: &Path) -> Result<(), VaultError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let entries = {
            let guard = self
                .encrypted_keys
                .read()
                .map_err(|_| VaultError::Encrypt("vault lock poisoned".into()))?;
            let mut out = HashMap::with_capacity(guard.len());
            for (&kind, cipher) in guard.iter() {
                out.insert(kind.id().to_string(), base64_encode(cipher));
            }
            out
        };
        let payload = SerializedVault {
            version: 1,
            entries,
        };
        let json = serde_json::to_string_pretty(&payload)?;
        let tmp = path.with_extension("vault.tmp");
        fs::write(&tmp, json.as_bytes())?;
        fs::rename(&tmp, path)?;
        Ok(())
    }

    fn persist(&self) -> Result<(), VaultError> {
        if let Some(ref path) = self.storage_path {
            self.persist_to(path)?;
        }
        Ok(())
    }
}

impl<C: SecretCrypto> ApiKeyLookup for KeyVault<C> {
    fn api_key(&self, kind: ProviderKind) -> Option<String> {
        let cipher = self
            .encrypted_keys
            .read()
            .ok()
            .and_then(|g| g.get(&kind).cloned())?;
        let plain = self.crypto.decrypt(&cipher).ok()?;
        String::from_utf8(plain)
            .ok()
            .filter(|s| !s.trim().is_empty())
    }
}

fn kind_from_id(id: &str) -> Option<ProviderKind> {
    match id {
        "byok_groq" => Some(ProviderKind::ByokGroq),
        "byok_openai" => Some(ProviderKind::ByokOpenAi),
        "byok_gemini" => Some(ProviderKind::ByokGemini),
        _ => None,
    }
}

const B64_ALPHA: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// Pure-Rust RFC 4648 Base64 encoder (avoids extra dependency).
pub fn base64_encode(input: &[u8]) -> String {
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(B64_ALPHA[((triple >> 18) & 0x3F) as usize] as char);
        out.push(B64_ALPHA[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(B64_ALPHA[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(B64_ALPHA[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// Pure-Rust RFC 4648 Base64 decoder.
pub fn base64_decode(input: &str) -> Result<Vec<u8>, String> {
    let clean: Vec<u8> = input.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
    if !clean.len().is_multiple_of(4) {
        return Err("invalid base64 length".into());
    }
    let mut out = Vec::with_capacity((clean.len() / 4) * 3);
    for chunk in clean.chunks(4) {
        let mut vals = [0u32; 4];
        let mut pad = 0usize;
        for i in 0..4 {
            let b = chunk[i];
            if b == b'=' {
                pad += 1;
                vals[i] = 0;
            } else if let Some(pos) = B64_ALPHA.iter().position(|&c| c == b) {
                if pad > 0 {
                    return Err("invalid base64 padding".into());
                }
                vals[i] = pos as u32;
            } else {
                return Err(format!("invalid base64 byte {b}"));
            }
        }
        if pad > 2 {
            return Err("too many padding bytes".into());
        }
        let triple = (vals[0] << 18) | (vals[1] << 12) | (vals[2] << 6) | vals[3];
        out.push(((triple >> 16) & 0xFF) as u8);
        if pad < 2 {
            out.push(((triple >> 8) & 0xFF) as u8);
        }
        if pad < 1 {
            out.push((triple & 0xFF) as u8);
        }
    }
    Ok(out)
}
