use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::CoreError;

const ALLOWED_OTA_HOSTS: &[&str] = &[
    "github.com",
    "api.github.com",
    "objects.githubusercontent.com",
];

/// Downloadable release asset metadata parsed from GitHub Releases.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ReleaseAsset {
    pub name: String,
    pub url: String,
    pub size: u64,
}

/// Verified metadata for a newer GitHub release.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OtaRelease {
    pub version: String,
    pub tag: String,
    pub release_url: String,
    pub notes: String,
    pub asset: Option<ReleaseAsset>,
    pub sha256sums_url: Option<String>,
}

/// Result of checking a GitHub Releases payload against the current version.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum OtaStatus {
    UpToDate {
        current_version: String,
    },
    UpdateAvailable {
        current_version: String,
        release: OtaRelease,
    },
    Error {
        message: String,
    },
}

/// Checks that `url` uses `https://`, carries no userinfo, and targets an allowlisted GitHub host.
pub fn is_allowed_ota_url(url: &str) -> bool {
    let Some(rest) = url.strip_prefix("https://") else {
        return false;
    };
    if rest.bytes().any(|b| b <= b' ' || b == 0x7f) {
        return false;
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.is_empty() || authority.contains('@') {
        return false;
    }
    let host = authority
        .strip_suffix(":443")
        .unwrap_or(authority)
        .to_ascii_lowercase();
    ALLOWED_OTA_HOSTS.contains(&host.as_str())
}

#[derive(Debug, PartialEq, Eq)]
struct ParsedVersion<'a> {
    major: u64,
    minor: u64,
    patch: u64,
    prerelease: Option<&'a str>,
}

fn parse_version(raw: &str) -> Option<ParsedVersion<'_>> {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix('v')
        .or_else(|| trimmed.strip_prefix('V'))
        .unwrap_or(trimmed);
    let without_build = stripped.split('+').next().unwrap_or(stripped);
    let (core, prerelease) = match without_build.split_once('-') {
        Some((c, pre)) if !pre.is_empty() => (c, Some(pre)),
        Some((c, _)) => (c, None),
        None => (without_build, None),
    };
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some(ParsedVersion {
        major,
        minor,
        patch,
        prerelease,
    })
}

/// Returns `true` if `candidate` is strictly newer than `current` under SemVer rules.
pub fn is_newer_version(current: &str, candidate: &str) -> bool {
    let (Some(cur), Some(cand)) = (parse_version(current), parse_version(candidate)) else {
        return false;
    };
    let cur_core = (cur.major, cur.minor, cur.patch);
    let cand_core = (cand.major, cand.minor, cand.patch);
    if cand_core != cur_core {
        return cand_core > cur_core;
    }
    match (cur.prerelease, cand.prerelease) {
        (Some(_), None) => true,
        (Some(a), Some(b)) => b > a,
        _ => false,
    }
}

#[derive(Deserialize)]
struct GhAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

#[derive(Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    html_url: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

/// Parses a GitHub Releases API JSON response and compares against `current_version`.
pub fn parse_github_release(json: &str, current_version: &str, preferred_asset: &str) -> OtaStatus {
    let gh: GhRelease = match serde_json::from_str(json) {
        Ok(r) => r,
        Err(err) => {
            return OtaStatus::Error {
                message: format!("invalid release JSON: {err}"),
            };
        }
    };

    let tag = gh.tag_name.trim().to_string();
    let version = tag
        .strip_prefix('v')
        .or_else(|| tag.strip_prefix('V'))
        .unwrap_or(&tag)
        .to_string();

    if parse_version(&version).is_none() {
        return OtaStatus::Error {
            message: format!("invalid release version tag: {tag:?}"),
        };
    }

    if !gh.html_url.is_empty() && !is_allowed_ota_url(&gh.html_url) {
        return OtaStatus::Error {
            message: "release URL rejected: host not allowlisted".to_string(),
        };
    }

    if !is_newer_version(current_version, &version) {
        return OtaStatus::UpToDate {
            current_version: current_version.trim().to_string(),
        };
    }

    let wanted = preferred_asset.trim();
    let mut asset: Option<ReleaseAsset> = None;
    let mut sha256sums_url: Option<String> = None;

    for item in &gh.assets {
        let name = item.name.trim();
        let url = item.browser_download_url.trim();
        if !is_allowed_ota_url(url) {
            continue;
        }
        if !wanted.is_empty() && name.eq_ignore_ascii_case(wanted) {
            asset = Some(ReleaseAsset {
                name: name.to_string(),
                url: url.to_string(),
                size: item.size,
            });
        }
        if name.eq_ignore_ascii_case("SHA256SUMS") || name.eq_ignore_ascii_case("SHA256SUMS.txt") {
            sha256sums_url = Some(url.to_string());
        }
    }

    OtaStatus::UpdateAvailable {
        current_version: current_version.trim().to_string(),
        release: OtaRelease {
            version,
            tag,
            release_url: gh.html_url,
            notes: gh.body.unwrap_or_default(),
            asset,
            sha256sums_url,
        },
    }
}

/// Extracts the expected lowercase 64-char SHA-256 hex digest for `asset_name` from a
/// `SHA256SUMS` text file.
pub fn parse_sha256sums(content: &str, asset_name: &str) -> Option<String> {
    let target = asset_name
        .trim()
        .strip_prefix("./")
        .unwrap_or(asset_name.trim());
    if target.is_empty() {
        return None;
    }
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        let mut parts = trimmed.splitn(2, char::is_whitespace);
        let hex = parts.next()?.trim();
        let rest = parts.next()?.trim();
        let name = rest
            .strip_prefix('*')
            .unwrap_or(rest)
            .trim()
            .strip_prefix("./")
            .unwrap_or_else(|| rest.strip_prefix('*').unwrap_or(rest).trim());
        if name.eq_ignore_ascii_case(target)
            && hex.len() == 64
            && hex.bytes().all(|b| b.is_ascii_hexdigit())
        {
            return Some(hex.to_ascii_lowercase());
        }
    }
    None
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn decode_sha256_hex(hex: &str) -> Option<[u8; 32]> {
    let bytes = hex.trim().as_bytes();
    if bytes.len() != 64 {
        return None;
    }
    let mut out = [0u8; 32];
    for (i, slot) in out.iter_mut().enumerate() {
        let hi = hex_val(bytes[i * 2])?;
        let lo = hex_val(bytes[i * 2 + 1])?;
        *slot = (hi << 4) | lo;
    }
    Some(out)
}

fn bytes_to_hex_lower(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

/// Computes the lowercase SHA-256 hex digest of a file using streaming 64 KiB reads.
pub fn sha256_file_hex(path: &Path) -> Result<String, CoreError> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    let digest = hasher.finalize();
    Ok(bytes_to_hex_lower(&digest))
}

/// Constant-time comparison of two 64-character SHA-256 hex digests.
pub fn verify_sha256_hex(actual: &str, expected: &str) -> bool {
    let (Some(a), Some(b)) = (decode_sha256_hex(actual), decode_sha256_hex(expected)) else {
        return false;
    };
    let mut diff = 0u8;
    for i in 0..32 {
        diff |= a[i] ^ b[i];
    }
    diff == 0
}

/// Verifies `file_path` against `asset_name`'s entry inside `sha256sums_text`.
pub fn verify_file_sha256sums(
    file_path: &Path,
    sha256sums_text: &str,
    asset_name: &str,
) -> Result<bool, CoreError> {
    let Some(expected) = parse_sha256sums(sha256sums_text, asset_name) else {
        return Ok(false);
    };
    let actual = sha256_file_hex(file_path)?;
    Ok(verify_sha256_hex(&actual, &expected))
}
