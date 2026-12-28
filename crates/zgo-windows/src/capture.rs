//! Native Windows screenshot capture, pure-Rust PNG encoder, clipboard image copy,
//! video screen recording (`ffmpeg` primary, zero-dep RIFF MJPEG `.avi` fallback), and PNG OCR.

use std::{
    env, fs,
    io::Write,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use flate2::{Compression, write::ZlibEncoder};
use windows::{
    Globalization::Language,
    Graphics::Imaging::{BitmapDecoder, BitmapEncoder, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::{DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::{
        Foundation::RECT,
        Graphics::Gdi::{
            BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CreateCompatibleBitmap,
            CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, GetDIBits,
            ReleaseDC, SRCCOPY, SelectObject,
        },
        System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize},
        UI::WindowsAndMessaging::{
            GetSystemMetrics, SM_CXSCREEN, SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN,
            SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN,
        },
    },
    core::HSTRING,
};

use crate::{
    clipboard, diag, ocr,
    state::{SharedApp, WebviewEvent},
};

/// Returns (and creates if needed) `%USERPROFILE%\Pictures\zGo Captures`.
pub fn captures_dir() -> PathBuf {
    let base = env::var_os("USERPROFILE")
        .map(PathBuf::from)
        .map(|p| p.join("Pictures"))
        .or_else(|| env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .unwrap_or_else(|| PathBuf::from("."));
    let dir = base.join("zGo Captures");
    let _ = fs::create_dir_all(&dir);
    dir
}

fn timestamp_slug() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    format!("{secs}")
}

fn now_unix_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

fn crc32(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            let mask = (crc & 1).wrapping_neg();
            crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
        }
    }
    !crc
}

fn write_png_chunk(out: &mut Vec<u8>, tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let crc_start = out.len();
    out.extend_from_slice(tag);
    out.extend_from_slice(data);
    let sum = crc32(&out[crc_start..]);
    out.extend_from_slice(&sum.to_be_bytes());
}

/// Pure-Rust PNG encoder converting top-down 32-bit BGRA pixels into a valid RGBA PNG buffer.
pub fn encode_bgra_to_png(width: u32, height: u32, bgra: &[u8]) -> Vec<u8> {
    let w = width as usize;
    let h = height as usize;
    let stride = w * 4;
    let mut raw = Vec::with_capacity((stride + 1) * h);
    for y in 0..h {
        raw.push(0); // filter type: None
        let row = &bgra[y * stride..(y + 1) * stride];
        for px in row.as_chunks::<4>().0 {
            raw.push(px[2]); // R
            raw.push(px[1]); // G
            raw.push(px[0]); // B
            raw.push(255); // A
        }
    }
    let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
    let _ = encoder.write_all(&raw);
    let idat = encoder.finish().unwrap_or_default();

    let mut png = Vec::with_capacity(idat.len() + 64);
    png.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&width.to_be_bytes());
    ihdr.extend_from_slice(&height.to_be_bytes());
    ihdr.push(8); // bit depth
    ihdr.push(6); // RGBA
    ihdr.push(0); // compression
    ihdr.push(0); // filter
    ihdr.push(0); // interlace
    write_png_chunk(&mut png, b"IHDR", &ihdr);
    write_png_chunk(&mut png, b"IDAT", &idat);
    write_png_chunk(&mut png, b"IEND", &[]);
    png
}

/// Captures a screen rectangle into top-down 32-bit BGRA pixels.
pub fn capture_rect_bgra(rc: RECT) -> Result<(u32, u32, Vec<u8>), String> {
    let w = rc.right - rc.left;
    let h = rc.bottom - rc.top;
    if w <= 0 || h <= 0 {
        return Err("Vùng chụp màn hình không hợp lệ.".into());
    }
    let hdc_screen = unsafe { GetDC(None) };
    if hdc_screen.0.is_null() {
        return Err("Không lấy được ngữ cảnh màn hình.".into());
    }
    let hdc_mem = unsafe { CreateCompatibleDC(hdc_screen) };
    let hbmp = unsafe { CreateCompatibleBitmap(hdc_screen, w, h) };
    if hdc_mem.0.is_null() || hbmp.0.is_null() {
        unsafe {
            if !hbmp.0.is_null() {
                let _ = DeleteObject(hbmp);
            }
            if !hdc_mem.0.is_null() {
                let _ = DeleteDC(hdc_mem);
            }
            let _ = ReleaseDC(None, hdc_screen);
        }
        return Err("Không tạo được bộ nhớ ảnh màn hình.".into());
    }
    let old = unsafe { SelectObject(hdc_mem, hbmp) };
    let blt_ok =
        unsafe { BitBlt(hdc_mem, 0, 0, w, h, hdc_screen, rc.left, rc.top, SRCCOPY) }.is_ok();
    unsafe {
        SelectObject(hdc_mem, old);
    }
    let mut bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h, // top-down
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
    let lines = if blt_ok {
        unsafe {
            GetDIBits(
                hdc_mem,
                hbmp,
                0,
                h as u32,
                Some(pixels.as_mut_ptr().cast()),
                &mut bmi,
                DIB_RGB_COLORS,
            )
        }
    } else {
        0
    };
    unsafe {
        let _ = DeleteObject(hbmp);
        let _ = DeleteDC(hdc_mem);
        let _ = ReleaseDC(None, hdc_screen);
    }
    if !blt_ok || lines == 0 {
        return Err("Không đọc được điểm ảnh vùng chụp.".into());
    }
    Ok((w as u32, h as u32, pixels))
}

fn finish_screenshot(shared: &Arc<SharedApp>, rc: RECT) {
    let Ok((w, h, bgra)) = capture_rect_bgra(rc) else {
        return;
    };
    let png = encode_bgra_to_png(w, h, &bgra);
    let auto_copy = shared.capture_auto_copy.load(Ordering::Acquire);
    let mut auto_copied = false;
    if auto_copy {
        shared
            .clipboard_ignore_until_ms
            .store(now_unix_ms() + 1200, Ordering::Release);
        if clipboard::write_image_bgra_and_png(w, h, &bgra, &png).is_ok() {
            auto_copied = true;
        }
    }
    if shared.clipboard_history_enabled.load(Ordering::Acquire)
        && let Ok(mut store) = shared.clipboard_store.lock()
        && store
            .record_image_png(&png, w, h, "zgo.exe", now_unix_ms())
            .is_some()
    {
        let _ = store.save();
    }
    let data_url = format!("data:image/png;base64,{}", BASE64.encode(&png));
    shared.send_webview_event(WebviewEvent::CaptureImageReady {
        data_url,
        width: w,
        height: h,
        auto_copied,
    });
}

/// Opens the fullscreen region selector off the UI thread and captures the chosen area.
pub fn spawn_capture_region(shared: Arc<SharedApp>) {
    let _ = thread::Builder::new()
        .name("zgo-cap-region".to_string())
        .spawn(move || {
            thread::sleep(Duration::from_millis(120));
            if let Some(rc) = ocr::select_screen_region() {
                finish_screenshot(&shared, rc);
            }
        });
}

/// Captures the primary screen (or full virtual desktop) immediately off the UI thread.
pub fn spawn_capture_fullscreen(shared: Arc<SharedApp>) {
    let _ = thread::Builder::new()
        .name("zgo-cap-full".to_string())
        .spawn(move || {
            thread::sleep(Duration::from_millis(180));
            let vx = unsafe { GetSystemMetrics(SM_XVIRTUALSCREEN) };
            let vy = unsafe { GetSystemMetrics(SM_YVIRTUALSCREEN) };
            let vw = unsafe { GetSystemMetrics(SM_CXVIRTUALSCREEN) }.max(1);
            let vh = unsafe { GetSystemMetrics(SM_CYVIRTUALSCREEN) }.max(1);
            let rc = if vw > 0 && vh > 0 {
                RECT {
                    left: vx,
                    top: vy,
                    right: vx + vw,
                    bottom: vy + vh,
                }
            } else {
                RECT {
                    left: 0,
                    top: 0,
                    right: unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(1),
                    bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(1),
                }
            };
            finish_screenshot(&shared, rc);
        });
}

/// Decodes a base64 PNG buffer and writes both `CF_DIB` and `"PNG"` to the Windows clipboard.
pub fn copy_png_base64_to_clipboard(shared: &SharedApp, b64: &str) -> Result<(), String> {
    let png = BASE64
        .decode(b64.trim())
        .map_err(|e| format!("Dữ liệu PNG không hợp lệ: {e}"))?;
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let res = (|| -> Result<(u32, u32, Vec<u8>), String> {
        let stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
        let writer = DataWriter::CreateDataWriter(&stream).map_err(|e| e.to_string())?;
        writer.WriteBytes(&png).map_err(|e| e.to_string())?;
        writer
            .StoreAsync()
            .and_then(|o| o.get())
            .map_err(|e| e.to_string())?;
        writer
            .FlushAsync()
            .and_then(|o| o.get())
            .map_err(|e| e.to_string())?;
        let _ = writer.DetachStream();
        stream.Seek(0).map_err(|e| e.to_string())?;

        let decoder = BitmapDecoder::CreateAsync(&stream)
            .and_then(|o| o.get())
            .map_err(|e| e.to_string())?;
        let raw = decoder
            .GetSoftwareBitmapAsync()
            .and_then(|o| o.get())
            .map_err(|e| e.to_string())?;
        let bgra_bmp = if raw.BitmapPixelFormat().ok() == Some(BitmapPixelFormat::Bgra8) {
            raw
        } else {
            SoftwareBitmap::Convert(&raw, BitmapPixelFormat::Bgra8).map_err(|e| e.to_string())?
        };
        let w = bgra_bmp.PixelWidth().map_err(|e| e.to_string())? as u32;
        let h = bgra_bmp.PixelHeight().map_err(|e| e.to_string())? as u32;
        let buf =
            windows::Storage::Streams::Buffer::Create(w * h * 4).map_err(|e| e.to_string())?;
        bgra_bmp.CopyToBuffer(&buf).map_err(|e| e.to_string())?;
        let reader = DataReader::FromBuffer(&buf).map_err(|e| e.to_string())?;
        let mut pixels = vec![0u8; (w as usize) * (h as usize) * 4];
        reader.ReadBytes(&mut pixels).map_err(|e| e.to_string())?;
        Ok((w, h, pixels))
    })();
    if com_ok {
        unsafe {
            CoUninitialize();
        }
    }
    let (w, h, bgra) = res?;
    shared
        .clipboard_ignore_until_ms
        .store(now_unix_ms() + 1200, Ordering::Release);
    clipboard::write_image_bgra_and_png(w, h, &bgra, &png)
}

/// Safely saves a base64-encoded image inside `%USERPROFILE%\Pictures\zGo Captures`.
pub fn save_capture_file(
    data_base64: &str,
    filename: &str,
    format: &str,
) -> Result<String, String> {
    let bytes = BASE64
        .decode(data_base64.trim())
        .map_err(|e| format!("Dữ liệu ảnh không hợp lệ: {e}"))?;
    let ext = match format.trim().to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "jpg",
        "webp" => "webp",
        _ => "png",
    };
    let clean_stem: String = filename
        .trim()
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("zgo-capture")
        .chars()
        .filter(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | ' '))
        .take(64)
        .collect();
    let stem = if clean_stem.trim().is_empty() {
        format!("zgo-capture-{}", timestamp_slug())
    } else {
        clean_stem.trim().to_string()
    };
    let dir = captures_dir();
    let mut target = dir.join(format!("{stem}.{ext}"));
    if target.exists() {
        target = dir.join(format!("{stem}-{}.{ext}", timestamp_slug()));
    }
    fs::write(&target, bytes).map_err(|e| format!("Không lưu được tệp: {e}"))?;
    Ok(target.to_string_lossy().into_owned())
}

/// Runs native offline WinRT OCR on arbitrary PNG/image bytes.
pub fn ocr_image_bytes(image_bytes: &[u8], lang_code: &str) -> Result<String, String> {
    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let result = (|| -> Result<String, String> {
        let engine = zgo_translate::language::os_bcp47_tag(lang_code)
            .and_then(|tag| Language::CreateLanguage(&HSTRING::from(tag)).ok())
            .and_then(|lang| OcrEngine::TryCreateFromLanguage(&lang).ok())
            .or_else(|| OcrEngine::TryCreateFromUserProfileLanguages().ok())
            .ok_or_else(|| "Không tìm thấy gói OCR phù hợp trên Windows.".to_string())?;
        let stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
        let writer = DataWriter::CreateDataWriter(&stream).map_err(|e| e.to_string())?;
        writer.WriteBytes(image_bytes).map_err(|e| e.to_string())?;
        writer
            .StoreAsync()
            .and_then(|o| o.get())
            .map_err(|e| e.to_string())?;
        writer
            .FlushAsync()
            .and_then(|o| o.get())
            .map_err(|e| e.to_string())?;
        let _ = writer.DetachStream();
        stream.Seek(0).map_err(|e| e.to_string())?;
        let decoder = BitmapDecoder::CreateAsync(&stream)
            .and_then(|o| o.get())
            .map_err(|e| e.to_string())?;
        let raw = decoder
            .GetSoftwareBitmapAsync()
            .and_then(|o| o.get())
            .map_err(|e| e.to_string())?;
        let bmp = if raw.BitmapPixelFormat().ok() == Some(BitmapPixelFormat::Bgra8) {
            raw
        } else {
            SoftwareBitmap::Convert(&raw, BitmapPixelFormat::Bgra8).map_err(|e| e.to_string())?
        };
        let ocr_res = engine
            .RecognizeAsync(&bmp)
            .and_then(|o| o.get())
            .map_err(|e| e.to_string())?;
        let lines = ocr_res.Lines().map_err(|e| e.to_string())?;
        let mut out = Vec::new();
        for i in 0..lines.Size().unwrap_or(0) {
            if let Ok(line) = lines.GetAt(i)
                && let Ok(txt) = line.Text()
            {
                let s = txt.to_string();
                if !s.trim().is_empty() {
                    out.push(s);
                }
            }
        }
        let joined = out.join("\n");
        if joined.trim().is_empty() {
            return Err("Không nhận diện được chữ nào trong ảnh.".into());
        }
        Ok(joined)
    })();
    if com_ok {
        unsafe {
            CoUninitialize();
        }
    }
    result
}

// ---- Screen Recording (`ffmpeg` primary, pure-Rust MJPEG AVI fallback) ----

enum ActiveRecorder {
    Ffmpeg {
        child: Child,
        path: PathBuf,
    },
    Avi {
        stop: Arc<AtomicBool>,
        join: Option<thread::JoinHandle<()>>,
        path: PathBuf,
    },
}

fn recorder_slot() -> &'static Mutex<Option<ActiveRecorder>> {
    static SLOT: OnceLock<Mutex<Option<ActiveRecorder>>> = OnceLock::new();
    SLOT.get_or_init(|| Mutex::new(None))
}

pub fn is_recording() -> bool {
    recorder_slot().lock().map(|g| g.is_some()).unwrap_or(false)
}

fn find_ffmpeg() -> bool {
    Command::new("ffmpeg")
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn encode_bgra_to_jpeg(w: u32, h: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let stream = InMemoryRandomAccessStream::new().map_err(|e| e.to_string())?;
    let encoder = BitmapEncoder::CreateAsync(
        BitmapEncoder::JpegEncoderId().map_err(|e| e.to_string())?,
        &stream,
    )
    .and_then(|o| o.get())
    .map_err(|e| e.to_string())?;
    encoder
        .SetPixelData(
            BitmapPixelFormat::Bgra8,
            windows::Graphics::Imaging::BitmapAlphaMode::Ignore,
            w,
            h,
            96.0,
            96.0,
            bgra,
        )
        .map_err(|e| e.to_string())?;
    encoder
        .FlushAsync()
        .and_then(|o| o.get())
        .map_err(|e| e.to_string())?;
    let size = stream.Size().map_err(|e| e.to_string())? as usize;
    stream.Seek(0).map_err(|e| e.to_string())?;
    let reader = DataReader::CreateDataReader(&stream).map_err(|e| e.to_string())?;
    reader
        .LoadAsync(size as u32)
        .and_then(|o| o.get())
        .map_err(|e| e.to_string())?;
    let mut jpeg = vec![0u8; size];
    reader.ReadBytes(&mut jpeg).map_err(|e| e.to_string())?;
    Ok(jpeg)
}

fn write_mjpeg_avi(
    path: &Path,
    w: u32,
    h: u32,
    fps: u32,
    frames: &[Vec<u8>],
) -> Result<(), String> {
    let mut f = fs::File::create(path).map_err(|e| e.to_string())?;
    let total_frames = frames.len() as u32;
    let usec_per_frame = 1_000_000u32 / fps.max(1);
    let max_frame_len = frames.iter().map(|v| v.len()).max().unwrap_or(0) as u32;

    let mut hdrl = Vec::new();
    hdrl.extend_from_slice(b"hdrl");
    // avih chunk (56 bytes)
    hdrl.extend_from_slice(b"avih");
    hdrl.extend_from_slice(&56u32.to_le_bytes());
    hdrl.extend_from_slice(&usec_per_frame.to_le_bytes());
    hdrl.extend_from_slice(&(max_frame_len * fps).to_le_bytes());
    hdrl.extend_from_slice(&0u32.to_le_bytes());
    hdrl.extend_from_slice(&0x10u32.to_le_bytes()); // AVIF_HASINDEX
    hdrl.extend_from_slice(&total_frames.to_le_bytes());
    hdrl.extend_from_slice(&0u32.to_le_bytes());
    hdrl.extend_from_slice(&1u32.to_le_bytes()); // streams
    hdrl.extend_from_slice(&max_frame_len.to_le_bytes());
    hdrl.extend_from_slice(&w.to_le_bytes());
    hdrl.extend_from_slice(&h.to_le_bytes());
    hdrl.extend_from_slice(&[0u8; 16]);

    // strl LIST
    let mut strl = Vec::new();
    strl.extend_from_slice(b"strl");
    // strh (56 bytes)
    strl.extend_from_slice(b"strh");
    strl.extend_from_slice(&56u32.to_le_bytes());
    strl.extend_from_slice(b"vids");
    strl.extend_from_slice(b"MJPG");
    strl.extend_from_slice(&[0u8; 12]);
    strl.extend_from_slice(&1u32.to_le_bytes()); // scale
    strl.extend_from_slice(&fps.max(1).to_le_bytes()); // rate
    strl.extend_from_slice(&0u32.to_le_bytes());
    strl.extend_from_slice(&total_frames.to_le_bytes());
    strl.extend_from_slice(&max_frame_len.to_le_bytes());
    strl.extend_from_slice(&0xFFFF_FFFFu32.to_le_bytes());
    strl.extend_from_slice(&0u32.to_le_bytes());
    strl.extend_from_slice(&0u16.to_le_bytes()); // left
    strl.extend_from_slice(&0u16.to_le_bytes()); // top
    strl.extend_from_slice(&(w as u16).to_le_bytes());
    strl.extend_from_slice(&(h as u16).to_le_bytes());
    // strf BITMAPINFOHEADER (40 bytes)
    strl.extend_from_slice(b"strf");
    strl.extend_from_slice(&40u32.to_le_bytes());
    strl.extend_from_slice(&40u32.to_le_bytes());
    strl.extend_from_slice(&(w as i32).to_le_bytes());
    strl.extend_from_slice(&(h as i32).to_le_bytes());
    strl.extend_from_slice(&1u16.to_le_bytes()); // planes
    strl.extend_from_slice(&24u16.to_le_bytes()); // bpp
    strl.extend_from_slice(b"MJPG");
    strl.extend_from_slice(&(w * h * 3).to_le_bytes());
    strl.extend_from_slice(&[0u8; 16]);

    hdrl.extend_from_slice(b"LIST");
    hdrl.extend_from_slice(&(strl.len() as u32).to_le_bytes());
    hdrl.extend_from_slice(&strl);

    let mut movi_len = 4u32;
    for fr in frames {
        let padded = (fr.len() as u32 + 1) & !1;
        movi_len += 8 + padded;
    }
    let idx1_len = total_frames * 16;
    let riff_len = 4 + (8 + hdrl.len() as u32) + (8 + movi_len) + (8 + idx1_len);

    f.write_all(b"RIFF").map_err(|e| e.to_string())?;
    f.write_all(&riff_len.to_le_bytes())
        .map_err(|e| e.to_string())?;
    f.write_all(b"AVI ").map_err(|e| e.to_string())?;
    f.write_all(b"LIST").map_err(|e| e.to_string())?;
    f.write_all(&(hdrl.len() as u32).to_le_bytes())
        .map_err(|e| e.to_string())?;
    f.write_all(&hdrl).map_err(|e| e.to_string())?;
    f.write_all(b"LIST").map_err(|e| e.to_string())?;
    f.write_all(&movi_len.to_le_bytes())
        .map_err(|e| e.to_string())?;
    f.write_all(b"movi").map_err(|e| e.to_string())?;

    let mut idx = Vec::with_capacity(idx1_len as usize);
    let mut offset = 4u32;
    for fr in frames {
        let len = fr.len() as u32;
        f.write_all(b"00dc").map_err(|e| e.to_string())?;
        f.write_all(&len.to_le_bytes()).map_err(|e| e.to_string())?;
        f.write_all(fr).map_err(|e| e.to_string())?;
        if len & 1 == 1 {
            f.write_all(&[0]).map_err(|e| e.to_string())?;
        }
        idx.extend_from_slice(b"00dc");
        idx.extend_from_slice(&0x10u32.to_le_bytes());
        idx.extend_from_slice(&offset.to_le_bytes());
        idx.extend_from_slice(&len.to_le_bytes());
        offset += 8 + ((len + 1) & !1);
    }
    f.write_all(b"idx1").map_err(|e| e.to_string())?;
    f.write_all(&idx1_len.to_le_bytes())
        .map_err(|e| e.to_string())?;
    f.write_all(&idx).map_err(|e| e.to_string())?;
    Ok(())
}

pub fn start_recording(shared: Arc<SharedApp>, region: bool, _mic: bool) {
    if is_recording() {
        return;
    }
    let _ = thread::Builder::new()
        .name("zgo-rec-start".to_string())
        .spawn(move || {
            let rc = if region {
                match ocr::select_screen_region() {
                    Some(r) => r,
                    None => {
                        let msg = serde_json::json!({
                            "type": "recording_state",
                            "data": { "recording": false }
                        });
                        shared.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
                        return;
                    }
                }
            } else {
                RECT {
                    left: 0,
                    top: 0,
                    right: unsafe { GetSystemMetrics(SM_CXSCREEN) }.max(2),
                    bottom: unsafe { GetSystemMetrics(SM_CYSCREEN) }.max(2),
                }
            };
            let w = ((rc.right - rc.left) & !1).max(2) as u32;
            let h = ((rc.bottom - rc.top) & !1).max(2) as u32;

            if find_ffmpeg() {
                let out_path = captures_dir().join(format!("zgo-rec-{}.mp4", timestamp_slug()));
                let mut cmd = Command::new("ffmpeg");
                cmd.args([
                    "-y",
                    "-f",
                    "gdigrab",
                    "-framerate",
                    "24",
                    "-offset_x",
                    &rc.left.to_string(),
                    "-offset_y",
                    &rc.top.to_string(),
                    "-video_size",
                    &format!("{w}x{h}"),
                    "-i",
                    "desktop",
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-pix_fmt",
                    "yuv420p",
                ])
                .arg(&out_path)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
                if let Ok(child) = cmd.spawn()
                    && let Ok(mut slot) = recorder_slot().lock()
                {
                    *slot = Some(ActiveRecorder::Ffmpeg {
                        child,
                        path: out_path,
                    });
                    diag::log("screen recording started (ffmpeg)");
                    return;
                }
            }

            // Built-in zero-dependency fallback: MJPEG `.avi` at 12 FPS (capped to ~90s RAM safety).
            let out_path = captures_dir().join(format!("zgo-rec-{}.avi", timestamp_slug()));
            let stop = Arc::new(AtomicBool::new(false));
            let stop_c = Arc::clone(&stop);
            let path_c = out_path.clone();
            let join = thread::Builder::new()
                .name("zgo-rec-avi".to_string())
                .spawn(move || {
                    let com_ok = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
                    let fps = 10u32;
                    let interval = Duration::from_millis(100);
                    let mut frames: Vec<Vec<u8>> = Vec::new();
                    let rec_rc = RECT {
                        left: rc.left,
                        top: rc.top,
                        right: rc.left + w as i32,
                        bottom: rc.top + h as i32,
                    };
                    while !stop_c.load(Ordering::Acquire) && frames.len() < 900 {
                        let t0 = Instant::now();
                        if let Ok((_, _, bgra)) = capture_rect_bgra(rec_rc)
                            && let Ok(jpg) = encode_bgra_to_jpeg(w, h, &bgra)
                        {
                            frames.push(jpg);
                        }
                        if let Some(rem) = interval.checked_sub(t0.elapsed()) {
                            thread::sleep(rem);
                        }
                    }
                    if !frames.is_empty() {
                        let _ = write_mjpeg_avi(&path_c, w, h, fps, &frames);
                    }
                    if com_ok {
                        unsafe {
                            CoUninitialize();
                        }
                    }
                })
                .ok();
            if let Ok(mut slot) = recorder_slot().lock() {
                *slot = Some(ActiveRecorder::Avi {
                    stop,
                    join,
                    path: out_path,
                });
            }
            diag::log("screen recording started (built-in MJPEG AVI)");
        });
}

pub fn stop_recording(shared: Arc<SharedApp>) {
    let taken = recorder_slot().lock().ok().and_then(|mut g| g.take());
    let Some(rec) = taken else {
        return;
    };
    let _ = thread::Builder::new()
        .name("zgo-rec-stop".to_string())
        .spawn(move || {
            let saved_path = match rec {
                ActiveRecorder::Ffmpeg { mut child, path } => {
                    if let Some(mut stdin) = child.stdin.take() {
                        let _ = stdin.write_all(b"q\n");
                        let _ = stdin.flush();
                    }
                    for _ in 0..40 {
                        if child.try_wait().ok().flatten().is_some() {
                            break;
                        }
                        thread::sleep(Duration::from_millis(100));
                    }
                    let _ = child.kill();
                    let _ = child.wait();
                    path
                }
                ActiveRecorder::Avi { stop, join, path } => {
                    stop.store(true, Ordering::Release);
                    if let Some(h) = join {
                        let _ = h.join();
                    }
                    path
                }
            };
            let ok = saved_path.exists();
            let msg = if ok {
                serde_json::json!({
                    "type": "recording_state",
                    "data": { "recording": false, "path": saved_path.to_string_lossy() }
                })
            } else {
                serde_json::json!({
                    "type": "recording_state",
                    "data": { "recording": false, "error": "Không lưu được tệp video màn hình." }
                })
            };
            shared.send_webview_event(WebviewEvent::PushJson(msg.to_string()));
        });
}
