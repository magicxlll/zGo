//! AppContainer-compatible IPC primitives (`ShmConfigBuffer` + Named Pipe framing).

use std::sync::atomic::{fence, AtomicU64, Ordering};

use serde::{Deserialize, Serialize};
use zgo_core::EngineSettings;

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

/// Configuration snapshot published atomically from `zgo-host.exe` to all loaded `zgo_tsf.dll` instances.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SharedConfigSnapshot {
    pub settings: EngineSettings,
    pub presentation_mode: PresentationMode,
    pub underline_style: UnderlineStyle,
    pub user_dictionary: Vec<String>,
    pub macros: Vec<(String, String)>,
    pub direct_commit_apps: Vec<String>,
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
    ToggleVietnamese { enabled: bool },
    TriggerTranslate,
    Ping,
    ActiveProcessChanged { process_name: String },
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
