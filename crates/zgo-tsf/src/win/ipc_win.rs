//! AppContainer-compatible Win32 Shared Memory reader & non-blocking Named Pipe sender.

use std::ffi::c_void;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GENERIC_WRITE, HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, WriteFile, FILE_ATTRIBUTE_NORMAL, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Memory::{
    MapViewOfFile, OpenFileMappingW, UnmapViewOfFile, FILE_MAP_READ, MEMORY_MAPPED_VIEW_ADDRESS,
};

use crate::ipc::{
    encode_pipe_frame, IpcCommand, SharedConfigSnapshot, ShmConfigBuffer, PIPE_NAME, SHM_NAME,
};

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Lazily opens `Local\zGo_Config_Shm_v1` in read-only mode so `zgo_tsf.dll` works even
/// inside restricted `S-1-15-2-1` AppContainers and never fails if `zgo-host.exe` is offline.
pub struct WinSharedConfigReader {
    mapping: HANDLE,
    view: *const ShmConfigBuffer,
}

impl Default for WinSharedConfigReader {
    fn default() -> Self {
        Self::new()
    }
}

impl WinSharedConfigReader {
    pub fn new() -> Self {
        Self {
            mapping: HANDLE::default(),
            view: std::ptr::null(),
        }
    }

    pub fn poll(&mut self, last_gen: u64) -> Option<(u64, SharedConfigSnapshot)> {
        if self.view.is_null() && !self.try_open() {
            return None;
        }
        // Retry once cleanly if writer is mid-seqlock update.
        let buf = unsafe { &*self.view };
        for _ in 0..2 {
            match buf.try_read_snapshot(last_gen) {
                Ok(Some(res)) => return Some(res),
                Ok(None) => return None,
                Err(_) => continue,
            }
        }
        None
    }

    fn try_open(&mut self) -> bool {
        let name = to_wide_null(SHM_NAME);
        let Ok(handle) =
            (unsafe { OpenFileMappingW(FILE_MAP_READ.0, false, PCWSTR(name.as_ptr())) })
        else {
            return false;
        };
        let view =
            unsafe { MapViewOfFile(handle, FILE_MAP_READ, 0, 0, size_of::<ShmConfigBuffer>()) };
        if view.Value.is_null() {
            unsafe {
                let _ = CloseHandle(handle);
            }
            return false;
        }
        self.mapping = handle;
        self.view = view.Value as *const ShmConfigBuffer;
        true
    }
}

impl Drop for WinSharedConfigReader {
    fn drop(&mut self) {
        unsafe {
            if !self.view.is_null() {
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: self.view as *mut c_void,
                });
                self.view = std::ptr::null();
            }
            if !self.mapping.is_invalid() && !self.mapping.0.is_null() {
                let _ = CloseHandle(self.mapping);
                self.mapping = HANDLE::default();
            }
        }
    }
}

/// Sends a one-shot non-blocking frame to `\\.\pipe\zGo_Control_Pipe_v1`; returns false if host offline.
pub fn send_pipe_command(cmd: &IpcCommand) -> bool {
    let Ok(frame) = encode_pipe_frame(cmd) else {
        return false;
    };
    let name = to_wide_null(PIPE_NAME);
    let Ok(pipe) = (unsafe {
        CreateFileW(
            PCWSTR(name.as_ptr()),
            GENERIC_WRITE.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            HANDLE::default(),
        )
    }) else {
        return false;
    };
    if pipe == INVALID_HANDLE_VALUE {
        return false;
    }

    let mut written = 0u32;
    let ok = unsafe { WriteFile(pipe, Some(&frame), Some(&mut written), None) }.is_ok()
        && written as usize == frame.len();
    unsafe {
        let _ = CloseHandle(pipe);
    }
    ok
}
