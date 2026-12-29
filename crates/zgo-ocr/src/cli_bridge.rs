//! Read-only subprocess bridge for official local AI CLI agents (`claude`, `gemini`, `codex`, `opencode`).
//!
//! Security & ToS 2026 guarantees:
//! - Never reads/scrapes OAuth tokens or credential files from `~/.claude`, `~/.gemini`, `~/.codex`, etc.
//! - Never invokes a shell (`sh -c` / `cmd /c`) — always passes argv directly.
//! - Never passes `--yolo` / `--dangerously-skip-permissions`.
//! - Stages input files safely inside an isolated temporary directory cleaned up via `Drop`.
//! - Blocked fail-closed when `PrivacyMode::LocalOnly` is active.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::privacy::{PrivacyMode, TransportTarget, assert_transport_allowed};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CliAgentInfo {
    pub id: String,
    pub label: String,
    pub path: String,
    pub available: bool,
    pub supports_pdf_native: bool,
    pub supports_json_schema: bool,
}

const KNOWN_AGENTS: &[(&str, &str, bool, bool)] = &[
    ("claude", "Trợ lý CLI (Claude)", true, true),
    ("gemini", "Trợ lý CLI (Gemini)", true, false),
    ("codex", "Trợ lý CLI (Codex)", false, true),
    ("opencode", "Trợ lý CLI (OpenCode)", true, false),
];

fn find_in_path(bin: &str) -> Option<PathBuf> {
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let candidate = dir.join(bin);
        if candidate.is_file() {
            return Some(candidate);
        }
        #[cfg(target_os = "windows")]
        for ext in ["exe", "cmd"] {
            let c = dir.join(format!("{bin}.{ext}"));
            if c.is_file() {
                return Some(c);
            }
        }
    }
    None
}

/// Discovers official CLI binaries installed on the host `PATH`.
pub fn list_installed_cli_agents() -> Vec<CliAgentInfo> {
    KNOWN_AGENTS
        .iter()
        .map(|&(id, label, pdf, schema)| {
            let found = find_in_path(id);
            CliAgentInfo {
                id: id.to_string(),
                label: label.to_string(),
                path: found
                    .as_ref()
                    .map(|p| p.to_string_lossy().to_string())
                    .unwrap_or_default(),
                available: found.is_some(),
                supports_pdf_native: pdf,
                supports_json_schema: schema,
            }
        })
        .collect()
}

struct StageDirGuard(PathBuf);

impl Drop for StageDirGuard {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Builds exact read-only argv vector for an official CLI agent (exposed for security unit tests).
pub fn build_cli_argv(
    agent_id: &str,
    staged_files: &[String],
    prompt: &str,
    schema_json: &str,
    schema_file_name: &str,
) -> Result<Vec<String>, String> {
    match agent_id {
        "claude" => {
            let file_note = if staged_files.is_empty() {
                prompt.to_string()
            } else {
                format!("Đọc tệp: {}. Yêu cầu: {prompt}", staged_files.join(", "))
            };
            Ok(vec![
                "-p".to_string(),
                file_note,
                "--output-format".to_string(),
                "json".to_string(),
                "--json-schema".to_string(),
                schema_json.to_string(),
                "--allowedTools".to_string(),
                "Read".to_string(),
            ])
        }
        "gemini" => {
            let mut full = prompt.to_string();
            for sf in staged_files {
                full.push(' ');
                full.push('@');
                full.push_str(sf);
            }
            Ok(vec![
                "-p".to_string(),
                full,
                "--output-format".to_string(),
                "json".to_string(),
            ])
        }
        "codex" => {
            let mut args = vec![
                "exec".to_string(),
                prompt.to_string(),
                "--output-schema".to_string(),
                schema_file_name.to_string(),
                "--json".to_string(),
                "--sandbox".to_string(),
                "read-only".to_string(),
            ];
            for sf in staged_files {
                args.push("--image".to_string());
                args.push(sf.clone());
            }
            Ok(args)
        }
        "opencode" => {
            let mut args = vec![
                "run".to_string(),
                prompt.to_string(),
                "--format".to_string(),
                "json".to_string(),
            ];
            for sf in staged_files {
                args.push("--file".to_string());
                args.push(sf.clone());
            }
            Ok(args)
        }
        other => Err(format!("Trợ lý CLI không được hỗ trợ: {other}")),
    }
}

/// Runs an official CLI agent in read-only mode against sanitized copies inside an isolated temp dir.
pub fn run_cli_extract(
    privacy_mode: PrivacyMode,
    agent_id: &str,
    input_paths: &[PathBuf],
    prompt: &str,
    schema_json: &str,
    timeout_ms: u32,
) -> Result<String, String> {
    assert_transport_allowed(privacy_mode, TransportTarget::CliAgent(agent_id))
        .map_err(|e| e.to_string())?;

    let bin = find_in_path(agent_id)
        .ok_or_else(|| format!("Không tìm thấy lệnh '{agent_id}' trong PATH hệ thống."))?;

    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let stage_dir =
        std::env::temp_dir().join(format!("zgo_ocr_stage_{}_{}", std::process::id(), nonce));
    fs::create_dir_all(&stage_dir).map_err(|e| format!("Không tạo được thư mục tạm: {e}"))?;
    let _guard = StageDirGuard(stage_dir.clone());

    let mut staged_names = Vec::with_capacity(input_paths.len());
    for (idx, src) in input_paths.iter().enumerate() {
        let ext = src
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.to_ascii_lowercase())
            .filter(|e| matches!(e.as_str(), "pdf" | "png" | "jpg" | "jpeg" | "webp"))
            .unwrap_or_else(|| "bin".to_string());
        let safe_name = format!("input_{:02}.{ext}", idx + 1);
        let dst = stage_dir.join(&safe_name);
        fs::copy(src, &dst).map_err(|e| format!("Không sao chép được tệp đầu vào: {e}"))?;
        set_readonly_best_effort(&dst);
        staged_names.push(safe_name);
    }

    let schema_file = "schema.json";
    fs::write(stage_dir.join(schema_file), schema_json)
        .map_err(|e| format!("Không ghi được schema.json tạm: {e}"))?;

    let argv = build_cli_argv(agent_id, &staged_names, prompt, schema_json, schema_file)?;

    let mut child = Command::new(&bin)
        .args(&argv)
        .current_dir(&stage_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("Không khởi chạy được '{agent_id}': {e}"))?;

    let deadline = Instant::now() + Duration::from_millis(timeout_ms.clamp(5_000, 300_000) as u64);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let output = child.wait_with_output().map_err(|e| e.to_string())?;
                if !status.success() {
                    let stderr = String::from_utf8_lossy(&output.stderr);
                    let brief: String = stderr.chars().take(240).collect();
                    return Err(format!("'{agent_id}' thoát với lỗi: {brief}"));
                }
                return Ok(String::from_utf8_lossy(&output.stdout).to_string());
            }
            Ok(None) => {
                if Instant::now() >= deadline {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!("'{agent_id}' quá thời gian chờ."));
                }
                std::thread::sleep(Duration::from_millis(80));
            }
            Err(e) => {
                let _ = child.kill();
                return Err(format!("Lỗi theo dõi tiến trình '{agent_id}': {e}"));
            }
        }
    }
}

fn set_readonly_best_effort(path: &Path) {
    if let Ok(meta) = fs::metadata(path) {
        let mut perms = meta.permissions();
        perms.set_readonly(true);
        let _ = fs::set_permissions(path, perms);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cli_argv_never_uses_unsafe_flags_or_shell() {
        for (agent, _, _, _) in KNOWN_AGENTS {
            let argv = build_cli_argv(
                agent,
                &["input_01.pdf".into()],
                "trich xuat; rm -rf / $(whoami)",
                r#"{"type":"object"}"#,
                "schema.json",
            )
            .unwrap();
            for token in &argv {
                assert_ne!(token, "--yolo");
                assert_ne!(token, "--dangerously-skip-permissions");
                assert_ne!(token, "sh");
                assert_ne!(token, "cmd");
            }
        }
        assert!(
            run_cli_extract(PrivacyMode::LocalOnly, "claude", &[], "test", "{}", 10_000).is_err()
        );
    }
}
