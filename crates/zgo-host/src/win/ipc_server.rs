//! AppContainer-compatible Win32 Shared Memory publisher (`S-1-15-2-1` Read) and Named Pipe listener.

use std::ffi::c_void;
use std::sync::{Arc, Mutex};

use windows::core::PCWSTR;
use windows::Win32::Foundation::{
    CloseHandle, LocalFree, FALSE, HANDLE, HLOCAL, INVALID_HANDLE_VALUE,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::Storage::FileSystem::{ReadFile, PIPE_ACCESS_DUPLEX};
use windows::Win32::System::Memory::{
    CreateFileMappingW, MapViewOfFile, UnmapViewOfFile, FILE_MAP_ALL_ACCESS,
    MEMORY_MAPPED_VIEW_ADDRESS, PAGE_READWRITE,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE, PIPE_TYPE_BYTE,
    PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use zgo_tsf::ipc::{
    decode_pipe_frame, IpcCommand, SharedConfigSnapshot, ShmConfigBuffer, MAX_PIPE_FRAME_BYTES,
    PIPE_NAME, SDDL_PIPE_APPCONTAINER_RW, SDDL_SHM_APPCONTAINER_READ, SHM_NAME,
};

use crate::daemon::ShmPublisher;

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct OwnedSecurityDescriptor(PSECURITY_DESCRIPTOR);

impl Drop for OwnedSecurityDescriptor {
    fn drop(&mut self) {
        if !self.0 .0.is_null() {
            unsafe {
                let _ = LocalFree(HLOCAL(self.0 .0));
            }
        }
    }
}

fn security_attributes_from_sddl(
    sddl: &str,
) -> Result<(OwnedSecurityDescriptor, SECURITY_ATTRIBUTES), String> {
    let sddl_w = to_wide_null(sddl);
    let mut sd = PSECURITY_DESCRIPTOR::default();
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl_w.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .map_err(|e| format!("ConvertStringSecurityDescriptorToSecurityDescriptorW: {e}"))?;
    }
    let sa = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: FALSE,
    };
    Ok((OwnedSecurityDescriptor(sd), sa))
}

/// Hosts `Local\zGo_Config_Shm_v1` with AppContainer Read ACL and publishes config snapshots.
pub struct WinShmPublisher {
    mapping: HANDLE,
    view: *mut ShmConfigBuffer,
    lock: Mutex<()>,
}

unsafe impl Send for WinShmPublisher {}
unsafe impl Sync for WinShmPublisher {}

impl WinShmPublisher {
    pub fn create() -> Result<Self, String> {
        let (_sd, sa) = security_attributes_from_sddl(SDDL_SHM_APPCONTAINER_READ)?;
        let name_w = to_wide_null(SHM_NAME);
        let mapping = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                Some(&sa),
                PAGE_READWRITE,
                0,
                size_of::<ShmConfigBuffer>() as u32,
                PCWSTR(name_w.as_ptr()),
            )
        }
        .map_err(|e| format!("CreateFileMappingW: {e}"))?;

        let view = unsafe {
            MapViewOfFile(
                mapping,
                FILE_MAP_ALL_ACCESS,
                0,
                0,
                size_of::<ShmConfigBuffer>(),
            )
        };
        if view.Value.is_null() {
            unsafe {
                let _ = CloseHandle(mapping);
            }
            return Err("MapViewOfFile returned null".to_string());
        }

        let ptr = view.Value as *mut ShmConfigBuffer;
        unsafe {
            ptr.write_bytes(0, 1);
            (*ptr).magic = zgo_tsf::ipc::SHM_MAGIC;
            (*ptr).version = zgo_tsf::ipc::SHM_VERSION;
        }

        Ok(Self {
            mapping,
            view: ptr,
            lock: Mutex::new(()),
        })
    }
}

impl ShmPublisher for WinShmPublisher {
    fn publish(&self, snapshot: &SharedConfigSnapshot) -> Result<u64, String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "shm lock poisoned".to_string())?;
        let buf = unsafe { &mut *self.view };
        buf.write_snapshot(snapshot)
            .map_err(|e| format!("shm write failed: {e:?}"))
    }
}

impl Drop for WinShmPublisher {
    fn drop(&mut self) {
        unsafe {
            if !self.view.is_null() {
                let _ = UnmapViewOfFile(MEMORY_MAPPED_VIEW_ADDRESS {
                    Value: self.view as *mut c_void,
                });
                self.view = std::ptr::null_mut();
            }
            if !self.mapping.is_invalid() && !self.mapping.0.is_null() {
                let _ = CloseHandle(self.mapping);
                self.mapping = HANDLE::default();
            }
        }
    }
}

/// Runs a blocking Named Pipe accept loop for AppContainer/desktop `zgo_tsf.dll` commands.
pub fn run_pipe_server_loop<F>(on_command: Arc<F>)
where
    F: Fn(IpcCommand) + Send + Sync + 'static,
{
    let pipe_name = to_wide_null(PIPE_NAME);
    loop {
        let Ok((_sd, sa)) = security_attributes_from_sddl(SDDL_PIPE_APPCONTAINER_RW) else {
            std::thread::sleep(std::time::Duration::from_millis(500));
            continue;
        };

        let pipe = unsafe {
            CreateNamedPipeW(
                PCWSTR(pipe_name.as_ptr()),
                PIPE_ACCESS_DUPLEX,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT,
                PIPE_UNLIMITED_INSTANCES,
                MAX_PIPE_FRAME_BYTES as u32,
                MAX_PIPE_FRAME_BYTES as u32,
                0,
                Some(&sa),
            )
        };

        if pipe == INVALID_HANDLE_VALUE || pipe.is_invalid() {
            std::thread::sleep(std::time::Duration::from_millis(250));
            continue;
        }

        let connected = unsafe { ConnectNamedPipe(pipe, None) }.is_ok();
        if connected {
            let mut buf = vec![0u8; 4096];
            let mut read = 0u32;
            if unsafe { ReadFile(pipe, Some(&mut buf), Some(&mut read), None) }.is_ok() && read >= 4
            {
                if let Ok((cmd, _)) = decode_pipe_frame(&buf[..read as usize]) {
                    on_command(cmd);
                }
            }
            unsafe {
                let _ = DisconnectNamedPipe(pipe);
            }
        }
        unsafe {
            let _ = CloseHandle(pipe);
        }
    }
}
