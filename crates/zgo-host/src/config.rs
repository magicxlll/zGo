//! Non-secret host configuration persistence (`HostConfig`, zero API key fields).

use std::fs;
use std::io::Write;
use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;
use zgo_translate::{GlossaryEntry, ProviderConfig, TonePreset};
use zgo_tsf::ipc::SharedConfigSnapshot;

#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("failed to read config: {0}")]
    Io(#[from] std::io::Error),
    #[error("invalid config json: {0}")]
    Json(#[from] serde_json::Error),
}

/// Translation settings persisted in JSON (all BYOK secrets stored separately via DPAPI `KeyVault`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TranslationHostConfig {
    pub providers: Vec<ProviderConfig>,
    pub source_lang: String,
    pub target_lang: String,
    pub tone: TonePreset,
    pub glossary: Vec<GlossaryEntry>,
    pub preserve_case: bool,
    pub replace_selection_in_place: bool,
}

impl Default for TranslationHostConfig {
    fn default() -> Self {
        Self {
            providers: ProviderConfig::default_list(),
            source_lang: "auto".to_string(),
            target_lang: "vi".to_string(),
            tone: TonePreset::Natural,
            glossary: Vec::new(),
            preserve_case: true,
            replace_selection_in_place: false,
        }
    }
}

/// Complete user-session host configuration serialized cleanly without secrets.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct HostConfig {
    pub ime: SharedConfigSnapshot,
    pub translation: TranslationHostConfig,
}

impl HostConfig {
    pub fn load_or_default(path: &Path) -> Result<Self, ConfigError> {
        if !path.exists() {
            return Ok(Self::default());
        }
        let raw = fs::read_to_string(path)?;
        Ok(serde_json::from_str(&raw)?)
    }

    /// Writes `HostConfig` atomically via a temporary sibling file + rename.
    pub fn save_atomic(&self, path: &Path) -> Result<(), ConfigError> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(self)?;
        let tmp = path.with_extension("json.tmp");
        {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(json.as_bytes())?;
            file.sync_all()?;
        }
        fs::rename(&tmp, path)?;
        Ok(())
    }
}
