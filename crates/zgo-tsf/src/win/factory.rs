//! `IClassFactory` implementation creating `ZgoTextService` instances.

use std::ffi::c_void;
use std::sync::atomic::Ordering;

use windows::core::{implement, IUnknown, Interface, Result, GUID};
use windows::Win32::Foundation::{BOOL, CLASS_E_NOAGGREGATION, E_POINTER};
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::UI::TextServices::ITfTextInputProcessorEx;

use super::text_service::ZgoTextService;
use super::SERVER_LOCK_COUNT;

#[implement(IClassFactory)]
pub struct ZgoClassFactory;

impl ZgoClassFactory {
    pub fn new() -> Self {
        Self
    }
}

impl IClassFactory_Impl for ZgoClassFactory_Impl {
    fn CreateInstance(
        &self,
        punkouter: Option<&IUnknown>,
        riid: *const GUID,
        ppvobject: *mut *mut c_void,
    ) -> Result<()> {
        if ppvobject.is_null() || riid.is_null() {
            return Err(E_POINTER.into());
        }
        unsafe {
            *ppvobject = std::ptr::null_mut();
        }
        if punkouter.is_some() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }

        let service: ITfTextInputProcessorEx = ZgoTextService::new().into();
        let unk: IUnknown = service.into();
        let hr = unsafe { unk.query(riid, ppvobject) };
        if hr.is_err() {
            return Err(hr.into());
        }
        Ok(())
    }

    fn LockServer(&self, flock: BOOL) -> Result<()> {
        if flock.as_bool() {
            SERVER_LOCK_COUNT.fetch_add(1, Ordering::AcqRel);
        } else {
            let _ = SERVER_LOCK_COUNT
                .fetch_update(Ordering::AcqRel, Ordering::Acquire, |c| c.checked_sub(1));
        }
        Ok(())
    }
}
