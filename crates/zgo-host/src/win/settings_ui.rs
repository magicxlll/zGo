//! Pure Win32 native Settings dialog for zGo (zero WebView2/Electron overhead).

use std::cell::RefCell;
use std::sync::Arc;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetWindowTextW, RegisterClassW, SendMessageW,
    SetForegroundWindow, SetWindowTextW, ShowWindow, BM_GETCHECK, BM_SETCHECK, BS_AUTOCHECKBOX,
    BS_PUSHBUTTON, CBS_DROPDOWNLIST, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, ES_AUTOHSCROLL,
    ES_PASSWORD, HMENU, SW_HIDE, SW_SHOW, WM_CLOSE, WM_COMMAND, WNDCLASSW, WS_BORDER, WS_CAPTION,
    WS_CHILD, WS_OVERLAPPED, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE,
};
use zgo_core::InputMethod;
use zgo_translate::ProviderKind;
use zgo_tsf::ipc::{AppRule, PresentationMode};

use crate::daemon::HostDaemon;
use crate::vault::{KeyVault, SecretCrypto};

const ID_CHK_VN_ENABLED: i32 = 2001;
const ID_CMB_METHOD: i32 = 2002;
const ID_CHK_MODERN_TONE: i32 = 2003;
const ID_CHK_SMARTSWITCH: i32 = 2004;
const ID_CMB_BYOK_PROVIDER: i32 = 2005;
const ID_EDT_API_KEY: i32 = 2006;
const ID_BTN_ADD_DIRECT_RULE: i32 = 2007;
const ID_BTN_SAVE: i32 = 2008;
const ID_BTN_CLOSE: i32 = 2009;

const BST_CHECKED: usize = 1;
const BST_UNCHECKED: usize = 0;

type SaveApiKeyFn = Arc<dyn Fn(ProviderKind, &str) -> Result<(), String> + Send + Sync>;

struct SettingsControls {
    hwnd: HWND,
    chk_vn: HWND,
    cmb_method: HWND,
    chk_modern: HWND,
    chk_smartswitch: HWND,
    cmb_provider: HWND,
    edt_api_key: HWND,
    lbl_context: HWND,
    daemon: Arc<HostDaemon>,
    save_api_key: SaveApiKeyFn,
}

thread_local! {
    static SETTINGS_STATE: RefCell<Option<SettingsControls>> = const { RefCell::new(None) };
}

fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

struct ChildSpec<'a> {
    class: &'a str,
    text: &'a str,
    style: u32,
    rect: [i32; 4],
    id: i32,
}

fn create_child(parent: HWND, hinst: HINSTANCE, spec: ChildSpec<'_>) -> Result<HWND, String> {
    let class_w = to_wide_null(spec.class);
    let text_w = to_wide_null(spec.text);
    let [x, y, w, h] = spec.rect;
    unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(class_w.as_ptr()),
            PCWSTR(text_w.as_ptr()),
            windows::Win32::UI::WindowsAndMessaging::WINDOW_STYLE(
                WS_CHILD.0 | WS_VISIBLE.0 | spec.style,
            ),
            x,
            y,
            w,
            h,
            parent,
            HMENU(spec.id as isize as *mut _),
            hinst,
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW child {}: {e}", spec.class))
}

pub fn show_settings_window<C: SecretCrypto + 'static>(
    daemon: Arc<HostDaemon>,
    vault: Arc<KeyVault<C>>,
) -> Result<(), String> {
    let already_open = SETTINGS_STATE.with(|cell| {
        if let Some(st) = cell.borrow().as_ref() {
            unsafe {
                let _ = ShowWindow(st.hwnd, SW_SHOW);
                let _ = SetForegroundWindow(st.hwnd);
            }
            refresh_controls_from_daemon(st);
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
    let class_name = to_wide_null("zGoSettingsWindowClass");
    let wc = WNDCLASSW {
        lpfnWndProc: Some(settings_wnd_proc),
        hInstance: hinst,
        lpszClassName: PCWSTR(class_name.as_ptr()),
        ..Default::default()
    };
    unsafe {
        RegisterClassW(&wc);
    }

    let title_w = to_wide_null("zGo Settings — Vietnamese IME & Hybrid Translate");
    let hwnd = unsafe {
        CreateWindowExW(
            Default::default(),
            PCWSTR(class_name.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
            180,
            140,
            460,
            370,
            None,
            None,
            hinst,
            None,
        )
    }
    .map_err(|e| format!("CreateWindowExW settings window: {e}"))?;

    let chk_vn = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "BUTTON",
            text: "Enable Vietnamese Typing (Ctrl+Shift+V)",
            style: BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
            rect: [20, 18, 400, 24],
            id: ID_CHK_VN_ENABLED,
        },
    )?;
    let _ = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "STATIC",
            text: "Input Method:",
            style: 0,
            rect: [20, 54, 120, 20],
            id: 0,
        },
    )?;
    let cmb_method = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "COMBOBOX",
            text: "",
            style: CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0,
            rect: [150, 50, 270, 140],
            id: ID_CMB_METHOD,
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

    let chk_modern = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "BUTTON",
            text: "Use Modern Tone Placement (hoa -> hoà / thuý)",
            style: BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
            rect: [20, 88, 400, 24],
            id: ID_CHK_MODERN_TONE,
        },
    )?;
    let chk_smartswitch = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "BUTTON",
            text: "Enable SmartSwitch (Remember VN/EN per app)",
            style: BS_AUTOCHECKBOX as u32 | WS_TABSTOP.0,
            rect: [20, 118, 400, 24],
            id: ID_CHK_SMARTSWITCH,
        },
    )?;

    let _ = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "STATIC",
            text: "BYOK API Key (DPAPI encrypted):",
            style: 0,
            rect: [20, 154, 240, 20],
            id: 0,
        },
    )?;
    let cmb_provider = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "COMBOBOX",
            text: "",
            style: CBS_DROPDOWNLIST as u32 | WS_TABSTOP.0,
            rect: [20, 178, 150, 120],
            id: ID_CMB_BYOK_PROVIDER,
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
        ChildSpec {
            class: "EDIT",
            text: "",
            style: WS_BORDER.0 | WS_TABSTOP.0 | ES_AUTOHSCROLL as u32 | ES_PASSWORD as u32,
            rect: [180, 178, 240, 24],
            id: ID_EDT_API_KEY,
        },
    )?;

    let lbl_context = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "STATIC",
            text: "Active Window: (waiting)",
            style: 0,
            rect: [20, 220, 400, 22],
            id: 0,
        },
    )?;

    let _ = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "BUTTON",
            text: "Add DirectCommit Rule for Active App",
            style: BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
            rect: [20, 252, 260, 28],
            id: ID_BTN_ADD_DIRECT_RULE,
        },
    )?;
    let _ = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "BUTTON",
            text: "Save",
            style: BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
            rect: [240, 292, 85, 28],
            id: ID_BTN_SAVE,
        },
    )?;
    let _ = create_child(
        hwnd,
        hinst,
        ChildSpec {
            class: "BUTTON",
            text: "Close",
            style: BS_PUSHBUTTON as u32 | WS_TABSTOP.0,
            rect: [335, 292, 85, 28],
            id: ID_BTN_CLOSE,
        },
    )?;

    let save_api_key: SaveApiKeyFn = Arc::new(move |kind: ProviderKind, key: &str| {
        vault
            .set_key(kind, key)
            .map_err(|e| format!("DPAPI vault error: {e}"))
    });

    let ctrls = SettingsControls {
        hwnd,
        chk_vn,
        cmb_method,
        chk_modern,
        chk_smartswitch,
        cmb_provider,
        edt_api_key,
        lbl_context,
        daemon,
        save_api_key,
    };
    refresh_controls_from_daemon(&ctrls);
    SETTINGS_STATE.with(|cell| {
        *cell.borrow_mut() = Some(ctrls);
    });

    Ok(())
}

fn refresh_controls_from_daemon(st: &SettingsControls) {
    let cfg = st.daemon.config_snapshot();
    let active = st.daemon.active_window_context();
    unsafe {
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
        let ctx_text = if active.process_name.is_empty() {
            "Active App: (none detected yet)".to_string()
        } else {
            format!(
                "Active App: {} ({:?})",
                active.process_name, active.uia_control
            )
        };
        let w = to_wide_null(&ctx_text);
        let _ = SetWindowTextW(st.lbl_context, PCWSTR(w.as_ptr()));
    }
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            match id {
                ID_BTN_SAVE => {
                    SETTINGS_STATE.with(|cell| {
                        if let Some(st) = cell.borrow().as_ref() {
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

                            let _ = st.daemon.update_config(|cfg| {
                                cfg.ime.settings.vietnamese_enabled = vn_checked;
                                cfg.ime.settings.use_modern_orthography = modern_checked;
                                cfg.ime.settings.input_method = method;
                                cfg.smart_switch.enabled = smart_checked;
                            });
                            let _ = st.daemon.record_smart_switch_for_active();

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
                        }
                    });
                    let _ = ShowWindow(hwnd, SW_HIDE);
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
        windows::Win32::UI::WindowsAndMessaging::WM_DESTROY => {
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
