//! Background Windows translation worker reusing OS `WinHTTP`, clipboard, OCR, TTS, and overlay.

use std::{
    ffi::c_void,
    sync::{
        Arc, OnceLock,
        atomic::Ordering,
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use windows::{
    Win32::{
        Networking::WinHttp::{
            URL_COMPONENTS, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE,
            WINHTTP_OPTION_REDIRECT_POLICY, WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP,
            WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle,
            WinHttpConnect, WinHttpCrackUrl, WinHttpOpen, WinHttpOpenRequest,
            WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
            WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
        },
        UI::Input::KeyboardAndMouse::{
            INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput, VK_CONTROL,
        },
    },
    core::{PCWSTR, PWSTR, w},
};
use zgo_translate::{
    HttpMethod, HttpRequest, HttpResponse, HttpTransport, TranslateError, TranslationRequest,
    validate_endpoint_url,
};

use crate::{
    clipboard, diag, ocr,
    secrets::MapVaultLookup,
    state::{SharedApp, WebviewEvent, ZGO_INJECTED_TAG, to_wide_null, wide_slice_to_string},
    translate_overlay::{self, OverlayContent},
    tts,
};

const MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;
const INTERNET_SCHEME_HTTPS: i32 = 2;

struct HInternetGuard(*mut c_void);

impl Drop for HInternetGuard {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                let _ = WinHttpCloseHandle(self.0);
            }
        }
    }
}

pub struct WinHttpTransport;

impl HttpTransport for WinHttpTransport {
    fn send(&self, request: &HttpRequest) -> Result<HttpResponse, TranslateError> {
        validate_endpoint_url(&request.url)?;
        let wide = to_wide_null(&request.url);
        let mut host_buf = vec![0u16; 512];
        let mut path_buf = vec![0u16; 4096];
        let mut extra_buf = vec![0u16; 4096];
        let mut parts = URL_COMPONENTS {
            dwStructSize: size_of::<URL_COMPONENTS>() as u32,
            lpszHostName: PWSTR(host_buf.as_mut_ptr()),
            dwHostNameLength: host_buf.len() as u32,
            lpszUrlPath: PWSTR(path_buf.as_mut_ptr()),
            dwUrlPathLength: path_buf.len() as u32,
            lpszExtraInfo: PWSTR(extra_buf.as_mut_ptr()),
            dwExtraInfoLength: extra_buf.len() as u32,
            ..Default::default()
        };

        unsafe {
            WinHttpCrackUrl(&wide[..wide.len() - 1], 0, &mut parts)
                .map_err(|e| TranslateError::InvalidUrl(e.to_string()))?;
        }
        let is_https = parts.nScheme.0 == INTERNET_SCHEME_HTTPS;
        let host = wide_slice_to_string(&host_buf[..parts.dwHostNameLength as usize]);
        let path = wide_slice_to_string(&path_buf[..parts.dwUrlPathLength as usize]);
        let extra = wide_slice_to_string(&extra_buf[..parts.dwExtraInfoLength as usize]);
        let mut path_and_query = String::with_capacity(path.len() + extra.len() + 1);
        if path.is_empty() {
            path_and_query.push('/');
        } else {
            path_and_query.push_str(&path);
        }
        path_and_query.push_str(&extra);

        let ua = to_wide_null(&format!("zGo/{}", env!("CARGO_PKG_VERSION")));
        let session_ptr = unsafe {
            WinHttpOpen(
                PCWSTR(ua.as_ptr()),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                None,
                None,
                0,
            )
        };
        if session_ptr.is_null() {
            return Err(TranslateError::Transport(
                "Không khởi tạo được kết nối mạng.".into(),
            ));
        }
        let session = HInternetGuard(session_ptr);
        let timeout = request.timeout_ms.clamp(2_000, 30_000) as i32;
        unsafe {
            let _ = WinHttpSetTimeouts(session.0, timeout, timeout, timeout, timeout);
        }

        let host_w = to_wide_null(&host);
        let conn_ptr =
            unsafe { WinHttpConnect(session.0, PCWSTR(host_w.as_ptr()), parts.nPort, 0) };
        if conn_ptr.is_null() {
            return Err(TranslateError::Transport(
                "Không kết nối được tới máy chủ dịch.".into(),
            ));
        }
        let conn = HInternetGuard(conn_ptr);

        let verb = match request.method {
            HttpMethod::Get => w!("GET"),
            HttpMethod::Post => w!("POST"),
        };
        let path_w = to_wide_null(&path_and_query);
        let flags = if is_https {
            WINHTTP_FLAG_SECURE
        } else {
            Default::default()
        };
        let req_ptr = unsafe {
            WinHttpOpenRequest(
                conn.0,
                verb,
                PCWSTR(path_w.as_ptr()),
                None,
                None,
                std::ptr::null(),
                flags,
            )
        };
        if req_ptr.is_null() {
            return Err(TranslateError::Transport(
                "Không tạo được yêu cầu HTTP.".into(),
            ));
        }
        let req = HInternetGuard(req_ptr);

        if is_https {
            let policy: u32 = WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP;
            unsafe {
                let _ = WinHttpSetOption(
                    Some(req.0),
                    WINHTTP_OPTION_REDIRECT_POLICY,
                    Some(&policy.to_ne_bytes()),
                );
            }
        }

        let header_block: String = request
            .headers
            .iter()
            .map(|(k, v)| format!("{k}: {v}\r\n"))
            .collect();
        let headers_w = (!header_block.is_empty()).then(|| to_wide_null(&header_block));
        let headers_slice = headers_w.as_ref().map(|h| &h[..h.len() - 1]);
        let body_bytes = request.body.as_deref().map(str::as_bytes);
        let body_len = body_bytes.map_or(0, |b| b.len() as u32);
        let body_ptr = body_bytes.map(|b| b.as_ptr().cast::<c_void>());

        unsafe {
            WinHttpSendRequest(req.0, headers_slice, body_ptr, body_len, body_len, 0)
                .map_err(|e| TranslateError::Transport(e.to_string()))?;
            WinHttpReceiveResponse(req.0, std::ptr::null_mut())
                .map_err(|e| TranslateError::Transport(e.to_string()))?;
        }

        let mut status: u32 = 0;
        let mut status_sz: u32 = size_of::<u32>() as u32;
        unsafe {
            WinHttpQueryHeaders(
                req.0,
                WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
                None,
                Some((&raw mut status).cast()),
                &mut status_sz,
                std::ptr::null_mut(),
            )
            .map_err(|e| TranslateError::Transport(e.to_string()))?;
        }

        let mut out = Vec::new();
        loop {
            let mut avail: u32 = 0;
            unsafe {
                WinHttpQueryDataAvailable(req.0, &mut avail)
                    .map_err(|e| TranslateError::Transport(e.to_string()))?;
            }
            if avail == 0 {
                break;
            }
            let chunk_len = (avail as usize).min(64 * 1024);
            if out.len().saturating_add(chunk_len) > MAX_RESPONSE_BYTES {
                return Err(TranslateError::Transport(
                    "Phản hồi máy chủ dịch vượt giới hạn an toàn.".into(),
                ));
            }
            let mut buf = vec![0u8; chunk_len];
            let mut read: u32 = 0;
            unsafe {
                WinHttpReadData(req.0, buf.as_mut_ptr().cast(), chunk_len as u32, &mut read)
                    .map_err(|e| TranslateError::Transport(e.to_string()))?;
            }
            if read == 0 {
                break;
            }
            out.extend_from_slice(&buf[..read as usize]);
        }

        Ok(HttpResponse {
            status: status as u16,
            body: String::from_utf8_lossy(&out).into_owned(),
        })
    }
}

pub enum TranslateJob {
    Text {
        text: String,
        source_lang: Option<String>,
        target_lang: Option<String>,
        origin: String,
        show_overlay: bool,
        notify_ui: bool,
    },
    Clipboard {
        auto_monitor: bool,
    },
    Selection,
    OcrRegion,
    Quit,
}

static TRANSLATE_TX: OnceLock<SyncSender<TranslateJob>> = OnceLock::new();

pub fn init_channel() -> Receiver<TranslateJob> {
    let (tx, rx) = mpsc::sync_channel::<TranslateJob>(32);
    let _ = TRANSLATE_TX.set(tx);
    rx
}

pub fn enqueue(job: TranslateJob) {
    if let Some(tx) = TRANSLATE_TX.get() {
        let _ = tx.try_send(job);
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn send_ctrl_c() {
    let key = |vk: u16, up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY(vk),
                dwFlags: if up {
                    KEYEVENTF_KEYUP
                } else {
                    Default::default()
                },
                dwExtraInfo: ZGO_INJECTED_TAG,
                ..Default::default()
            },
        },
    };
    let inputs = [
        key(VK_CONTROL.0, false),
        key(b'C' as u16, false),
        key(b'C' as u16, true),
        key(VK_CONTROL.0, true),
    ];
    unsafe {
        let _ = SendInput(&inputs, size_of::<INPUT>() as i32);
    }
}

fn execute_translation(
    shared: &Arc<SharedApp>,
    text: String,
    source_lang: Option<String>,
    target_lang: Option<String>,
    origin: String,
    show_overlay: bool,
    notify_ui: bool,
) {
    let cfg = shared
        .translate_config
        .lock()
        .map(|c| c.clone())
        .unwrap_or_default();
    let keys = shared
        .secrets
        .lock()
        .map(|v| MapVaultLookup(v.snapshot_map()))
        .unwrap_or_else(|_| MapVaultLookup(Default::default()));

    let req = TranslationRequest {
        text: text.clone(),
        source_lang,
        target_lang,
        origin: origin.clone(),
    };

    let transport = WinHttpTransport;
    let res = match shared.translate_engine.lock() {
        Ok(mut engine) => engine.translate(&req, &cfg, Some(&keys), &transport),
        Err(_) => Err(TranslateError::Transport("Lỗi khóa nội bộ bộ dịch.".into())),
    };

    match res {
        Ok(out) => {
            if show_overlay {
                let dark = shared.dark_mode_active.load(Ordering::Acquire);
                translate_overlay::show(OverlayContent {
                    header: format!(
                        "{} -> {} · {}",
                        out.detected_lang.as_deref().unwrap_or(&out.source_lang),
                        out.target_lang,
                        out.provider_label
                    ),
                    original: cfg
                        .show_original_in_overlay
                        .then_some(out.cleaned_text.clone()),
                    translated: out.translated_text.clone(),
                    dark,
                    auto_hide_sec: cfg.overlay_auto_hide_sec,
                });
            }
            if cfg.tts_enabled && cfg.tts_auto_speak {
                tts::speak(out.translated_text.clone());
            }
            if notify_ui || shared.settings_open.load(Ordering::Acquire) {
                let json = serde_json::json!({
                    "type": "translate_result",
                    "data": {
                        "ok": true,
                        "original_text": out.original_text,
                        "translated_text": out.translated_text,
                        "provider_label": out.provider_label,
                        "latency_ms": out.latency_ms,
                        "from_cache": out.from_cache,
                        "origin": out.origin
                    }
                })
                .to_string();
                shared.send_webview_event(WebviewEvent::PushJson(json));
                shared.notify_state_changed();
            }
        }
        Err(err) => {
            let msg = err.to_string();
            diag::log(&format!("translate failed origin={origin}: {msg}"));
            if show_overlay {
                let dark = shared.dark_mode_active.load(Ordering::Acquire);
                translate_overlay::show(OverlayContent {
                    header: "zGo — Dịch thuật".into(),
                    original: None,
                    translated: msg.clone(),
                    dark,
                    auto_hide_sec: 5,
                });
            }
            if notify_ui || shared.settings_open.load(Ordering::Acquire) {
                let json = serde_json::json!({
                    "type": "translate_result",
                    "data": {
                        "ok": false,
                        "message": msg
                    }
                })
                .to_string();
                shared.send_webview_event(WebviewEvent::PushJson(json));
            }
        }
    }
}

pub fn run_translate_loop(shared: Arc<SharedApp>, rx: Receiver<TranslateJob>) {
    let mut last_auto_clip = String::new();
    while let Ok(job) = rx.recv() {
        match job {
            TranslateJob::Text {
                text,
                source_lang,
                target_lang,
                origin,
                show_overlay,
                notify_ui,
            } => {
                execute_translation(
                    &shared,
                    text,
                    source_lang,
                    target_lang,
                    origin,
                    show_overlay,
                    notify_ui,
                );
            }
            TranslateJob::Clipboard { auto_monitor } => {
                if auto_monitor {
                    let ignore_until = shared.clipboard_ignore_until_ms.load(Ordering::Acquire);
                    if now_ms() < ignore_until {
                        continue;
                    }
                    let enabled = shared
                        .translate_config
                        .lock()
                        .map(|c| c.enabled && c.auto_clipboard)
                        .unwrap_or(false);
                    if !enabled {
                        continue;
                    }
                }
                let Ok(text) = clipboard::read_unicode() else {
                    continue;
                };
                if text.trim().is_empty() {
                    continue;
                }
                if auto_monitor && text == last_auto_clip {
                    continue;
                }
                if auto_monitor {
                    last_auto_clip = text.clone();
                }
                execute_translation(
                    &shared,
                    text,
                    None,
                    None,
                    if auto_monitor {
                        "clipboard_auto"
                    } else {
                        "clipboard"
                    }
                    .to_string(),
                    true,
                    false,
                );
            }
            TranslateJob::Selection => {
                shared
                    .clipboard_ignore_until_ms
                    .store(now_ms() + 800, Ordering::Release);
                let prev = clipboard::read_unicode().ok();
                thread::sleep(Duration::from_millis(80));
                send_ctrl_c();
                thread::sleep(Duration::from_millis(140));
                let selected = clipboard::read_unicode().ok().unwrap_or_default();
                if let Some(old) = prev {
                    shared
                        .clipboard_ignore_until_ms
                        .store(now_ms() + 400, Ordering::Release);
                    let _ = clipboard::write_unicode(&old);
                }
                if !selected.trim().is_empty() {
                    execute_translation(
                        &shared,
                        selected,
                        None,
                        None,
                        "selection".to_string(),
                        true,
                        false,
                    );
                }
            }
            TranslateJob::OcrRegion => {
                let Some(rect) = ocr::select_screen_region() else {
                    continue;
                };
                let src_lang = shared
                    .translate_config
                    .lock()
                    .map(|c| c.source_lang.clone())
                    .unwrap_or_else(|_| "auto".to_string());
                match ocr::capture_region_bmp(rect)
                    .and_then(|bmp| ocr::recognize_bmp(&bmp, &src_lang))
                {
                    Ok(recognized) => {
                        execute_translation(
                            &shared,
                            recognized,
                            None,
                            None,
                            "ocr".to_string(),
                            true,
                            true,
                        );
                    }
                    Err(err) => {
                        diag::log(&format!("OCR failed: {err}"));
                        let dark = shared.dark_mode_active.load(Ordering::Acquire);
                        translate_overlay::show(OverlayContent {
                            header: "zGo — OCR".into(),
                            original: None,
                            translated: err,
                            dark,
                            auto_hide_sec: 5,
                        });
                    }
                }
            }
            TranslateJob::Quit => break,
        }
    }
}
