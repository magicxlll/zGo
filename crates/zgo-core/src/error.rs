use std::io;

use thiserror::Error;

/// Errors returned by `zgo-core` configuration and conversion operations.
#[derive(Debug, Error)]
pub enum CoreError {
    /// Filesystem I/O failure while reading or writing configuration.
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    /// JSON serialization or deserialization failure.
    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),

    /// Invalid configuration payload or field value.
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    /// Clipboard/text charset conversion failure.
    #[error("text conversion failed: {0}")]
    ConvertFailed(String),
}
