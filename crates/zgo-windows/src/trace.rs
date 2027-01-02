//! Diagnostic recorder for typing bugs that only show up on a real machine.
//!
//! Built only with `--features trace` and off until switched on from the tray. Events go to
//! `%LOCALAPPDATA%\zGo\trace\*.jsonl`; if `ZGO_TRACE_SINK=host:port` was set at build time, a
//! second thread also streams that file there. The keyboard hook only ever does a `try_send`.

use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    net::{TcpStream, ToSocketAddrs},
    path::PathBuf,
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicU64, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError, SyncSender},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use serde_json::{Value, json};
use windows::Win32::{
    System::{
        Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx,
            CoUninitialize,
        },
        Diagnostics::Debug::MessageBeep,
    },
    UI::{
        Accessibility::{
            CUIAutomation8, IUIAutomation, IUIAutomationTextPattern, TextPatternRangeEndpoint_End,
            TextPatternRangeEndpoint_Start, TextUnit_Character, UIA_TextPatternId,
        },
        WindowsAndMessaging::MB_OK,
    },
};

use crate::{diag, state::SharedApp};

const MAX_DURATION: Duration = Duration::from_secs(30 * 60);
/// Pause in typing after which the screen is compared with the typing session.
const IDLE: Duration = Duration::from_millis(400);
const CONTEXT_CHARS: i32 = 80;

static ON: AtomicBool = AtomicBool::new(false);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static TX: OnceLock<SyncSender<Value>> = OnceLock::new();
/// File being recorded; kept after switching off so the rest can still be sent.
static CURRENT: Mutex<Option<PathBuf>> = Mutex::new(None);

pub fn is_on() -> bool {
    ON.load(Ordering::Relaxed)
}

pub fn emit(mut event: Value) {
    event["t"] = json!(now_ms());
    if let Some(tx) = TX.get()
        && tx.try_send(event).is_err()
    {
        DROPPED.fetch_add(1, Ordering::Relaxed);
    }
}

/// Records that the user just saw wrong text.
pub fn mark() {
    emit(json!({ "ev": "mark" }));
}

pub fn set_on(on: bool) {
    if on {
        let dir = diag::log_path().with_file_name("trace");
        if let Err(err) = fs::create_dir_all(&dir) {
            diag::log(&format!("trace folder failed: {err}"));
            return;
        }
        if let Ok(mut current) = CURRENT.lock() {
            *current = Some(dir.join(format!("trace-{}.jsonl", now_ms())));
        }
        ON.store(true, Ordering::Release);
        emit(json!({ "ev": "start", "version": env!("CARGO_PKG_VERSION") }));
    } else {
        emit(json!({ "ev": "stop" }));
        ON.store(false, Ordering::Release);
    }
    diag::log(&format!("typing trace on={on}"));
}

pub fn start(shared: Arc<SharedApp>) {
    let (tx, rx) = mpsc::sync_channel(8192);
    let _ = TX.set(tx);
    let _ = thread::Builder::new()
        .name("zgo-trace".to_string())
        .spawn(move || record(&shared, &rx));
    if let Some(sink) = option_env!("ZGO_TRACE_SINK").filter(|s| !s.is_empty()) {
        let _ = thread::Builder::new()
            .name("zgo-trace-net".to_string())
            .spawn(move || stream(sink));
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn record(shared: &SharedApp, rx: &Receiver<Value>) {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let automation: Option<IUIAutomation> =
        unsafe { CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER) }.ok();
    let mut file: Option<(PathBuf, File)> = None;
    let mut began = Instant::now();
    let mut typed_since_check = false;

    while !shared.app_quitting.load(Ordering::Acquire) {
        let (event, idle) = match rx.recv_timeout(IDLE) {
            Ok(event) => (Some(event), false),
            Err(RecvTimeoutError::Timeout) => (None, true),
            Err(RecvTimeoutError::Disconnected) => break,
        };
        let kind = event
            .as_ref()
            .and_then(|e| e["ev"].as_str())
            .unwrap_or_default()
            .to_string();
        if kind == "start" {
            began = Instant::now();
        }
        typed_since_check |= kind == "key";
        if let Some(event) = event {
            write_event(&mut file, &event);
        }
        if kind == "mark" {
            let _ = unsafe { MessageBeep(MB_OK) };
        }
        if is_on() && (kind == "mark" || (idle && typed_since_check)) {
            typed_since_check = false;
            if let Some(event) = compare_with_screen(shared, automation.as_ref()) {
                write_event(&mut file, &event);
            }
        }
        if is_on() && began.elapsed() > MAX_DURATION {
            set_on(false);
            shared.notify_state_changed();
        }
    }
    drop(automation);
    if com_ok {
        unsafe { CoUninitialize() };
    }
}

fn write_event(file: &mut Option<(PathBuf, File)>, event: &Value) {
    let Some(path) = CURRENT.lock().ok().and_then(|c| c.clone()) else {
        return;
    };
    if file.as_ref().is_none_or(|(open, _)| *open != path) {
        *file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            .ok()
            .map(|f| (path, f));
    }
    if let Some((_, f)) = file {
        let dropped = DROPPED.swap(0, Ordering::Relaxed);
        if dropped > 0 {
            let _ = writeln!(f, "{}", json!({ "ev": "dropped", "count": dropped }));
        }
        let _ = writeln!(f, "{event}");
    }
}

/// Compares the text before the caret with what the typing session believes is there.
fn compare_with_screen(shared: &SharedApp, automation: Option<&IUIAutomation>) -> Option<Value> {
    if shared.is_field_protected.load(Ordering::Acquire) {
        return None;
    }
    let expected = shared.session.try_lock().ok()?.current_line().to_string();
    let Some((before, selected)) = automation.and_then(text_before_caret) else {
        return Some(json!({ "ev": "screen", "t": now_ms(), "readable": false,
            "expected": expected }));
    };
    let plain = |s: &str| s.replace('\u{a0}', " ").trim_end().to_string();
    let wanted: Vec<char> = plain(&expected).chars().collect();
    let tail: String = wanted[wanted.len().saturating_sub(40)..].iter().collect();
    Some(
        json!({ "ev": "screen", "t": now_ms(), "readable": true, "before": before,
        "selected": selected, "expected": expected,
        "mismatch": !plain(&before).ends_with(&tail) }),
    )
}

fn text_before_caret(automation: &IUIAutomation) -> Option<(String, String)> {
    unsafe {
        let element = automation.GetFocusedElement().ok()?;
        let pattern: IUIAutomationTextPattern =
            element.GetCurrentPatternAs(UIA_TextPatternId).ok()?;
        let selection = pattern.GetSelection().ok()?.GetElement(0).ok()?;
        let before = selection.Clone().ok()?;
        before
            .MoveEndpointByRange(
                TextPatternRangeEndpoint_End,
                &selection,
                TextPatternRangeEndpoint_Start,
            )
            .ok()?;
        before
            .MoveEndpointByUnit(
                TextPatternRangeEndpoint_Start,
                TextUnit_Character,
                -CONTEXT_CHARS,
            )
            .ok()?;
        Some((
            before.GetText(CONTEXT_CHARS * 2).ok()?.to_string(),
            selection.GetText(CONTEXT_CHARS).ok()?.to_string(),
        ))
    }
}

/// Follows the recorded file and sends it on, resuming where it stopped after a lost connection.
fn stream(sink: &str) {
    let mut socket: Option<TcpStream> = None;
    let mut sending: Option<PathBuf> = None;
    let mut offset = 0u64;
    loop {
        thread::sleep(Duration::from_millis(250));
        // Finish the previous file before moving on to a new one.
        let chunk = sending.as_ref().map(|p| read_from(p, offset));
        let chunk = match chunk {
            Some(data) if !data.is_empty() => data,
            _ => {
                let current = CURRENT.lock().ok().and_then(|c| c.clone());
                if current != sending {
                    sending = current;
                    offset = 0;
                }
                continue;
            }
        };
        if socket.is_none() {
            socket = connect(sink);
        }
        let Some(stream) = socket.as_mut() else {
            thread::sleep(Duration::from_secs(5));
            continue;
        };
        if stream.write_all(&chunk).is_ok() {
            offset += chunk.len() as u64;
        } else {
            socket = None;
        }
    }
}

/// Reads whole lines only, so a reconnect never continues in the middle of one.
fn read_from(path: &PathBuf, offset: u64) -> Vec<u8> {
    let mut data = Vec::new();
    if let Ok(mut file) = File::open(path)
        && file.seek(SeekFrom::Start(offset)).is_ok()
    {
        let _ = file.take(256 * 1024).read_to_end(&mut data);
    }
    let end = data.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    data.truncate(end);
    data
}

fn connect(sink: &str) -> Option<TcpStream> {
    let addr = sink.to_socket_addrs().ok()?.next()?;
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).ok()?;
    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_nodelay(true);
    Some(stream)
}
