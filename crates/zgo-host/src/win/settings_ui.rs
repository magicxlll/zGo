//! Modern Windows 11 Fluent Card Settings window for zGo (ComCtl32 v6 + Segoe UI + PerMonitorV2 DPI).

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::Arc;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWINDOWATTRIBUTE};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, CreateFontW, CreatePen, CreateSolidBrush, DeleteObject, EndPaint, FillRect,
    InvalidateRect, RoundRect, SelectObject, SetBkColor, SetBkMode, SetTextColor,
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, DEFAULT_CHARSET, DEFAULT_PITCH, FF_SWISS, HBRUSH, HDC,
    HFONT, OUT_DEFAULT_PRECIS, PAINTSTRUCT, PS_SOLID, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow, GetClientRect, GetSystemMetrics,
    GetWindowTextW, RegisterClassW, SendMessageW, SetForegroundWindow, SetWindowPos,
    SetWindowTextW, ShowWindow, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX, BS_DEFPUSHBUTTON,
    BS_PUSHBUTTON, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, ES_AUTOHSCROLL,
    ES_PASSWORD, HICON, HMENU, HWND_TOP, ICON_BIG, ICON_SMALL, SM_CXSCREEN, SM_CYSCREEN,
    SWP_NOZORDER, SW_HIDE, SW_SHOW, WM_CLOSE, WM_COMMAND, WM_CTLCOLORBTN, WM_CTLCOLORSTATIC,
    WM_DESTROY, WM_ERASEBKGND, WM_PAINT, WM_SETFONT, WM_SETICON, WNDCLASSW, WS_BORDER, WS_CAPTION,
    WS_CHILD, WS_EX_CONTROLPARENT, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};
use zgo_core::InputMethod;
use zgo_translate::{ProviderKind, TonePreset};
use zgo_tsf::ipc::{AppRule, PresentationMode};

use crate::daemon::HostDaemon;
use crate::vault::{KeyVault, SecretCrypto};

use super::icon::create_zgo_badge_icon;
use super::tsf_setup::{
    activate_zgo_profile_now, ensure_com_registered_via_uac, inspect_tsf_health,
};

const ID_BTN_FIX_TSF: i32 = 2000;
const ID_CHK_VN_ENABLED: i32 = 2001;
const ID_CMB_METHOD: i32 = 2002;
const ID_CHK_MODERN_TONE: i32 = 2003;
const ID_CHK_SMARTSWITCH: i32 = 2004;
const ID_CMB_PRESENTATION: i32 = 2005;
const ID_CMB_TARGET_LANG: i32 = 2006;
const ID_CMB_TONE: i32 = 2007;
const ID_CMB_BYOK_PROVIDER: i32 = 2008;
const ID_EDT_API_KEY: i32 = 2009;
const ID_BTN_ADD_DIRECT_RULE: i32 = 2010;
const ID_BTN_SAVE: i32 = 2011;
const ID_BTN_CLOSE: i32 = 2012;
const ID_EDT_SANDBOX: i32 = 2013;

const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

// Fluent Light palette (0x00BBGGRR COLORREF)
const COL_BG: u32 = 0x00FA_F6F3; // #F3F6FA
const COL_CARD: u32 = 0x00FF_FFFF; // #FFFFFF
const COL_BORDER: u32 = 0x00F0_E8E2; // #E2E8F0
const COL_TEXT: u32 = 0x002B_1E0F; // #0F1E2B
const COL_MUTED: u32 = 0x0078_6453; // #536478
const COL_OK_BG: u32 = 0x00E8_FAEC; // #ECFAE8
const COL_OK_BORDER: u32 = 0x00C6_E7BA;
const COL_WARN_BG: u32 = 0x00DC_F4FE; // #FEF4DC
const COL_WARN_BORDER: u32 = 0x008A_D6F5;

type SaveApiKeyFn = Arc<dyn Fn(ProviderKind, &str) -> Result<(), String> + Send + Sync>;

struct UiTheme {
    dpi: i32,
    font_title: HFONT,
    font_section: HFONT,
    font_body: HFONT,
    font_small: HFONT,
    brush_bg: HBRUSH,
    brush_card: HBRUSH,
    brush_ok: HBRUSH,
    brush_warn: HBRUSH,
    icon: Option<HICON>,
}

impl UiTheme {
    fn scale(&self, px: i32) -> i32 {
        (px * self.dpi) / 96
    }
}

impl Drop for UiTheme {
    fn drop(&mut self) {
        unsafe {
            for f in [
                self.font_title,
                self.font_section,
                self.font_body,
                self.font_small,
            ] {
                if !f.0.is_null() {
                    let _ = DeleteObject(f);
                }
            }
            for b in [
                self.brush_bg,
                self.brush_card,
                self.brush_ok,
                self.brush_warn,
            ] {
                if !b.0.is_null() {
                    let _ = DeleteObject(b);
                }
            }
            if let Some(ic) = self.icon.take() {
                let _ = DestroyIcon(ic);
            }
        }
    }
}

struct SettingsControls {
    hwnd: HWND,
    theme: UiTheme,
    tsf_ready: bool,
    lbl_tsf_status: HWND,
    btn_fix_tsf: HWND,
    chk_vn: HWND,
    cmb_method: HWND,
    chk_modern: HWND,
    chk_smartswitch: HWND,
    cmb_presentation: HWND,
    edt_sandbox: HWND,
    cmb_target_lang: HWND,
    cmb_tone: HWND,
    cmb_provider: HWND,
    edt_api_key: HWND,
    lbl_context: HWND,
    lbl_feedback: HWND,
    daemon: Arc<HostDaemon>,
    save_api_key: SaveApiKeyFn,
}

thread_local! {
    static SETTINGS_STATE: RefCell<Option<SettingsControls>> = const { RefCell::new(None) };
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn make_segoe_font(dpi: i32, pt: i32, weight: i32) -> HFONT {
    let height = -((pt * dpi) / 72);
    let face = to_wide_null("Segoe UI");
    unsafe {
        CreateFontW(
            height,
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_SWISS.0) as u32,
            PCWSTR(face.as_ptr()),
        )
    }
}

struct ChildSpec<'a> {
    class: &'a str,
    text: &'a str,
    style: u32,
    rect: [i32; 4],
    id: i32,
    font: HFONT,
}

fn create_child(
    parent: HWND,
    hinst: HINSTANCE,
    scale: &dyn Fn(i32) -> i32,
    spec: ChildSpec<'_>,
) -> Result<HWND, String> {
    let class_w = to_wide_null(spec.class);
    let text_w = to_wide_null(spec.text);
    let [x, y, w, h] = spec.rect;
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(class_w.as_ptr()),
            PCWSTR(text_w.as_ptr()),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                WS_CHILD.0 | WS_VISIBLE.0 | spec.style,
            ),
            scale(x),
            scale(y),
            scale(w),
            scale(h),
            parent,
            HMENU(spec.id as isize as *mut _),
            hinst,
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW child {}: {e}", spec.class))?;

    unsafe {
        let _ = SendMessageW(hwnd, WM_SETFONT, WPARAM(spec.font.0 as usize), LPARAM(1));
    }
    Ok(hwnd)
}

pub fn show_settings_window<C: SecretCrypto + 'static>(
    daemon: Arc<HostDaemon>,
    vault: Arc<KeyVault<C>>,
) -> Result<(), String> {
    let already_open = SETTINGS_STATE.with(|cell| {
        if let Some(st) = cell.borrow_mut().as_mut() {
            refresh_controls_from_daemon(st);
            unsafe {
                let _ = ShowWindow(st.hwnd, SW_SHOW);
                let _ = SetForegroundWindow(st.hwnd);
                let _ = InvalidateRect(st.hwnd, None, true);
            }
            true
        } else {
            false
        }
    });
    if already_open {
        return Ok(());
    }

    let hinst_mod = unsafe { GetModuleHandleW(None) }.map_err(|e| e.to_string())?;
    let hinst: HINSTANCE = hinst_mod.into();
    let class_name = to_wide_null("zGoFluentSettingsClass");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(settings_wnd_proc),
        hInstance: hinst,
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let title_w = to_wide_null("zGo — Bộ gõ Tiếng Việt & Dịch thuật Lai");
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_CONTROLPARENT,
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            120,
            80,
            600,
            660,
            None,
            None,
            hinst,
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW settings window: {e}"))?;

    // Windows 11 rounded corners (DWMWCP_ROUND = 2)
    let corner_pref: u32 = 2;
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWINDOWATTRIBUTE(33),
            &corner_pref as *const u32 as *const c_void,
            size_of::<u32>() as u32,
        );
    }

    let raw_dpi = unsafe { GetDpiForWindow(hwnd) } as i32;
    let dpi = if raw_dpi >= 96 { raw_dpi } else { 96 };
    let scale = |px: i32| (px * dpi) / 96;

    // Resize & center cleanly based on live DPI
    let win_w = scale(600);
    let win_h = scale(650);
    let scr_w = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let scr_h = unsafe { GetSystemMetrics(SM_CYSCREEN) };
    let pos_x = ((scr_w - win_w) / 2).max(40);
    let pos_y = ((scr_h - win_h) / 2).max(30);
    unsafe {
        let _ = SetWindowPos(hwnd, HWND_TOP, pos_x, pos_y, win_w, win_h, SWP_NOZORDER);
    }

    let icon = create_zgo_badge_icon();
    if let Some(ic) = icon {
        unsafe {
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                WPARAM(ICON_BIG as usize),
                LPARAM(ic.0 as isize),
            );
            let _ = SendMessageW(
                hwnd,
                WM_SETICON,
                WPARAM(ICON_SMALL as usize),
                LPARAM(ic.0 as isize),
            );
        }
    }

    let theme = UiTheme {
        dpi,
        font_title: make_segoe_font(dpi, 15, 600),
        font_section: make_segoe_font(dpi, 10, 600),
        font_body: make_segoe_font(dpi, 10, 400),
        font_small: make_segoe_font(dpi, 9, 400),
        brush_bg: unsafe { CreateSolidBrush(COLORREF(COL_BG)) },
        brush_card: unsafe { CreateSolidBrush(COLORREF(COL_CARD)) },
        brush_ok: unsafe { CreateSolidBrush(COLORREF(COL_OK_BG)) },
        brush_warn: unsafe { CreateSolidBrush(COLORREF(COL_WARN_BG)) },
        icon,
    };

    // Header
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "zGo — Bộ gõ Tiếng Việt TSF & Dịch thuật",
            style: 0,
            rect: [24, 16, 400, 28],
            id: 0,
            font: theme.font_title,
        },
    )?;
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "Native TSF COM Engine • AppContainer Safe • 0 Chi phí",
            style: 0,
            rect: [24, 44, 430, 18],
            id: 0,
            font: theme.font_small,
        },
    )?;

    // Banner: TSF Health Status (Card at [20, 70, 544, 62])
    let lbl_tsf_status = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "Đang kiểm tra trạng thái TSF IME...",
            style: 0,
            rect: [34, 80, 368, 42],
            id: 0,
            font: theme.font_small,
        },
    )?;
    let btn_fix_tsf = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "BUTTON",
            text: "Kích hoạt zGo TSF",
            style: BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
            rect: [410, 84, 140, 34],
            id: ID_BTN_FIX_TSF,
            font: theme.font_small,
        },
    )?;

    // Card 1: Vietnamese IME Settings (Card at [20, 144, 544, 212])
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "Cài đặt Gõ Tiếng Việt",
            style: 0,
            rect: [34, 154, 300, 20],
            id: 0,
            font: theme.font_section,
        },
    )?;
    let chk_vn = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "BUTTON",
            text: "Bật gõ Tiếng Việt (Phím tắt: Ctrl + Shift + V)",
            style: BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
            rect: [34, 180, 480, 22],
            id: ID_CHK_VN_ENABLED,
            font: theme.font_body,
        },
    )?;
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "Kiểu gõ:",
            style: 0,
            rect: [34, 214, 90, 20],
            id: 0,
            font: theme.font_body,
        },
    )?;
    let cmb_method = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "COMBOBOX",
            text: "",
            style: CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0,
            rect: [128, 210, 165, 160],
            id: ID_CMB_METHOD,
            font: theme.font_body,
        },
    )?;
    for label in ["Telex", "VNI", "SimpleTelex1", "SimpleTelex2", "Adaptive"] {
        let w = to_wide_null(label);
        unsafe {
            let _ = SendMessageW(
                cmb_method,
                CB_ADDSTRING,
                WPARAM(0),
                LPARAM(w.as_ptr() as isize),
            );
        }
    }
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "Hiển thị:",
            style: 0,
            rect: [310, 214, 65, 20],
            id: 0,
            font: theme.font_body,
        },
    )?;
    let cmb_presentation = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "COMBOBOX",
            text: "",
            style: CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0,
            rect: [378, 210, 170, 120],
            id: ID_CMB_PRESENTATION,
            font: theme.font_body,
        },
    )?;
    for label in ["Gạch chân TSF", "Ghi trực tiếp"] {
        let w = to_wide_null(label);
        unsafe {
            let _ = SendMessageW(
                cmb_presentation,
                CB_ADDSTRING,
                WPARAM(0),
                LPARAM(w.as_ptr() as isize),
            );
        }
    }
    let chk_modern = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "BUTTON",
            text: "Đặt dấu mới (hoà, thuý — bỏ chọn nếu dùng hòa, thúy)",
            style: BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
            rect: [34, 246, 510, 22],
            id: ID_CHK_MODERN_TONE,
            font: theme.font_body,
        },
    )?;
    let chk_smartswitch = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "BUTTON",
            text: "SmartSwitch — Tự nhớ trạng thái Việt/Anh riêng cho từng app",
            style: BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
            rect: [34, 274, 510, 22],
            id: ID_CHK_SMARTSWITCH,
            font: theme.font_body,
        },
    )?;
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "Gõ thử:",
            style: 0,
            rect: [34, 314, 65, 22],
            id: 0,
            font: theme.font_body,
        },
    )?;
    let edt_sandbox = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "EDIT",
            text: "",
            style: WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
            rect: [104, 310, 444, 26],
            id: ID_EDT_SANDBOX,
            font: theme.font_body,
        },
    )?;
    let cue = to_wide_null("Thử gõ tại đây: vieetj nam, ddaafu tux...");
    unsafe {
        let _ = SendMessageW(
            edt_sandbox,
            0x1501,
            WPARAM(1),
            LPARAM(cue.as_ptr() as isize),
        );
    }

    // Card 2: Hybrid Translation + BYOK DPAPI (Card at [20, 368, 544, 134])
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "Dịch thuật Lai (Phím tắt: Ctrl + Alt + T)",
            style: 0,
            rect: [34, 378, 350, 20],
            id: 0,
            font: theme.font_section,
        },
    )?;
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "Dịch sang:",
            style: 0,
            rect: [34, 412, 85, 20],
            id: 0,
            font: theme.font_body,
        },
    )?;
    let cmb_target_lang = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "COMBOBOX",
            text: "",
            style: CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0,
            rect: [122, 408, 150, 140],
            id: ID_CMB_TARGET_LANG,
            font: theme.font_body,
        },
    )?;
    for lang in [
        "vi (Tiếng Việt)",
        "en (English)",
        "zh (Chinese)",
        "ja (Japanese)",
    ] {
        let w = to_wide_null(lang);
        unsafe {
            let _ = SendMessageW(
                cmb_target_lang,
                CB_ADDSTRING,
                WPARAM(0),
                LPARAM(w.as_ptr() as isize),
            );
        }
    }
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "Văn phong:",
            style: 0,
            rect: [292, 412, 85, 20],
            id: 0,
            font: theme.font_body,
        },
    )?;
    let cmb_tone = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "COMBOBOX",
            text: "",
            style: CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0,
            rect: [380, 408, 168, 120],
            id: ID_CMB_TONE,
            font: theme.font_body,
        },
    )?;
    for tone in ["Tự nhiên", "Kỹ thuật / IT", "Trang trọng / Email"] {
        let w = to_wide_null(tone);
        unsafe {
            let _ = SendMessageW(
                cmb_tone,
                CB_ADDSTRING,
                WPARAM(0),
                LPARAM(w.as_ptr() as isize),
            );
        }
    }
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "BYOK API Key (DPAPI):",
            style: 0,
            rect: [34, 456, 150, 20],
            id: 0,
            font: theme.font_body,
        },
    )?;
    let cmb_provider = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "COMBOBOX",
            text: "",
            style: CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0,
            rect: [188, 452, 128, 120],
            id: ID_CMB_BYOK_PROVIDER,
            font: theme.font_body,
        },
    )?;
    for pid in ["byok_groq", "byok_openai", "byok_gemini"] {
        let w = to_wide_null(pid);
        unsafe {
            let _ = SendMessageW(
                cmb_provider,
                CB_ADDSTRING,
                WPARAM(0),
                LPARAM(w.as_ptr() as isize),
            );
        }
    }
    unsafe {
        let _ = SendMessageW(cmb_provider, CB_SETCURSEL, WPARAM(0), LPARAM(0));
    }
    let edt_api_key = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "EDIT",
            text: "",
            style: WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32 | ES_PASSWORD as u32,
            rect: [324, 452, 224, 24],
            id: ID_EDT_API_KEY,
            font: theme.font_body,
        },
    )?;

    // Card 3: Active App & Rules + Footer Buttons
    let lbl_context = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "App vừa gõ: (chờ focus ứng dụng khác...)",
            style: 0,
            rect: [24, 514, 330, 22],
            id: 0,
            font: theme.font_small,
        },
    )?;
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "BUTTON",
            text: "+ Rule DirectCommit cho app này",
            style: BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
            rect: [362, 510, 202, 28],
            id: ID_BTN_ADD_DIRECT_RULE,
            font: theme.font_small,
        },
    )?;

    let lbl_feedback = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "STATIC",
            text: "Mẹo: Dùng Win + Space nếu muốn chuyển qua lại với bàn phím gốc.",
            style: 0,
            rect: [24, 560, 326, 20],
            id: 0,
            font: theme.font_small,
        },
    )?;
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "BUTTON",
            text: "Lưu & Áp dụng",
            style: BS_DEFPUSHBUTTON as u32 | WS_TABSTOP.0,
            rect: [360, 554, 108, 32],
            id: ID_BTN_SAVE,
            font: theme.font_section,
        },
    )?;
    let _ = create_child(
        hwnd,
        hinst,
        &scale,
        ChildSpec {
            class: "BUTTON",
            text: "Thu gọn Tray",
            style: BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
            rect: [476, 554, 88, 32],
            id: ID_BTN_CLOSE,
            font: theme.font_body,
        },
    )?;

    let save_api_key: SaveApiKeyFn = Arc::new(move |kind: ProviderKind, key: &str| {
        vault
            .set_key(kind, key)
            .map_err(|e| format!("DPAPI vault error: {e}"))
    });

    let mut ctrls = SettingsControls {
        hwnd,
        theme,
        tsf_ready: false,
        lbl_tsf_status,
        btn_fix_tsf,
        chk_vn,
        cmb_method,
        chk_modern,
        chk_smartswitch,
        cmb_presentation,
        edt_sandbox,
        cmb_target_lang,
        cmb_tone,
        cmb_provider,
        edt_api_key,
        lbl_context,
        lbl_feedback,
        daemon,
        save_api_key,
    };
    refresh_controls_from_daemon(&mut ctrls);
    unsafe {
        let _ = InvalidateRect(hwnd, None, true);
    }

    SETTINGS_STATE.with(|cell| {
        *cell.borrow_mut() = Some(ctrls);
    });

    Ok(())
}

fn refresh_controls_from_daemon(st: &mut SettingsControls) {
    let cfg = st.daemon.config_snapshot();
    let active = st.daemon.active_window_context();
    let health = inspect_tsf_health();
    st.tsf_ready = health.is_ready_to_type();

    unsafe {
        let tsf_w = to_wide_null(&health.status_line());
        let _ = SetWindowTextW(st.lbl_tsf_status, PCWSTR(tsf_w.as_ptr()));
        let fix_label = if !health.com_registered || !health.dll_exists_on_disk {
            "Cài đặt TSF DLL"
        } else if !health.active_profile_is_zgo {
            "Bật bàn phím zGo"
        } else {
            "Đã bật zGo TSF"
        };
        let fix_w = to_wide_null(fix_label);
        let _ = SetWindowTextW(st.btn_fix_tsf, PCWSTR(fix_w.as_ptr()));

        let _ = SendMessageW(
            st.chk_vn,
            BM_SETCHECK,
            WPARAM(if cfg.ime.settings.vietnamese_enabled {
                BST_CHECKED
            } else {
                BST_UNCHECKED
            }),
            LPARAM(0),
        );
        let method_idx = match cfg.ime.settings.input_method {
            InputMethod::Telex => 0,
            InputMethod::Vni => 1,
            InputMethod::SimpleTelex1 => 2,
            InputMethod::SimpleTelex2 => 3,
            InputMethod::Adaptive => 4,
        };
        let _ = SendMessageW(st.cmb_method, CB_SETCURSEL, WPARAM(method_idx), LPARAM(0));

        let pres_idx = match cfg.ime.presentation_mode {
            PresentationMode::CompositionUnderline => 0,
            PresentationMode::DirectCommit => 1,
        };
        let _ = SendMessageW(
            st.cmb_presentation,
            CB_SETCURSEL,
            WPARAM(pres_idx),
            LPARAM(0),
        );

        let _ = SendMessageW(
            st.chk_modern,
            BM_SETCHECK,
            WPARAM(if cfg.ime.settings.use_modern_orthography {
                BST_CHECKED
            } else {
                BST_UNCHECKED
            }),
            LPARAM(0),
        );
        let _ = SendMessageW(
            st.chk_smartswitch,
            BM_SETCHECK,
            WPARAM(if cfg.smart_switch.enabled {
                BST_CHECKED
            } else {
                BST_UNCHECKED
            }),
            LPARAM(0),
        );

        let lang_idx = match cfg.translation.target_lang.as_str() {
            "en" => 1,
            "zh" => 2,
            "ja" => 3,
            _ => 0,
        };
        let _ = SendMessageW(
            st.cmb_target_lang,
            CB_SETCURSEL,
            WPARAM(lang_idx),
            LPARAM(0),
        );

        let tone_idx = match cfg.translation.tone {
            TonePreset::Natural => 0,
            TonePreset::TechnicalIt => 1,
            TonePreset::FormalEmail => 2,
        };
        let _ = SendMessageW(st.cmb_tone, CB_SETCURSEL, WPARAM(tone_idx), LPARAM(0));

        let ctx_text = if active.process_name.is_empty() {
            "App vừa gõ: (hãy click sang Notepad / Chrome để nhận diện)".to_string()
        } else {
            format!(
                "App vừa gõ: {} ({:?})",
                active.process_name, active.uia_control
            )
        };
        let w = to_wide_null(&ctx_text);
        let _ = SetWindowTextW(st.lbl_context, PCWSTR(w.as_ptr()));
    }
    let _ = st.edt_sandbox;
}

fn draw_rounded_card(hdc: HDC, r: RECT, fill_col: u32, border_col: u32, radius: i32) {
    unsafe {
        let brush = CreateSolidBrush(COLORREF(fill_col));
        let pen = CreatePen(PS_SOLID, 1, COLORREF(border_col));
        let old_brush = SelectObject(hdc, brush);
        let old_pen = SelectObject(hdc, pen);
        let _ = RoundRect(hdc, r.left, r.top, r.right, r.bottom, radius, radius);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        let _ = DeleteObject(brush);
        let _ = DeleteObject(pen);
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            SETTINGS_STATE.with(|cell| {
                if let Some(st) = cell.borrow().as_ref() {
                    let mut client = RECT::default();
                    let _ = GetClientRect(hwnd, &mut client);
                    let _ = FillRect(hdc, &client, st.theme.brush_bg);

                    let s = |v: i32| st.theme.scale(v);
                    let rad = s(12);
                    // Banner status card
                    let (b_fill, b_border) = if st.tsf_ready {
                        (COL_OK_BG, COL_OK_BORDER)
                    } else {
                        (COL_WARN_BG, COL_WARN_BORDER)
                    };
                    draw_rounded_card(
                        hdc,
                        RECT {
                            left: s(20),
                            top: s(70),
                            right: s(564),
                            bottom: s(132),
                        },
                        b_fill,
                        b_border,
                        rad,
                    );
                    // IME card
                    draw_rounded_card(
                        hdc,
                        RECT {
                            left: s(20),
                            top: s(144),
                            right: s(564),
                            bottom: s(356),
                        },
                        COL_CARD,
                        COL_BORDER,
                        rad,
                    );
                    // Translation card
                    draw_rounded_card(
                        hdc,
                        RECT {
                            left: s(20),
                            top: s(368),
                            right: s(564),
                            bottom: s(498),
                        },
                        COL_CARD,
                        COL_BORDER,
                        rad,
                    );
                }
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            let child = HWND(lparam.0 as *mut _);
            let hdc = HDC(wparam.0 as *mut _);
            let mut result = LRESULT(0);
            SETTINGS_STATE.with(|cell| {
                if let Some(st) = cell.borrow().as_ref() {
                    let _ = SetBkMode(hdc, TRANSPARENT);
                    let _ = SetTextColor(hdc, COLORREF(COL_TEXT));
                    if child == st.lbl_tsf_status {
                        let bg = if st.tsf_ready { COL_OK_BG } else { COL_WARN_BG };
                        let _ = SetBkColor(hdc, COLORREF(bg));
                        result = LRESULT(if st.tsf_ready {
                            st.theme.brush_ok.0 as isize
                        } else {
                            st.theme.brush_warn.0 as isize
                        });
                    } else if child == st.lbl_context || child == st.lbl_feedback {
                        let _ = SetTextColor(hdc, COLORREF(COL_MUTED));
                        let _ = SetBkColor(hdc, COLORREF(COL_BG));
                        result = LRESULT(st.theme.brush_bg.0 as isize);
                    } else {
                        // Top header sits on COL_BG; controls inside cards sit on COL_CARD
                        let mut wr = RECT::default();
                        let _ =
                            windows::Win32::UI::WindowsAndMessaging::GetWindowRect(child, &mut wr);
                        let mut pt = windows::Win32::Foundation::POINT {
                            x: wr.left,
                            y: wr.top,
                        };
                        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
                        if pt.y < st.theme.scale(68) || pt.y > st.theme.scale(502) {
                            let _ = SetBkColor(hdc, COLORREF(COL_BG));
                            result = LRESULT(st.theme.brush_bg.0 as isize);
                        } else {
                            let _ = SetBkColor(hdc, COLORREF(COL_CARD));
                            result = LRESULT(st.theme.brush_card.0 as isize);
                        }
                    }
                }
            });
            if result.0 != 0 {
                result
            } else {
                DefWindowProcW(hwnd, msg, wparam, lparam)
            }
        }
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            match id {
                ID_BTN_FIX_TSF => {
                    let health = inspect_tsf_health();
                    let feedback_msg = if !health.com_registered || !health.dll_exists_on_disk {
                        match ensure_com_registered_via_uac() {
                            Ok(()) => {
                                "Đã yêu cầu quyền Admin đăng ký zgo_tsf.dll. Đang bật zGo TSF..."
                                    .to_string()
                            }
                            Err(e) => e,
                        }
                    } else {
                        match activate_zgo_profile_now() {
                            Ok(()) => {
                                "Đã kích hoạt bàn phím zGo Vietnamese IME thành công!".to_string()
                            }
                            Err(e) => format!("Lỗi bật TSF profile: {e}"),
                        }
                    };
                    SETTINGS_STATE.with(|cell| {
                        if let Some(st) = cell.borrow_mut().as_mut() {
                            refresh_controls_from_daemon(st);
                            let w = to_wide_null(&feedback_msg);
                            let _ = SetWindowTextW(st.lbl_feedback, PCWSTR(w.as_ptr()));
                            let _ = InvalidateRect(hwnd, None, true);
                        }
                    });
                    LRESULT(0)
                }
                ID_BTN_SAVE => {
                    SETTINGS_STATE.with(|cell| {
                        if let Some(st) = cell.borrow_mut().as_mut() {
                            let vn_checked =
                                SendMessageW(st.chk_vn, BM_GETCHECK, WPARAM(0), LPARAM(0)).0
                                    as usize
                                    == BST_CHECKED;
                            let modern_checked =
                                SendMessageW(st.chk_modern, BM_GETCHECK, WPARAM(0), LPARAM(0)).0
                                    as usize
                                    == BST_CHECKED;
                            let smart_checked =
                                SendMessageW(st.chk_smartswitch, BM_GETCHECK, WPARAM(0), LPARAM(0))
                                    .0 as usize
                                    == BST_CHECKED;
                            let method_idx =
                                SendMessageW(st.cmb_method, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                            let method = match method_idx {
                                1 => InputMethod::Vni,
                                2 => InputMethod::SimpleTelex1,
                                3 => InputMethod::SimpleTelex2,
                                4 => InputMethod::Adaptive,
                                _ => InputMethod::Telex,
                            };
                            let pres_idx = SendMessageW(
                                st.cmb_presentation,
                                CB_GETCURSEL,
                                WPARAM(0),
                                LPARAM(0),
                            )
                            .0;
                            let presentation = if pres_idx == 1 {
                                PresentationMode::DirectCommit
                            } else {
                                PresentationMode::CompositionUnderline
                            };
                            let lang_idx = SendMessageW(
                                st.cmb_target_lang,
                                CB_GETCURSEL,
                                WPARAM(0),
                                LPARAM(0),
                            )
                            .0;
                            let target_lang = match lang_idx {
                                1 => "en",
                                2 => "zh",
                                3 => "ja",
                                _ => "vi",
                            };
                            let tone_idx =
                                SendMessageW(st.cmb_tone, CB_GETCURSEL, WPARAM(0), LPARAM(0)).0;
                            let tone = match tone_idx {
                                1 => TonePreset::TechnicalIt,
                                2 => TonePreset::FormalEmail,
                                _ => TonePreset::Natural,
                            };

                            let _ = st.daemon.update_config(|cfg| {
                                cfg.ime.settings.vietnamese_enabled = vn_checked;
                                cfg.ime.settings.use_modern_orthography = modern_checked;
                                cfg.ime.settings.input_method = method;
                                cfg.ime.presentation_mode = presentation;
                                cfg.smart_switch.enabled = smart_checked;
                                cfg.translation.target_lang = target_lang.to_string();
                                cfg.translation.tone = tone;
                            });
                            let _ = st.daemon.record_smart_switch_for_active();
                            if vn_checked {
                                let _ = activate_zgo_profile_now();
                            }

                            let mut key_buf = vec![0u16; 256];
                            let key_len = GetWindowTextW(st.edt_api_key, &mut key_buf);
                            if key_len > 0 {
                                let key_str =
                                    String::from_utf16_lossy(&key_buf[..key_len as usize]);
                                let trimmed = key_str.trim();
                                if !trimmed.is_empty() {
                                    let prov_idx = SendMessageW(
                                        st.cmb_provider,
                                        CB_GETCURSEL,
                                        WPARAM(0),
                                        LPARAM(0),
                                    )
                                    .0;
                                    let kind = match prov_idx {
                                        1 => ProviderKind::ByokOpenAi,
                                        2 => ProviderKind::ByokGemini,
                                        _ => ProviderKind::ByokGroq,
                                    };
                                    if (st.save_api_key)(kind, trimmed).is_ok() {
                                        let empty = to_wide_null("");
                                        let _ =
                                            SetWindowTextW(st.edt_api_key, PCWSTR(empty.as_ptr()));
                                    }
                                }
                            }
                            refresh_controls_from_daemon(st);
                            let saved_w =
                                to_wide_null("Đã lưu cấu hình & đồng bộ ngay tới TSF IME!");
                            let _ = SetWindowTextW(st.lbl_feedback, PCWSTR(saved_w.as_ptr()));
                            let _ = InvalidateRect(hwnd, None, true);
                        }
                    });
                    LRESULT(0)
                }
                ID_BTN_ADD_DIRECT_RULE => {
                    SETTINGS_STATE.with(|cell| {
                        if let Some(st) = cell.borrow().as_ref() {
                            let proc = st.daemon.active_process();
                            if !proc.is_empty() {
                                let _ = st.daemon.update_config(|cfg| {
                                    cfg.user_rules.push(AppRule {
                                        name: format!("user-direct:{proc}"),
                                        process_pattern: proc.clone(),
                                        title_contains: None,
                                        uia_control_type: None,
                                        presentation_mode: Some(PresentationMode::DirectCommit),
                                        vietnamese_enabled: None,
                                        input_method: None,
                                        priority: 50,
                                        enabled: true,
                                    });
                                });
                                let msg =
                                    to_wide_null(&format!("Đã thêm rule DirectCommit cho {proc}."));
                                let _ = SetWindowTextW(st.lbl_feedback, PCWSTR(msg.as_ptr()));
                            }
                        }
                    });
                    LRESULT(0)
                }
                ID_BTN_CLOSE => {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    LRESULT(0)
                }
                _ => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_CLOSE => {
            let _ = ShowWindow(hwnd, SW_HIDE);
            LRESULT(0)
        }
        WM_DESTROY => {
            SETTINGS_STATE.with(|cell| {
                *cell.borrow_mut() = None;
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

pub fn close_settings_window() {
    SETTINGS_STATE.with(|cell| {
        if let Some(st) = cell.borrow_mut().take() {
            unsafe {
                let _ = DestroyWindow(st.hwnd);
            }
        }
    });
}
