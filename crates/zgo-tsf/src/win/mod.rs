//! Windows COM DLL entry points and global lifetime counters (`zgo_tsf.dll`).

mod display_attr;
mod edit_session;
mod factory;
mod ipc_win;
mod register;
mod text_service;

use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicU32, Ordering};

use windows::core::{IUnknown, Interface, GUID, HRESULT};
use windows::Win32::Foundation::{
    BOOL, CLASS_E_CLASSNOTAVAILABLE, E_POINTER, HMODULE, S_FALSE, S_OK, TRUE,
};
use windows::Win32::System::Com::IClassFactory;
use windows::Win32::System::LibraryLoader::DisableThreadLibraryCalls;
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;

use crate::guids::CLSID_ZGO_TEXT_SERVICE;
use factory::ZgoClassFactory;

pub(crate) static DLL_INSTANCE: AtomicIsize = AtomicIsize::new(0);
pub(crate) static COM_OBJECT_COUNT: AtomicU32 = AtomicU32::new(0);
pub(crate) static SERVER_LOCK_COUNT: AtomicU32 = AtomicU32::new(0);

pub fn active_com_objects() -> u32 {
    COM_OBJECT_COUNT.load(Ordering::Acquire)
}

pub fn active_server_locks() -> u32 {
    SERVER_LOCK_COUNT.load(Ordering::Acquire)
}

pub(crate) fn saturating_dec(counter: &AtomicU32) {
    let mut current = counter.load(Ordering::Acquire);
    while let Some(next) = current.checked_sub(1) {
        match counter.compare_exchange_weak(current, next, Ordering::AcqRel, Ordering::Acquire) {
            Ok(_) => break,
            Err(observed) => current = observed,
        }
    }
}

pub(crate) fn module_handle() -> HMODULE {
    HMODULE(DLL_INSTANCE.load(Ordering::Acquire) as *mut c_void)
}

#[no_mangle]
pub extern "system" fn DllMain(hinst: *mut c_void, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        DLL_INSTANCE.store(hinst as isize, Ordering::Release);
        unsafe {
            let _ = DisableThreadLibraryCalls(HMODULE(hinst));
        }
    }
    TRUE
}

#[no_mangle]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    if active_com_objects() == 0 && active_server_locks() == 0 {
        S_OK
    } else {
        S_FALSE
    }
}

/// # Safety
/// Windows COM calls this with valid non-null `rclsid`, `riid`, and `ppv` pointers.
#[no_mangle]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    if ppv.is_null() {
        return E_POINTER;
    }
    unsafe {
        *ppv = std::ptr::null_mut();
    }
    if rclsid.is_null() || riid.is_null() {
        return E_POINTER;
    }

    let requested = unsafe { *rclsid };
    if requested != CLSID_ZGO_TEXT_SERVICE.to_win() {
        return CLASS_E_CLASSNOTAVAILABLE;
    }

    let factory: IClassFactory = ZgoClassFactory::new().into();
    let unk: IUnknown = factory.into();
    unsafe { unk.query(riid, ppv) }
}

#[no_mangle]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    match register::register_server() {
        Ok(()) => S_OK,
        Err(e) => e.code(),
    }
}

#[no_mangle]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    match register::unregister_server() {
        Ok(()) => S_OK,
        Err(e) => e.code(),
    }
}
