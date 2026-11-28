//! Windows Text Services Framework (TSF) COM In-Process Server scaffold for zGo.
//!
//! Architecture constraint: MUST remain ultra-lean (no tokio, reqwest, TLS, or WebView2)
//! because this DLL is loaded in-process into target desktop, Admin, and AppContainer apps.

use std::sync::atomic::{AtomicU32, Ordering};
use zgo_core::{InputAction, InputEvent, InputSession};

static COM_OBJECT_COUNT: AtomicU32 = AtomicU32::new(0);

/// Thin adapter verifying `InputSession` dry-run vs stateful handling contract.
#[derive(Default)]
pub struct TsfKeyRouter {
    session: InputSession,
}

impl TsfKeyRouter {
    pub fn test_key_down(&self, event: &InputEvent) -> bool {
        !matches!(self.session.peek(event), InputAction::PassThrough)
    }

    pub fn key_down(&mut self, event: &InputEvent) -> InputAction {
        self.session.handle(event)
    }
}

pub fn active_com_objects() -> u32 {
    COM_OBJECT_COUNT.load(Ordering::Acquire)
}

#[cfg(target_os = "windows")]
mod win_exports {
    use super::COM_OBJECT_COUNT;
    use std::ffi::c_void;
    use std::sync::atomic::Ordering;

    const S_OK: i32 = 0;
    const S_FALSE: i32 = 1;
    const DLL_PROCESS_ATTACH: u32 = 1;

    #[no_mangle]
    pub extern "system" fn DllMain(
        _hinst: *mut c_void,
        reason: u32,
        _reserved: *mut c_void,
    ) -> i32 {
        if reason == DLL_PROCESS_ATTACH {
            // Keep DllMain minimal; avoid heap-heavy or thread-spawning work under loader lock.
        }
        1
    }

    #[no_mangle]
    pub extern "system" fn DllCanUnloadNow() -> i32 {
        if COM_OBJECT_COUNT.load(Ordering::Acquire) == 0 {
            S_OK
        } else {
            S_FALSE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use zgo_core::LogicalKey;

    #[test]
    fn tsf_router_initializes_without_side_effects() {
        let router = TsfKeyRouter::default();
        let ev = InputEvent {
            key: LogicalKey::Char('a'),
            is_uppercase: false,
            has_control_modifier: false,
            is_repeat: false,
        };
        assert!(!router.test_key_down(&ev));
        assert_eq!(active_com_objects(), 0);
    }
}
