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
    "release-assets.githubusercontent.com",
    "github-releases.githubusercontent.com",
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
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GhAsset>,
}

fn parse_single_release_candidate(
    gh: GhRelease,
    preferred_asset: &str,
) -> Result<OtaRelease, String> {
    let tag = gh.tag_name.trim().to_string();
    let version = tag
        .strip_prefix('v')
        .or_else(|| tag.strip_prefix('V'))
        .unwrap_or(&tag)
        .to_string();

    if parse_version(&version).is_none() {
        return Err(format!("invalid release version tag: {tag:?}"));
    }

    if !gh.html_url.is_empty() && !is_allowed_ota_url(&gh.html_url) {
        return Err("release URL rejected: host not allowlisted".to_string());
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

    Ok(OtaRelease {
        version,
        tag,
        release_url: gh.html_url,
        notes: gh.body.unwrap_or_default(),
        asset,
        sha256sums_url,
    })
}

/// Parses a GitHub Releases API JSON response (single release object or array of releases)
/// and compares against `current_version`.
///
/// When given a JSON array (from `/releases?per_page=15`), drafts, prereleases, and releases
/// lacking the `preferred_asset` (e.g. legacy v0.1 releases) are skipped so the newest
/// compatible release is chosen.
pub fn parse_github_release(json: &str, current_version: &str, preferred_asset: &str) -> OtaStatus {
    let trimmed = json.trim_start();
    let cur = current_version.trim();

    if trimmed.starts_with('[') {
        let list: Vec<GhRelease> = match serde_json::from_str(trimmed) {
            Ok(items) => items,
            Err(err) => {
                return OtaStatus::Error {
                    message: format!("invalid release list JSON: {err}"),
                };
            }
        };

        let wanted_non_empty = !preferred_asset.trim().is_empty();
        let mut best: Option<OtaRelease> = None;

        for item in list {
            if item.draft || item.prerelease {
                continue;
            }
            let Ok(candidate) = parse_single_release_candidate(item, preferred_asset) else {
                continue;
            };
            if wanted_non_empty && candidate.asset.is_none() {
                continue;
            }
            if !is_newer_version(cur, &candidate.version) {
                continue;
            }
            let is_better = match &best {
                None => true,
                Some(existing) => is_newer_version(&existing.version, &candidate.version),
            };
            if is_better {
                best = Some(candidate);
            }
        }

        return match best {
            Some(release) => OtaStatus::UpdateAvailable {
                current_version: cur.to_string(),
                release,
            },
            None => OtaStatus::UpToDate {
                current_version: cur.to_string(),
            },
        };
    }

    let gh: GhRelease = match serde_json::from_str(trimmed) {
        Ok(r) => r,
        Err(err) => {
            return OtaStatus::Error {
                message: format!("invalid release JSON: {err}"),
            };
        }
    };

    let release = match parse_single_release_candidate(gh, preferred_asset) {
        Ok(r) => r,
        Err(message) => return OtaStatus::Error { message },
    };

    if !is_newer_version(cur, &release.version) {
        return OtaStatus::UpToDate {
            current_version: cur.to_string(),
        };
    }

    OtaStatus::UpdateAvailable {
        current_version: cur.to_string(),
        release,
    }
}

/// Extracts the release tag from a GitHub `/releases/latest` redirect URL
/// (e.g. `https://github.com/owner/repo/releases/tag/v0.0.21` -> `Some("v0.0.21")`).
///
/// Rejects non-HTTPS URLs, non-allowlisted hosts, and tags that do not match the expected repo.
pub fn parse_release_tag_from_url(final_url: &str, repo: &str) -> Option<String> {
    let url = final_url.trim();
    if !is_allowed_ota_url(url) {
        return None;
    }
    let repo_clean = repo.trim().trim_matches('/');
    if repo_clean.is_empty() || !repo_clean.contains('/') {
        return None;
    }
    let without_scheme = url.strip_prefix("https://")?;
    let (authority, path_rest) = without_scheme.split_once('/')?;
    let host = authority
        .strip_suffix(":443")
        .unwrap_or(authority)
        .to_ascii_lowercase();
    if host != "github.com" {
        return None;
    }
    let path_only = path_rest.split(['?', '#']).next().unwrap_or(path_rest);
    let prefix = format!("{repo_clean}/releases/tag/");
    if path_only.len() <= prefix.len() {
        return None;
    }
    if !path_only[..prefix.len()].eq_ignore_ascii_case(&prefix) {
        return None;
    }
    let tag = path_only[prefix.len()..].trim_end_matches('/').trim();
    if tag.is_empty() || tag.contains('/') || tag.contains("..") {
        return None;
    }
    parse_version(tag)?;
    Some(tag.to_string())
}

/// Builds an [`OtaStatus`] from a resolved release tag using direct GitHub download URLs
/// (zero REST API quota consumed).
pub fn build_direct_ota_status(
    repo: &str,
    tag: &str,
    current_version: &str,
    preferred_asset: &str,
) -> OtaStatus {
    let repo_clean = repo.trim().trim_matches('/');
    let tag_clean = tag.trim();
    let cur = current_version.trim();
    if repo_clean.is_empty() || !repo_clean.contains('/') || parse_version(tag_clean).is_none() {
        return OtaStatus::Error {
            message: format!("invalid release tag or repo: {repo_clean:?} / {tag_clean:?}"),
        };
    }
    let version = tag_clean
        .strip_prefix('v')
        .or_else(|| tag_clean.strip_prefix('V'))
        .unwrap_or(tag_clean)
        .to_string();
    if !is_newer_version(cur, &version) {
        return OtaStatus::UpToDate {
            current_version: cur.to_string(),
        };
    }

    let release_url = format!("https://github.com/{repo_clean}/releases/tag/{tag_clean}");
    let sums_url =
        format!("https://github.com/{repo_clean}/releases/download/{tag_clean}/SHA256SUMS.txt");
    let asset_name = preferred_asset.trim();
    let asset = if asset_name.is_empty() {
        None
    } else {
        let dl_url =
            format!("https://github.com/{repo_clean}/releases/download/{tag_clean}/{asset_name}");
        if !is_allowed_ota_url(&dl_url) {
            return OtaStatus::Error {
                message: "release download URL rejected: host not allowlisted".to_string(),
            };
        }
        Some(ReleaseAsset {
            name: asset_name.to_string(),
            url: dl_url,
            size: 0,
        })
    };

    if !is_allowed_ota_url(&release_url) || !is_allowed_ota_url(&sums_url) {
        return OtaStatus::Error {
            message: "release URL rejected: host not allowlisted".to_string(),
        };
    }

    OtaStatus::UpdateAvailable {
        current_version: cur.to_string(),
        release: OtaRelease {
            version,
            tag: tag_clean.to_string(),
            release_url,
            notes: String::new(),
            asset,
            sha256sums_url: Some(sums_url),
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
