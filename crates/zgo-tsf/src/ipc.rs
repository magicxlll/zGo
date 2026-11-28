//! AppContainer-compatible IPC primitives (`ShmConfigBuffer` + Named Pipe framing).

use std::sync::atomic::{fence, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use zgo_core::{EngineSettings, InputMethod};

/// Shared memory mapping name (read-only for `zgo_tsf.dll`, written by `zgo-host.exe`).
pub const SHM_NAME: &str = "Local\\zGo_Config_Shm_v1";

/// Control Named Pipe path (`zgo_tsf.dll` -> `zgo-host.exe`).
pub const PIPE_NAME: &str = "\\\\.\\pipe\\zGo_Control_Pipe_v1";

/// AppContainer-readable SDDL for Shared Memory (`ALL APPLICATION PACKAGES` `S-1-15-2-1` Read, Users/Admins RW).
pub const SDDL_SHM_APPCONTAINER_READ: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;IU)(A;;GR;;;AC)";

/// AppContainer-accessible SDDL for Named Pipe (`S-1-15-2-1` R/W + Interactive User).
pub const SDDL_PIPE_APPCONTAINER_RW: &str = "D:(A;;GA;;;SY)(A;;GA;;;BA)(A;;GA;;;IU)(A;;GRGW;;;AC)";

pub const SHM_MAGIC: u32 = 0x5A47_4F31; // "ZGO1"
pub const SHM_VERSION: u32 = 1;
pub const SHM_PAYLOAD_CAP: usize = 65_504;
pub const MAX_PIPE_FRAME_BYTES: usize = 65_536;

/// How `zgo-tsf` presents text edits inside a target TSF context.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PresentationMode {
    #[default]
    CompositionUnderline,
    DirectCommit,
}

/// Visual underline style during `CompositionUnderline` mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum UnderlineStyle {
    #[default]
    Dot,
    Solid,
    None,
}

/// Coarse UI Automation / focus control classification passed from host or test harness.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum UiaControlKind {
    #[default]
    Unknown,
    Edit,
    Document,
    ComboBox,
    Terminal,
    Password,
    ButtonOrMenu,
    Custom,
}

/// Per-application / Window-Title / UIA-ControlType rule evaluated by both `zgo-host` and `zgo-tsf`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AppRule {
    pub name: String,
    #[serde(default)]
    pub process_pattern: String,
    #[serde(default)]
    pub title_contains: Option<String>,
    #[serde(default)]
    pub uia_control_type: Option<UiaControlKind>,
    #[serde(default)]
    pub presentation_mode: Option<PresentationMode>,
    #[serde(default)]
    pub vietnamese_enabled: Option<bool>,
    #[serde(default)]
    pub input_method: Option<InputMethod>,
    #[serde(default)]
    pub priority: i32,
    #[serde(default = "default_true")]
    pub enabled: bool,
}

fn default_true() -> bool {
    true
}

impl AppRule {
    /// Returns true if this rule is enabled and matches `(process_name, window_title, uia_control)`.
    pub fn matches(
        &self,
        process_name: &str,
        window_title: &str,
        uia_control: UiaControlKind,
    ) -> bool {
        if !self.enabled {
            return false;
        }
        let proc_pat = self.process_pattern.trim();
        if !proc_pat.is_empty() && proc_pat != "*" {
            let proc_base = basename_ascii(process_name);
            let pat_base = basename_ascii(proc_pat);
            if proc_base.is_empty() || !glob_match_ascii_ci(pat_base, proc_base) {
                return false;
            }
        }
        if let Some(title_sub) = self.title_contains.as_deref() {
            let needle = title_sub.trim();
            if !needle.is_empty() && !contains_ascii_ci(window_title, needle) {
                return false;
            }
        }
        if let Some(expected_uia) = self.uia_control_type {
            if uia_control != expected_uia {
                return false;
            }
        }
        true
    }

    /// Specificity score used as tie-breaker when priorities are equal.
    pub fn specificity(&self) -> u8 {
        let mut score = 0u8;
        let pat = self.process_pattern.trim();
        if !pat.is_empty() && pat != "*" {
            score += 1;
        }
        if self
            .title_contains
            .as_deref()
            .is_some_and(|t| !t.trim().is_empty())
        {
            score += 2;
        }
        if self.uia_control_type.is_some() {
            score += 4;
        }
        score
    }
}

fn basename_ascii(path: &str) -> &str {
    path.rsplit(['\\', '/']).next().unwrap_or(path)
}

fn contains_ascii_ci(haystack: &str, needle: &str) -> bool {
    haystack
        .to_ascii_lowercase()
        .contains(&needle.to_ascii_lowercase())
}

/// Case-insensitive ASCII glob matcher supporting `*` and `?`.
pub fn glob_match_ascii_ci(pattern: &str, text: &str) -> bool {
    let p: Vec<u8> = pattern
        .as_bytes()
        .iter()
        .map(|b| b.to_ascii_lowercase())
        .collect();
    let t: Vec<u8> = text
        .as_bytes()
        .iter()
        .map(|b| b.to_ascii_lowercase())
        .collect();
    let (mut pi, mut ti) = (0usize, 0usize);
    let (mut star_p, mut star_t) = (None, 0usize);

    while ti < t.len() {
        if pi < p.len() && (p[pi] == b'?' || p[pi] == t[ti]) {
            pi += 1;
            ti += 1;
        } else if pi < p.len() && p[pi] == b'*' {
            star_p = Some(pi);
            pi += 1;
            star_t = ti;
        } else if let Some(sp) = star_p {
            pi = sp + 1;
            star_t += 1;
            ti = star_t;
        } else {
            return false;
        }
    }
    while pi < p.len() && p[pi] == b'*' {
        pi += 1;
    }
    pi == p.len()
}

/// Configuration snapshot published atomically from `zgo-host.exe` to all loaded `zgo_tsf.dll` instances.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SharedConfigSnapshot {
    pub settings: EngineSettings,
    pub presentation_mode: PresentationMode,
    pub underline_style: UnderlineStyle,
    pub user_dictionary: Vec<String>,
    pub macros: Vec<(String, String)>,
    pub direct_commit_apps: Vec<String>,
    #[serde(default)]
    pub app_rules: Vec<AppRule>,
    #[serde(default)]
    pub active_process_name: String,
    #[serde(default)]
    pub active_window_title: String,
    #[serde(default)]
    pub active_uia_control: UiaControlKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ShmError {
    WriteInProgress,
    InvalidHeader,
    PayloadTooLarge,
    ChecksumMismatch,
    SerializeError(String),
    DeserializeError(String),
}

/// 64 KB seqlock-protected shared memory layout (`#[repr(C)]`, zero external deps).
#[repr(C)]
pub struct ShmConfigBuffer {
    pub magic: u32,
    pub version: u32,
    pub generation: AtomicU64,
    pub payload_len: u32,
    pub checksum_crc32: u32,
    pub reserved: [u8; 8],
    pub payload: [u8; SHM_PAYLOAD_CAP],
}

impl Default for ShmConfigBuffer {
    fn default() -> Self {
        Self {
            magic: SHM_MAGIC,
            version: SHM_VERSION,
            generation: AtomicU64::new(0),
            payload_len: 0,
            checksum_crc32: 0,
            reserved: [0; 8],
            payload: [0; SHM_PAYLOAD_CAP],
        }
    }
}

impl ShmConfigBuffer {
    /// Allocates an empty zero-initialized buffer inside a `Box` (avoids 64 KB stack blowup).
    pub fn new_boxed() -> Box<Self> {
        let mut boxed = Box::new(Self {
            magic: SHM_MAGIC,
            version: SHM_VERSION,
            generation: AtomicU64::new(0),
            payload_len: 0,
            checksum_crc32: 0,
            reserved: [0; 8],
            payload: [0; SHM_PAYLOAD_CAP],
        });
        boxed.magic = SHM_MAGIC;
        boxed.version = SHM_VERSION;
        boxed
    }

    /// Publishes `snapshot` using a seqlock protocol (even `generation` = quiescent snapshot).
    pub fn write_snapshot(&mut self, snapshot: &SharedConfigSnapshot) -> Result<u64, ShmError> {
        let encoded =
            serde_json::to_vec(snapshot).map_err(|e| ShmError::SerializeError(e.to_string()))?;
        if encoded.len() > SHM_PAYLOAD_CAP {
            return Err(ShmError::PayloadTooLarge);
        }

        let current = self.generation.load(Ordering::Relaxed);
        let odd_gen = (current & !1).wrapping_add(1);
        self.generation.store(odd_gen, Ordering::Release);
        fence(Ordering::Release);

        self.magic = SHM_MAGIC;
        self.version = SHM_VERSION;
        self.payload_len = encoded.len() as u32;
        self.checksum_crc32 = crc32_ieee(&encoded);
        self.payload[..encoded.len()].copy_from_slice(&encoded);

        fence(Ordering::Release);
        let even_gen = odd_gen.wrapping_add(1);
        self.generation.store(even_gen, Ordering::Release);
        Ok(even_gen)
    }

    /// Reads an updated snapshot in `O(1)` if `generation != last_gen` and `generation != 0`.
    pub fn try_read_snapshot(
        &self,
        last_gen: u64,
    ) -> Result<Option<(u64, SharedConfigSnapshot)>, ShmError> {
        let g1 = self.generation.load(Ordering::Acquire);
        if g1 == 0 || g1 == last_gen {
            return Ok(None);
        }
        if (g1 & 1) != 0 {
            return Err(ShmError::WriteInProgress);
        }

        if self.magic != SHM_MAGIC || self.version != SHM_VERSION {
            return Err(ShmError::InvalidHeader);
        }
        let len = self.payload_len as usize;
        if len > SHM_PAYLOAD_CAP {
            return Err(ShmError::PayloadTooLarge);
        }
        let expected_crc = self.checksum_crc32;
        let local_copy = self.payload[..len].to_vec();

        fence(Ordering::Acquire);
        let g2 = self.generation.load(Ordering::Acquire);
        if g1 != g2 {
            return Err(ShmError::WriteInProgress);
        }

        if crc32_ieee(&local_copy) != expected_crc {
            return Err(ShmError::ChecksumMismatch);
        }

        let snapshot: SharedConfigSnapshot = serde_json::from_slice(&local_copy)
            .map_err(|e| ShmError::DeserializeError(e.to_string()))?;
        Ok(Some((g1, snapshot)))
    }
}

/// Control messages sent from `zgo_tsf.dll` to `zgo-host.exe` over `PIPE_NAME`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum IpcCommand {
    ToggleVietnamese {
        enabled: bool,
    },
    TriggerTranslate,
    Ping,
    ActiveProcessChanged {
        process_name: String,
    },
    ActiveContextChanged {
        process_name: String,
        window_title: String,
        uia_control: UiaControlKind,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PipeFrameError {
    PayloadTooLarge,
    TruncatedFrame,
    JsonError(String),
}

/// Encodes `cmd` as `[u32 little-endian length][UTF-8 JSON payload]`.
pub fn encode_pipe_frame(cmd: &IpcCommand) -> Result<Vec<u8>, PipeFrameError> {
    let json = serde_json::to_vec(cmd).map_err(|e| PipeFrameError::JsonError(e.to_string()))?;
    if json.len() > MAX_PIPE_FRAME_BYTES {
        return Err(PipeFrameError::PayloadTooLarge);
    }
    let mut frame = Vec::with_capacity(4 + json.len());
    frame.extend_from_slice(&(json.len() as u32).to_le_bytes());
    frame.extend_from_slice(&json);
    Ok(frame)
}

/// Decodes `[u32 little-endian length][UTF-8 JSON payload]` returning `(command, bytes_consumed)`.
pub fn decode_pipe_frame(buf: &[u8]) -> Result<(IpcCommand, usize), PipeFrameError> {
    if buf.len() < 4 {
        return Err(PipeFrameError::TruncatedFrame);
    }
    let len = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]) as usize;
    if len > MAX_PIPE_FRAME_BYTES {
        return Err(PipeFrameError::PayloadTooLarge);
    }
    if buf.len() < 4 + len {
        return Err(PipeFrameError::TruncatedFrame);
    }
    let cmd: IpcCommand = serde_json::from_slice(&buf[4..4 + len])
        .map_err(|e| PipeFrameError::JsonError(e.to_string()))?;
    Ok((cmd, 4 + len))
}

/// Standard IEEE 802.3 CRC32 (no table allocation needed, fast over config JSON payloads).
pub fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in data {
        crc ^= b as u32;
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320u32 & mask);
        }
    }
    !crc
}
