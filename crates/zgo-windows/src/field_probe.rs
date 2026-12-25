//! Identifies the focused field through UI Automation on a dedicated thread, so neither the
//! keyboard hook nor the focus listener ever waits for another process.

use std::{
    sync::{
        Arc, OnceLock,
        atomic::Ordering,
        mpsc::{self, Receiver, Sender},
    },
    time::{Duration, Instant},
};

use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        UI::{
            Accessibility::{
                CUIAutomation8, IUIAutomation, IUIAutomation2, IUIAutomationElement,
                IUIAutomationValuePattern, UIA_DocumentControlTypeId, UIA_EditControlTypeId,
                UIA_ValuePatternId,
            },
            WindowsAndMessaging::{
                ES_MULTILINE, ES_PASSWORD, GUITHREADINFO, GWL_STYLE, GetClassNameW,
                GetGUIThreadInfo, GetWindowLongW,
            },
        },
    },
    core::{BSTR, Interface},
};
use zgo_core::FieldHints;

use crate::state::{SharedApp, wide_slice_to_string};

/// Budget for each cross-process accessibility call.
const CALL_TIMEOUT_MS: u32 = 200;
/// Budget for walking up to the document that holds the page address.
const LOCATION_BUDGET: Duration = Duration::from_millis(150);
const MAX_ANCESTORS: usize = 64;

pub struct ProbeRequest {
    /// Value of `SharedApp::focus_generation` when the request was made.
    pub generation: u64,
    pub app_id: String,
    /// Whether to look up the page address.
    pub is_browser: bool,
}

static PROBE_TX: OnceLock<Sender<Option<ProbeRequest>>> = OnceLock::new();

pub fn init_channel() -> Receiver<Option<ProbeRequest>> {
    let (tx, rx) = mpsc::channel();
    let _ = PROBE_TX.set(tx);
    rx
}

pub fn request(req: ProbeRequest) {
    if let Some(tx) = PROBE_TX.get() {
        let _ = tx.send(Some(req));
    }
}

pub fn quit() {
    if let Some(tx) = PROBE_TX.get() {
        let _ = tx.send(None);
    }
}

/// Returns the window style of a native Win32 edit control, or `None` for any other window.
fn native_edit_style(hwnd: HWND) -> Option<i32> {
    if hwnd.0.is_null() {
        return None;
    }
    let mut buf = [0u16; 64];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    let class = wide_slice_to_string(&buf[..len.max(0) as usize]).to_ascii_lowercase();
    // Covers `Edit`, `TEdit`, `RichEdit50W`, and `WindowsForms10.EDIT.app.*`.
    class
        .contains("edit")
        .then(|| unsafe { GetWindowLongW(hwnd, GWL_STYLE) })
}

/// Cheap check that needs no accessibility round trip.
pub fn is_native_password(hwnd: HWND) -> bool {
    native_edit_style(hwnd).is_some_and(|style| style & ES_PASSWORD != 0)
}

fn focused_hwnd() -> HWND {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    match unsafe { GetGUIThreadInfo(0, &mut info) } {
        Ok(()) => info.hwndFocus,
        Err(_) => HWND::default(),
    }
}

fn create_automation() -> Option<IUIAutomation> {
    let automation: IUIAutomation =
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.ok()?;
    if let Ok(limits) = automation.cast::<IUIAutomation2>() {
        unsafe {
            let _ = limits.SetConnectionTimeout(CALL_TIMEOUT_MS);
            let _ = limits.SetTransactionTimeout(CALL_TIMEOUT_MS);
        }
    }
    Some(automation)
}

fn page_address(automation: &IUIAutomation, element: &IUIAutomationElement) -> Option<String> {
    let started = Instant::now();
    let walker = unsafe { automation.ControlViewWalker() }.ok()?;
    let mut current = element.clone();
    for _ in 0..MAX_ANCESTORS {
        if unsafe { current.CurrentControlType() }.ok()? == UIA_DocumentControlTypeId
            && let Ok(value) = unsafe {
                current.GetCurrentPatternAs::<IUIAutomationValuePattern>(UIA_ValuePatternId)
            }
            && let Ok(url) = unsafe { value.CurrentValue() }
            && url.to_string().contains("://")
        {
            return Some(url.to_string());
        }
        if started.elapsed() > LOCATION_BUDGET {
            return None;
        }
        current = unsafe { walker.GetParentElement(&current) }.ok()?;
    }
    None
}

fn probe(automation: Option<&IUIAutomation>, req: &ProbeRequest) -> FieldHints {
    let mut hints = FieldHints {
        app_id: req.app_id.clone(),
        ..FieldHints::default()
    };
    if let Some(style) = native_edit_style(focused_hwnd()) {
        hints.role = "edit".to_string();
        hints.is_password = style & ES_PASSWORD != 0;
        hints.multiline = style & ES_MULTILINE != 0;
    }
    if hints.is_password {
        return hints;
    }
    let Some(automation) = automation else {
        return hints;
    };
    let Ok(element) = (unsafe { automation.GetFocusedElement() }) else {
        return hints;
    };

    let text =
        |value: windows::core::Result<BSTR>| value.map(|v| v.to_string()).unwrap_or_default();
    unsafe {
        hints.is_password = element.CurrentIsPassword().is_ok_and(|v| v.as_bool());
        let control = element.CurrentControlType().unwrap_or_default();
        let is_document = control == UIA_DocumentControlTypeId;
        if control == UIA_EditControlTypeId || is_document {
            hints.role = if is_document { "document" } else { "edit" }.to_string();
        }
        hints.multiline |= is_document
            || text(element.CurrentAriaProperties())
                .to_ascii_lowercase()
                .contains("multiline=true");
        // A document's name is its title, which says nothing about the field.
        let name = if is_document {
            String::new()
        } else {
            text(element.CurrentName())
        };
        hints.label = [
            name,
            text(element.CurrentHelpText()),
            text(element.CurrentAutomationId()),
        ]
        .join(" ");
    }
    if req.is_browser && !hints.is_password {
        hints.location = page_address(automation, &element).unwrap_or_default();
    }
    hints
}

pub fn run_probe_loop(shared: Arc<SharedApp>, rx: Receiver<Option<ProbeRequest>>) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let automation = create_automation();

    while let Ok(Some(mut req)) = rx.recv() {
        // Focus often moves through several elements at once; only the last one matters.
        std::thread::sleep(Duration::from_millis(10));
        let mut quitting = false;
        while let Ok(newer) = rx.try_recv() {
            match newer {
                Some(newer) => req = newer,
                None => quitting = true,
            }
        }
        if quitting {
            break;
        }
        let hints = probe(automation.as_ref(), &req);
        if shared.focus_generation.load(Ordering::Acquire) == req.generation {
            if let Ok(mut slot) = shared.field_hints.lock() {
                *slot = hints;
            }
            shared.refresh_input_policy(Some(req.generation));
        }
    }

    drop(automation);
    if com_ok {
        unsafe { CoUninitialize() };
    }
}
