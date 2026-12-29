//! Fail-closed per-session privacy gate enforced inside Rust before any outbound network or CLI call.

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyMode {
    /// Default safe mode for confidential documents: only OS native OCR, offline packs,
    /// and strict loopback HTTP (`localhost`, `127.0.0.1`, `[::1]`).
    #[default]
    LocalOnly,
    /// Explicitly enabled by the user for the current session: allows BYOK cloud APIs and CLI agents.
    CloudAllowed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransportTarget<'a> {
    HttpUrl(&'a str),
    CliAgent(&'a str),
    LocalNative,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PrivacyError {
    #[error("Chế độ Cục bộ 100% đang bật: đã chặn kết nối ra ngoài ({0}).")]
    BlockedExternalHost(String),
    #[error("Chế độ Cục bộ 100% đang bật: đã chặn gọi trợ lý CLI '{0}'.")]
    BlockedCliAgent(String),
    #[error("URL không hợp lệ hoặc không được phép: {0}")]
    InvalidUrl(String),
}

/// Returns `true` strictly for loopback hosts (`localhost`, `127.0.0.1`, `::1`).
pub fn is_loopback_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let Some(rest) = lower
        .strip_prefix("http://")
        .or_else(|| lower.strip_prefix("https://"))
    else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = if let Some(after_open) = authority.strip_prefix('[') {
        after_open.split(']').next().unwrap_or("")
    } else {
        authority.split(':').next().unwrap_or("")
    };
    matches!(host, "localhost" | "127.0.0.1" | "::1")
}

/// Validates URL scheme safety (`https://` anywhere or `http://` on loopback only).
pub fn validate_http_endpoint(url: &str) -> Result<bool, PrivacyError> {
    let trimmed = url.trim();
    if trimmed.is_empty() {
        return Err(PrivacyError::InvalidUrl("URL trống.".into()));
    }
    let lower = trimmed.to_ascii_lowercase();
    if is_loopback_url(&lower) {
        return Ok(true);
    }
    if let Some(rest) = lower.strip_prefix("https://") {
        let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
        if authority.is_empty() || authority.contains('@') {
            return Err(PrivacyError::InvalidUrl(trimmed.to_string()));
        }
        return Ok(false);
    }
    Err(PrivacyError::InvalidUrl(
        "Chỉ cho phép https:// hoặc http:// loopback cục bộ.".into(),
    ))
}

/// Enforces `PrivacyMode` fail-closed before constructing outbound requests or spawning CLI agents.
pub fn assert_transport_allowed(
    mode: PrivacyMode,
    target: TransportTarget<'_>,
) -> Result<(), PrivacyError> {
    match target {
        TransportTarget::LocalNative => Ok(()),
        TransportTarget::HttpUrl(url) => {
            let is_loopback = validate_http_endpoint(url)?;
            if mode == PrivacyMode::LocalOnly && !is_loopback {
                return Err(PrivacyError::BlockedExternalHost(extract_host_for_message(
                    url,
                )));
            }
            Ok(())
        }
        TransportTarget::CliAgent(agent_id) => {
            if mode == PrivacyMode::LocalOnly {
                return Err(PrivacyError::BlockedCliAgent(agent_id.to_string()));
            }
            Ok(())
        }
    }
}

fn extract_host_for_message(url: &str) -> String {
    let lower = url.trim().to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"))
        .unwrap_or(&lower);
    rest.split(['/', '?', '#'])
        .next()
        .unwrap_or("unknown")
        .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn local_only_blocks_external_and_allows_loopback() {
        assert!(
            assert_transport_allowed(
                PrivacyMode::LocalOnly,
                TransportTarget::HttpUrl("http://127.0.0.1:11434/v1/chat/completions")
            )
            .is_ok()
        );
        assert!(
            assert_transport_allowed(
                PrivacyMode::LocalOnly,
                TransportTarget::HttpUrl("http://localhost:1234/v1/chat/completions")
            )
            .is_ok()
        );
        assert!(
            assert_transport_allowed(
                PrivacyMode::LocalOnly,
                TransportTarget::HttpUrl("http://[::1]:8080/v1/chat/completions")
            )
            .is_ok()
        );
        assert!(
            assert_transport_allowed(PrivacyMode::LocalOnly, TransportTarget::LocalNative).is_ok()
        );
        assert!(
            assert_transport_allowed(
                PrivacyMode::LocalOnly,
                TransportTarget::HttpUrl("https://generativelanguage.googleapis.com/v1beta/models")
            )
            .is_err()
        );
        assert!(
            assert_transport_allowed(
                PrivacyMode::LocalOnly,
                TransportTarget::HttpUrl("http://127.0.0.1@evil.example/v1")
            )
            .is_err()
        );
        assert!(
            assert_transport_allowed(PrivacyMode::LocalOnly, TransportTarget::CliAgent("claude"))
                .is_err()
        );
        assert!(
            assert_transport_allowed(
                PrivacyMode::CloudAllowed,
                TransportTarget::CliAgent("claude")
            )
            .is_ok()
        );
        assert!(
            assert_transport_allowed(
                PrivacyMode::CloudAllowed,
                TransportTarget::HttpUrl("http://api.example.com/v1")
            )
            .is_err()
        );
    }
}
