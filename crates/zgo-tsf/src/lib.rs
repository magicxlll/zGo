//! Windows Text Services Framework (TSF) COM In-Process Server for zGo.
//!
//! Architecture constraint: MUST remain ultra-lean (no tokio, reqwest, TLS, or WebView2)
//! because this DLL is loaded in-process into target desktop, Admin, and AppContainer apps.

pub mod guids;
pub mod ipc;
pub mod router;

#[cfg(target_os = "windows")]
mod win;

pub use router::{RawWinKeyEvent, TsfEditPlan, TsfKeyRouter, TsfSessionController};

#[cfg(target_os = "windows")]
pub use win::{
    active_com_objects, active_server_locks, DllCanUnloadNow, DllGetClassObject, DllMain,
    DllRegisterServer, DllUnregisterServer,
};

#[cfg(not(target_os = "windows"))]
static COM_OBJECT_COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

#[cfg(not(target_os = "windows"))]
pub fn active_com_objects() -> u32 {
    COM_OBJECT_COUNT.load(std::sync::atomic::Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;
    use zgo_core::{InputEvent, LogicalKey};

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
