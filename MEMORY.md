# zGo — Project Memory & Engineering Log

---

## 1. Bối cảnh & Phiên bản hiện tại (`v0.0.1`)

- **Phiên bản phát triển sản phẩm:** `v0.0.1` (`Cargo.toml`, `platforms/macos/Info.plist`, `crates/zgo-ui`, `crates/zgo-windows/build.rs`, `.github/workflows/release.yml`).
- **Nhánh lưu trữ v0.1 cũ:** `archive/v0.1-tsf` (kiến trúc COM TSF DLL cũ bị lỗi treo/sập).
- **Kênh Git:** `https://github.com/magicxlll/zGo.git` (`main`).
- **Chính sách thương hiệu bề mặt người dùng:** 100% UI, khay hệ thống, menu, tài liệu người dùng chỉ ghi thương hiệu `zGo` / lõi `"zGo Core"` (không nêu tên bên thứ ba, thay `"Hook"` bằng *"Bộ bắt phím"*).

---

## 2. 7 Hạng mục Nâng cấp & Debug đã hoàn tất (`v0.0.1`)

1. **Việt hóa thân thiện & Giải thích Bộ bắt phím (Hook):** Thay `"Hook"` / `"Khởi động lại Hook"` → *"Bộ bắt phím"* / *"Làm mới bộ bắt phím"*.
2. **Gỡ bỏ thông tin bên thứ ba trên UI/docs:** `status.engine = "zGo Core"`, thông báo lỗi thành *"thành phần hiển thị giao diện hệ thống"*, mô tả ứng dụng chung chung. Unit tests `zgo-ui` tự động chặn tái xuất hiện chuỗi cấm.
3. **Hai tầng giao diện Dark / Light ngoại tuyến:**
   - **Thiết lập Tinh gọn (`crates/zgo-ui/assets/compact.html`, `380×500`):** Mở khi nhấn đúp / click trái icon zGo, không cuộn, có chấm báo OTA, chuyển V/E, kiểu gõ nhanh, 4 công tắc thiết yếu, tiện ích nhanh và nút *"Thiết lập chuyên sâu →"*.
   - **Thiết lập Chuyên sâu (`crates/zgo-ui/assets/index.html`, `860×600`):** Thanh cuộn mảnh `6px` **tự ẩn tinh tế** (`bindAutoHideScrollbar` / `.is-scrolling` + `scrollbar-color`), 5 trang (**Gõ chữ**, **Thông minh**, **Gõ tắt**, **Code & Ứng dụng**, **Cập nhật & Kiểm tra**) kèm Live Typing Sandbox có Ghost Inline + Smart Enter + Backspace gia tốc.
4. **Tối ưu gõ tiếng Việt trên Terminal, IDE, CLI (`AppProfile::CodeTerminal`):**
   - **Code Token Guard** bỏ qua ghép dấu cho token bắt đầu `/ \ - . @ $ # : ~ `` ` ``` hoặc chứa `_`, `::`, `->`, `=>`, `://`, `camelCase`.
   - Chặn bung Macro khi nhấn `Enter` trong Terminal.
   - **Paced PTY Injection** (`terminal_pace_ms`, mặc định `2ms`, chỉnh `0–15ms`): luôn dùng `VK_BACK` (không gửi `Shift+Left`), tách 2 đợt xóa/chèn trên luồng `sender`.
5. **Trợ lý gõ thông minh cục bộ (học thiết kế từ trình soạn prompt nội bộ):**
   - **Ghost Inline + `HabitStore` (`lexicon.rs`):** Từ điển tiếng Anh nhúng (88k từ, binary search **`127–335 ns/lookup`**) + từ/cụm tiếng Việt/công nghệ + tự học `words`/`bigrams`/`phrases` (`habits.json`, lọc secret patterns `sk-`, `ghp_`, JWT, email, hex ≥ 32). Cửa sổ nổi không cướp focus trên cả Windows (`ghost_overlay.rs`) và macOS (`GhostOverlayController.swift`), nhận bằng `Tab`.
   - **Enter xuống dòng thông minh (`smart.rs`):** Tự tiếp nối task (`- [ ]`), bullet (`-`/`*`/`+`/`•`), numbering (`1.` → `2.`), thụt lề; tự giảm cấp / xóa marker khi dòng rỗng.
   - **Backspace gia tốc (`smart.rs`):** Xóa gọn marker bullet rỗng; leo thang theo tốc độ chỉnh 1–5 (Chậm → Siêu nhanh): từng ký tự → nguyên từ → ranh giới mệnh đề → đầu câu/dòng.
6. **Sửa tận gốc lỗi gõ & bỏ dấu nhanh bị dư ký tự:**
   - **FIFO Pipeline (`pending_jobs: AtomicUsize`):** Khi còn `SendJob` đang chạy, mọi phím tiếp theo (kể cả `PassThrough`) đều xếp nối đuôi vào chung FIFO thay vì thả vượt mặt.
   - **Bảng bit 256-bit `CONSUMED_VKS`:** Đảm bảo `KEYUP` của phím đã tiêu thụ cũng bị tiêu thụ sạch.
   - **Tách `session_lock` & Atomic fast path:** `excluded`/`profile`/`pace_ms`/`ghost` đọc lock-free, loại bỏ bỏ sót `try_lock`.
   - Stress test 500 từ liên hoàn kèm sửa dấu dồn dập & `Backspace`: **500/500 PASS (0 dư ký tự)**.
7. **Đánh mã `v0.0.1` & Cập nhật OTA ($0 GitHub Releases + SHA-256):**
   - `crates/zgo-core/src/updater.rs` (SemVer, GitHub Releases JSON parser, URL allowlist HTTPS, constant-time SHA-256 verify bằng `sha2`).
   - Windows: WinHTTP native (`crates/zgo-windows/src/updater.rs`), backup `.bak` + script PowerShell ẩn hoán đổi & tự relaunch.
   - macOS: `URLSession` (`platforms/macos/Sources/Updater.swift`), `ditto -xk` thay `zGo.app` + tự relaunch.

---

## 3. Kết quả Kiểm chứng Mới nhất (`2026-12-25`)

- `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 warnings)**
- `cargo test --workspace`: **29/29 PASS** (`zgo-core` 18, `zgo-ffi` 6, `zgo-ui` 5)
- Corpus `telex_test_suite.csv` (8.046 ca): **7.961/8.046 (98.9%) @ `4.85 µs/key`**
- Lexicon binary search: **`127–335 ns/lookup`**
- `cc -std=c99 -fsyntax-only -Wall -Wextra -Werror crates/zgo-ffi/include/zgo_ffi.h`: **PASS**
- Windows PE (`zgo-x64.exe` ~5.0 MB, `zgo-arm64.exe` ~4.6 MB): `Subsystem = 2 (WINDOWS_GUI)`, **0** `vcruntime140.dll`, chỉ thêm `winhttp.dll` hệ thống (`ev_9c0b5dc7...`).
- macOS (`dist/macos/zGo.app`): `Mach-O 64-bit arm64`, `CFBundleShortVersionString = 0.0.1`, `codesign --verify` valid.
- Visual QA (Chrome DevTools MCP): **`compact.html` 29.0/30**, **`index.html` 29.5/30**, **0** CRITICAL, **0** MAJOR, **0** lỗi console, **0** rò rỉ tên bên thứ ba, auto-hide scrollbar & Ghost/SmartEnter/AccelBackspace PASS; đã đánh bóng thêm 4 mục MINOR cuối.

---

## 4. Sửa lỗi Khởi chạy & Kẹt phiên bản cũ trên Windows (`2026-12-25`)

- **Nguyên nhân gốc:**
  1. `2a740e3` và `1b093b4` dùng chung mutex `Local\zGo_v2_SingleInstance` và class `zGo_v2_TrayHost`; khi bản cũ còn chạy nền/bị kẹt, mở bất kỳ `.exe` mới hoặc tải lại đều gặp `ERROR_ALREADY_EXISTS`, gửi `WM_APP_OPEN_SETTINGS` mù (không có `AllowSetForegroundWindow` / `ChangeWindowMessageFilterEx`) rồi tự thoát.
  2. Lần mở đầu tiên không tự bật cửa sổ nào (`tray::run` chỉ tạo icon khay ẩn trong chevron `^` của Windows 11).
  3. `webview.rs` thiếu RAII `Drop` guard / `catch_unwind` (có thể kẹt `settings_open = true`), chưa tắt `with_drag_and_drop`, chưa căn giữa/foreground và chưa fallback khi `UiCache` bị khóa tạm thời.
  4. Không có log chẩn đoán/dialog khi lỗi khởi chạy dưới `windows_subsystem = "windows"`.
- **Khắc phục (`crates/zgo-windows/src/{diag,main,state,tray,webview,autostart}.rs`):**
  - Thêm `diag.rs` ghi nhật ký an toàn (không lưu phím gõ/clipboard) tại `%LOCALAPPDATA%\zGo\zgo.log` + panic hook + `MessageBoxW`.
  - Cơ chế ping/takeover thông minh (`WM_APP_PING` → `ZGO_PING_ACK`): đóng mutex handle trùng trước khi dừng tiến trình cũ; tự gửi `WM_APP_QUIT` hoặc `TerminateProcess` nếu là bản cũ/treo/khác file, quét zombie bằng `CreateToolhelp32Snapshot`, retry 20×100ms.
  - Nhấn đúp `.exe` mặc định mở ngay bảng **Thiết lập nhanh** (`380×500`) ở giữa màn hình; `autostart.rs` gắn `--background` để khởi động cùng Windows chạy nền khay hệ thống.
  - Gia cố `webview.rs`: `SettingsGuard`, `ComGuard` STA, `with_drag_and_drop(false)`, `with_background_color`, fallback `UiCache-<pid>`, `ShowWindow` + `BringWindowToTop` + `SetForegroundWindow`.
  - Kiểm chứng: `cargo fmt --check`, `clippy -- -D warnings`, `cargo test --workspace`, `cargo xwin clippy` x64+arm64, `./scripts/build-windows.sh` (`zgo-x64.exe` 5.0M, `zgo-arm64.exe` 4.6M), PE audit PASS (`Subsystem=2`, 0 `vcruntime140.dll`, đủ 4 import mới).

---

## 5. Tích hợp Dịch thuật, OCR, TTS & Cửa sổ nổi (`HIllya51/LunaTranslator` -> `crates/zgo-translate`, `2026-12-25`)

- **Phân tích REA + `rust-anything`:** Lưu báo cáo tại `report_3_lunatranslator_rea_and_rust_anything.md` (67.089 LOC Python / 236 tệp, 16 units, Wave 0 `language.py` readiness 84, Wave 2 cụm vòng 60.430 LOC). Giữ toàn bộ logic cốt lõi, loại bỏ Python/PyQt/`LunaHook`/ONNX ~500 MB.
- **Lõi thuần Rust `crates/zgo-translate` (0 `tokio`/`reqwest` bloat, chỉ phụ thuộc `serde`, `serde_json`, `thiserror`, `sha2`):**
  - 24 ngôn ngữ & mapping mã vùng (`language.rs`), tiền xử lý khử nhiễu OCR/thẻ rác giữ nguyên biểu thức `x < 10 and y > 2` (`preprocess.rs`), thuật ngữ cố định `ZX..Z` & sửa lỗi sau dịch (`glossary.rs`), HMAC-SHA256/Base64/URL/GMT date (`crypto.rs`).
  - 6 máy chủ dịch: 3 miễn phí (`FreeGoogleGtx`, `FreeMicrosoft` ký HMAC, `FreeGoogleWeb`) + 3 tùy chọn AI/Local (`AiOpenAiCompat`, `AiGemini`, `AiClaude`, tự lọc `<think>...</think>`, cho phép `http://` chỉ với loopback).
  - `TranslateEngine`: LRU cache 512 mục, ngữ cảnh trượt 0–6, lịch sử 100 mục, fallback chain, API 2 pha `prepare_plan` / `commit_response` cho FFI.
- **FFI (`crates/zgo-ffi`):** Thêm `ZgoTranslator` + 8 hàm C ABI (`zgo_translator_*`, `zgo_languages_json`) bọc `catch_unwind`; `cc -std=c99 -fsyntax-only -Wall -Wextra -Werror` PASS.
- **Giao diện kép (`crates/zgo-ui`):**
  - `compact.html`: Thêm *Tự dịch Clipboard*, nút nhanh **Dịch OCR** / **Dịch Clipboard**; tinh chỉnh khoảng cách để giữ nguyên **`380×500` không cuộn dọc** (`shellScrollH=498/498`, `footerBottom=490`).
  - `index.html`: Thêm tab thứ 6 **"Dịch thuật"** theo đúng tokens *Warm Paper & Matte Ink*, 0 tên bên thứ ba, 0 emoji, 0 lỗi console, 0 tràn ngang (`646/646`).
  - Thêm `"lunatranslator"` vào danh sách cấm trong test `zgo-ui`.
- **Windows (`crates/zgo-windows`):** `secrets.rs` (DPAPI `secrets.bin`), `tts.rs` (SAPI `ISpVoice` STA), `ocr.rs` (overlay chọn vùng + GDI BitBlt + WinRT `OcrEngine` MTA), `translate_overlay.rs` (GDI floating overlay *Warm Paper & Matte Ink*, Chép/Đọc/Ghim/Đóng/Auto-hide), `translate_service.rs` (`WinHttpTransport` + `Ctrl+Shift+D` vùng chọn + `Ctrl+Shift+O` OCR + `WM_CLIPBOARDUPDATE`).
- **macOS (`platforms/macos`):** `TranslateOverlayController.swift` (`NSPanel`), `TranslateService.swift` (`URLSession` + `screencapture` + Apple `Vision` + `AVSpeechSynthesizer` + `NSPasteboard` monitor + `0600` `secrets.json`), phím tắt `Cmd+Shift+D` / `Cmd+Shift+O`.
- **Kiểm chứng cuối:**
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo xwin clippy` x64+arm64 `-- -D warnings`: **PASS (0 warnings)**
  - `cargo test --workspace`: **45/45 PASS** (`zgo-core` 18, `zgo-translate` 15, `zgo-ffi` 7, `zgo-ui` 5)
  - Windows PE: `zgo-x64.exe` **5.7 MB**, `zgo-arm64.exe` **5.1 MB**, `Subsystem = 2`, **0** `vcruntime140.dll`, đủ imports `CryptProtectData`/`AddClipboardFormatListener`/`WinHttpOpen`/`CreateToolhelp32Snapshot`/`ChangeWindowMessageFilterEx`.
  - macOS: `dist/macos/zGo.app` ký ad-hoc hợp lệ (`codesign --verify --deep --strict`).

---

## 6. Sửa lỗi Giật Chuột & Cửa sổ Trắng Rồi Thoát trên Windows (`2026-12-25`)

- **Nguyên nhân gốc:**
  1. **Giật chuột khi khởi động:** `hook.rs` cài đặt `WH_MOUSE_LL` đồng bộ, chặn mọi `WM_MOUSEMOVE` (125–1000+ Hz) khi luồng `zgo-hook` tranh chấp CPU lúc khởi động; cộng thêm `tts.rs` gọi `CoCreateInstance(&SpVoice)` sớm và `main.rs` gọi OTA check ngay tại `t=0`.
  2. **Cửa sổ trắng rồi thoát:** `webview.rs` chạy `tao::EventLoop` + `wry::WebView2` trên luồng phụ (`with_any_thread(true)`), tạo cửa sổ `with_visible(true)` không có màu nền trước khi `WebView2` sẵn sàng, chưa có bộ ghi lỗi SEH gốc (`SetUnhandledExceptionFilter`), và `compact.html`/`index.html` dùng `structuredClone` không có fallback cho WebView2 cũ (< Edge 98).
- **Khắc phục:**
  - `hook.rs`: Gỡ hoàn toàn `WH_MOUSE_LL`; nâng ưu tiên luồng bắt phím lên `THREAD_PRIORITY_ABOVE_NORMAL`; tách hàm `on_global_mouse_click`.
  - `tray.rs`: Chuyển thành `TrayHost` cùng chạy trên luồng chính; thay `WH_MOUSE_LL` bằng Raw Input bất đồng bộ chỉ lọc chuột (`RegisterRawInputDevices` + `RIDEV_INPUTSINK` + `WM_INPUT` button-down flags, gọi `DefWindowProcW` đúng chuẩn MSDN). Gỡ `PostQuitMessage(0)` khỏi `tray_wnd_proc`.
  - `webview.rs` & `main.rs`: Chuyển `tao::EventLoop` về **luồng chính** duy nhất với `OleInitialize(None)` + `DeviceEventFilter::Always`; tái sử dụng cửa sổ/WebView2 (ẩn khi đóng thay vì hủy luồng); tạo cửa sổ ẩn `with_visible(false)` + `with_background_color(bg_color)` khớp theme và chỉ hiện sau `PageLoadEvent::Finished` / IPC `ready` (có fallback timer `900ms`). Trì hoãn kiểm tra OTA tự động `6s`.
  - `tts.rs`: Lazy-init COM & `ISpVoice` khi có lệnh `TtsCmd::Speak` đầu tiên.
  - `diag.rs`: Thêm `SetUnhandledExceptionFilter` ghi mã ngoại lệ SEH/RVA vào `%LOCALAPPDATA%\zGo\zgo.log` (chỉ thông tin kỹ thuật, không lưu phím/clipboard).
  - `compact.html` & `index.html`: Thêm helper `cloneObj` (fallback `JSON.parse(JSON.stringify(...))`) và bắt `error`/`unhandledrejection` gửi `ui_error` về `zgo.log`.
- **Kiểm chứng:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo xwin clippy` x64+arm64 `-- -D warnings`, `./scripts/build-windows.sh` (`zgo-x64.exe` 5.7M, `zgo-arm64.exe` 5.1M), PE audit PASS (`Subsystem=2`, `vcrt=False`, đủ `SetUnhandledExceptionFilter`/`RegisterRawInputDevices`/`GetRawInputData`/`OleInitialize`), 0 `WH_MOUSE_LL`.
- **Bộ công cụ quét & dọn dẹp chẩn đoán Windows (`2026-12-25`):**
  - Thêm `scripts/windows/zgo-diagnose.ps1` (PowerShell 5.1+, UTF-8 BOM, CRLF) và wrapper `scripts/windows/zgo-diagnose.cmd` (ASCII, CRLF), tự động copy vào `dist/windows/` qua `scripts/build-windows.sh`.
  - Quét: môi trường OS/Admin, tiến trình `zgo*` & `msedgewebview2`, mutex `Local\zGo_v2_SingleInstance`, cửa sổ ẩn (`zGo_v2_TrayHost`, `zGoMessageWindow`, overlays), rác v0.1 TSF CLSID `{8E4A9F10-3C72-4B9E-9A51-7D2C6E8F1A01}` / Registry `Run` / `System32\zgo_tsf*.dll` / `NotifyIconSettings`, JSON & `zgo.log`, PE/MOTW `Zone.Identifier`, Defender/CodeIntegrity/AppLocker, Application Event Log 1000/1001 & CrashDumps, WebView2 Runtime, chạy thử trực tiếp bắt ExitCode (hex) + delta `zgo.log`, và tùy chọn `-Clean` (hoặc hỏi `Y/N`) để dọn rác, Unblock file và chạy thử lại. Xuất báo cáo tại `%USERPROFILE%\Desktop\zgo-diag-report.txt`.

---

## 7. Sửa lỗi Gốc Crash `user32.dll+0x246b2` (`0xC0000005` / `0xC000041D`) trên Windows 11 Build 26300 (`2026-12-25`)

- **Chẩn đoán chính xác từ minidump `zgo-x64.exe(1).6468.dmp` + disassembly:**
  - `zgo-x64.exe+0x1f8b00` (`ghost_overlay::ghost_wnd_proc`) → `0x1f9f4d` (`DrawTextW`) → `user32.dll+0x246b2` (`0xC0000005` Access Violation) → `0xC000041D` (`STATUS_FATAL_USER_CALLBACK_EXCEPTION`, mã thoát `-1073740771`), giết toàn bộ tiến trình ~100ms sau khi khởi động.
  - **Nguyên nhân:** Khi Windows gửi `WM_PAINT` đầu tiên cho cửa sổ overlay đang ẩn và chưa có chữ, `ghost_overlay::paint_overlay` (và lỗi tiềm ẩn tương tự ở `translate_overlay::draw_overlay`) truyền `Vec<u16>` rỗng vào `windows::Win32::Graphics::Gdi::DrawTextW`. Trong Rust, `.as_ptr()` của `Vec<u16>` rỗng là con trỏ treo căn chỉnh khác null (`0x2`), khiến `user32.dll!DrawTextW` đọc bộ nhớ tại `0x2` và sập ngay.
  - Các khóa Registry `HKLM\...\CTF\TIP\{8E4A9F10-...}` của v0.1 cũng đã được script Admin xác nhận & dọn sạch (trên bản 64-bit, `WOW6432Node` không còn).
- **Khắc phục:**
  - `ghost_overlay.rs` & `translate_overlay.rs`: Thêm `draw_text_safe(hdc, text, rc, format)` bỏ qua nếu chuỗi rỗng; bỏ qua vẽ trong `paint_overlay` / `draw_overlay` khi `!visible` (hoặc `text.is_empty()` ở ghost overlay); kiểm tra `text_len > 0` / `pill_len > 0` trước `GetTextExtentPoint32W`.
  - `diag.rs`: Ghi thêm `thread={thread_name}` trong `unhandled_exception_filter`.
  - `scripts/windows/zgo-diagnose.ps1`: Sửa định dạng hex cho mã thoát âm (`-1073740771` → `0xC000041D`) và chỉ gắn `[BLOCKER]` cho cảnh báo Defender liên quan `*zgo*`.
- **Kiểm chứng:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (**45/45 PASS**), `cargo xwin clippy` x64+arm64 `-- -D warnings`, `./scripts/build-windows.sh` (`zgo-x64.exe` 5.95 MB, `zgo-arm64.exe` 5.40 MB), PE audit PASS (`Subsystem=2`, `vcrt=False`, manifest hợp lệ), mọi lời gọi `DrawTextW` đều đi qua `draw_text_safe`.

---

## 8. 7 Cải tiến Gõ phím, AutoCAD, Trình duyệt, Dịch 2 khung & Ghost #456 (`2026-12-25`)

1. **Học ghi đè dấu hỏi (`her` → `hẻ`) & Bỏ dấu tự do (`qả`, `qở`):**
   - `crates/zgo-core/src/session.rs` & `config.rs`: Thêm `free_tone` (mặc định `true`), `vn_word_overrides` (tối đa 500 mục, giữ kiểu chữ HOA/thường/Title), cơ chế phát hiện `her` (bị giữ tiếng Anh) + `Backspace` xóa `r` → tự đổi sang `hẻ` và lưu vĩnh viễn; `try_free_tone_compose` hỗ trợ `qả`, `qở` (Telex & VNI) mà không đụng từ tiếng Anh (`is_known_english_word` trong `lexicon.rs`).
2. **Sửa lag/mất chữ trên trình duyệt & khung chat (`BrowserOmnibox`):**
   - Đổi `DEFAULT_SHIFT_LEFT_APPS = &[]`, thêm `DEFAULT_BROWSER_APPS`; trình duyệt/chat luôn dùng `VK_BACK` tách đợt + nhịp `pace_ms = 1ms`.
3. **Tự dán Clipboard trong AutoCAD (`AppProfile::CadClipboard`):**
   - `sender.rs`: Tự động dùng Clipboard (`Ctrl+V`) cho ký tự tiếng Việt non-ASCII trong AutoCAD (sửa triệt để lỗi dấu `?` ở *Enhanced Attribute Editor*), tự sao lưu và hoàn trả Clipboard cũ sau 180ms rảnh, đồng thời cập nhật `clipboard_ignore_until_ms` để không kích hoạt tự dịch Clipboard.
   - Đồng bộ `ZGO_PROFILE_CAD_CLIPBOARD = 3` trong `crates/zgo-ffi/include/zgo_ffi.h` và `crates/zgo-ffi/src/lib.rs`.
4. **Cầu nối AutoCAD thông minh & bảng mã (`cad_bridge.rs` + `scripts/autocad/AutoZGo.lsp`):**
   - Đọc `HKCU\Software\zGo\AutoCAD` (và tương thích sẵn `HKCU\Software\Sigma\AutoLang`/`AutoCharset`); khi chưa nạp LISP vẫn tự chuyển **Việt** khi vào hộp thoại text/attribute và **Anh** khi quay lại dòng lệnh/canvas (dựa theo chuyển trạng thái `last_in_text_editor`).
   - Hỗ trợ chuyển động bảng mã `Unicode` / `TCVN3 (ABC)` / `VNI Windows` trong `TypingSession` và tự hoàn nguyên `Unicode` khi rời AutoCAD; đóng gói sẵn `dist/windows/AutoZGo.lsp` và nút **Xuất AutoZGo.lsp**.
5. **Phím tắt dịch thuật tùy chỉnh & Giao diện Dịch 2 khung kiểu song song:**
   - `crates/zgo-translate/src/config.rs`: Thêm `hotkey_selection` (`ctrl_shift_d`), `hotkey_ocr` (`ctrl_shift_o`), `hotkey_quick_panel` (`ctrl_shift_q`) kèm kiểm tra hợp lệ và đồng bộ lock-free qua `SharedApp::sync_translate_hotkeys`.
   - `crates/zgo-ui/assets/index.html`: Nâng cấp tab Dịch thuật thành 2 khung song song tự dịch sau 650ms (cùng `Ctrl+Enter`), exposed `window.__zgoSelectTab` cho `WM_APP_OPEN_TRANSLATE`.
6. **Kiểm tra chính tả & ngữ pháp tiếng Anh ngoại tuyến (`crates/zgo-core/src/english_check.rs`):**
   - So sánh nghiên cứu `harper-core` (Apache-2.0, ~1.83 MiB, 0 runtime deps) vs mô-đun thuần Rust không thêm dependency; triển khai bộ kiểm tra nhẹ gồm ~160 lỗi đánh máy/rút gọn phổ biến, fallback edit-distance-1, `a`/`an`, hòa hợp chủ-vị, `could/should/would/must of`, lặp từ, đại từ `i`, viết hoa đầu câu; kèm `autocorrect_english_word` bảo thủ khi gõ chế độ tiếng Anh (bỏ qua Terminal & AutoCAD).
7. **Áp dụng Ghost Suggestion (Prompt #456) & `ghost_overlay.rs`:**
   - `crates/zgo-ui/assets/index.html`: Thay `.sandbox-ghost-bar` bằng `.u456` (tokens *Warm Paper & Matte Ink*, comment MIT bỏ `https://`, độ trễ dừng 420ms, blur fade 0.3s, ink-spread 0.42s, keycap `Tab` spring 0.5s, settle 460ms, `prefers-reduced-motion`, hỗ trợ `Tab`/`ArrowRight`/`Esc`).
   - `crates/zgo-windows/src/ghost_overlay.rs`: Thêm debounce timer 420ms trước khi hiện và thu gọn trực tiếp khi gõ tiếp chữ khớp.

- **Kiểm chứng:**
  - `cc -std=c99 -fsyntax-only -Wall -Wextra -Werror crates/zgo-ffi/include/zgo_ffi.h`: **PASS**
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 warnings)**
  - `cargo test --workspace`: **49/49 PASS** (`zgo-core` 22, `zgo-ffi` 7, `zgo-translate` 15, `zgo-ui` 5)
  - `cargo xwin clippy` x64 & arm64 `-- -D warnings`: **PASS (0 warnings)**
  - `./scripts/build-windows.sh` + PE audit: `zgo-x64.exe` **5.92 MB** (`Subsystem=2`, `vcruntime140=False`), `zgo-arm64.exe` **5.34 MB** (`Subsystem=2`, `vcruntime140=False`), đủ `AutoZGo.lsp` (3.9 KB), `zgo-diagnose.ps1`, `zgo-diagnose.cmd`.

---

## 9. Ghost Inline v2, `harper-core`, `zgo-search` (`anything` port) & Giao diện Canvas kép (`2026-12-25`)

1. **Ghost Inline v2 (`crates/zgo-core/src/lexicon.rs`, `crates/zgo-windows/src/ghost_overlay.rs`, `hook.rs`, `focus.rs`, `index.html`):**
   - Tăng tốc hiển thị mượt mà: `GHOST_PAUSE_MS = 65ms`, fade-in 4 bước (`TIMER_GHOST_FADE = 2`, 16ms/bước, alpha `[58, 120, 174, 212]`), font `Segoe UI Variable Text` + `CLEARTYPE_QUALITY`, màu chữ mờ dịu hơn.
   - Bổ sung `shrink_suggestion` (so khớp bỏ dấu/hoa-thường), `learn_word_pair` thời gian thực khi nhấn `Space`, học dòng hiện tại khi click chuột / đổi cửa sổ, và `predict_with_macros` (ưu tiên xem trước macro Tier-0).
2. **`harper-core 3.2` tùy chọn ngữ pháp nâng cao (`crates/zgo-core`):**
   - Thêm `harper-core = "3.2"` (`default-features = false, features = ["concurrent"]`, feature `harper` bật mặc định; có thể build bản gọn ~6 MB bằng `--no-default-features`).
   - Lazy-init trong `thread_local!` nên chế độ **Cơ bản** không tốn RAM/thời gian khởi động; chọn qua `GrammarEngineMode::Basic | Harper`.
3. **Tìm kiếm tệp & nội dung tức thì `crates/zgo-search` (port `prash-p/anything` v0.12.0 MIT):**
   - Báo cáo REA: `report_4_anything_rea_and_rust_port.md`.
   - Thuần Rust (chỉ `serde`, `serde_json`, `flate2` `rust_backend`, **0 C deps**): `FileTable`, trích xuất ZIP/DOCX/XLSX/PPTX/ODF/EPUB/PDF/RTF/HTML/text, `UsageTracker` half-life 30 ngày, gợi ý sửa lỗi gõ, quét nền trễ 3s sau khởi động. Phím tắt mặc định `Alt+Shift+Space` (tùy chỉnh trong thiết lập).
4. **Canvas Design UI độc lập (`docs/design/CANVAS_TRANSLATE_SEARCH.md`):**
   - `crates/zgo-ui/assets/translate.html` (`820×520`): Dịch song song 2 khung kiểu folio, chọn nhanh ngôn ngữ, đảo chiều, Dán/Sao chép, Tự nhận Clipboard, TTS, OCR, dịch ngược, chọn giọng văn, lịch sử và thanh kiểm tra ngữ pháp **Cơ bản / Harper**.
   - `crates/zgo-ui/assets/search.html` (`780×540`): Debounce `40ms`, lọc 11 nhóm tệp, chia đôi kết quả/xem trước 58/42, tô sáng `<mark>`, phím tắt `↑`/`↓`/`Enter`/`Ctrl+Enter`/`Esc`, **Mở tệp / Mở thư mục / Chép đường dẫn / Dịch đoạn trích**.
   - `compact.html` cập nhật hàng tiện ích 3 cột **Dịch / OCR / Tìm tệp** (vẫn giữ `380×500` không cuộn).

---

## 10. Sửa lỗi Cửa sổ zGo Trắng & AutoCAD `phan hoàng vi?t` (`2026-12-25`)

1. **Sửa lỗi cửa sổ `zGo` trắng trơn trên Windows 11 (`crates/zgo-windows/src/webview.rs`):**
   - **Nguyên nhân:** Đặt `with_visible(false)` đồng thời trên cả `tao::Window` và child `WRY_WEBVIEW` khiến Edge WebView2 trì hoãn compositor (kẹt khung trắng `#FFFFFF`) và `reveal_host` chưa gọi đồng bộ `WM_SIZE`/bounds sau `ShowWindow`, cũng như chưa retry `load_html` nếu `RevealFallback` bắn trước `PageLoaded`.
   - **Khắc phục:** Giữ `WRY_WEBVIEW` `with_visible(true)` bên trong parent HWND đang ẩn để Chromium render ngay trước khi hiện; bổ sung `sync_webview_bounds(hwnd)` (`GetClientRect` + `SendMessageW(WM_SIZE)` + `InvalidateRect` + `UpdateWindow`); theo dõi `page_loaded`/`ipc_ready`/`reload_attempted` và tự `load_html` lại 1 lần nếu fallback 900ms bắn sớm; ghi log rõ trạng thái nạp trang.
2. **Sửa lỗi `phan hoàng vi?t` trong AutoCAD Enhanced Attribute Editor (`clipboard.rs`, `tray.rs`, `sender.rs`, `focus.rs`):**
   - **Nguyên nhân:** `à` (`U+00E0`) nằm trong Windows-1252 nên sống sót, còn `ệ` (`U+1EC7`) biến thành `?` khi rơi về `KEYEVENTF_UNICODE`. Đồng thời `clipboard::open()` gọi `OpenClipboard(HWND(null))` rồi `EmptyClipboard()` — theo tài liệu MSDN có thể làm `SetClipboardData` thất bại khi owner là `NULL`, khiến `sender.rs` âm thầm fallback về `KEYEVENTF_UNICODE`.
   - **Khắc phục:** Gắn `tray_hwnd` thật làm chủ sở hữu clipboard (`clipboard::set_owner_hwnd`), tăng retry lên `10×15ms`; bổ sung hardware scan code (`MapVirtualKeyW`) cho `vk_input`; thêm `try_wm_paste_focused_edit()` dán `CF_UNICODETEXT` đồng bộ qua `SendMessageTimeoutW(WM_PASTE)` cho control Unicode `Edit`/`RichEdit20W`/`RichEdit50W` (như *Enhanced Attribute Editor*), fallback `Ctrl+V` nghỉ `28ms` cho canvas/MTEXT, kéo dài timeout hoàn trả clipboard lên `260ms`, và ghi log khi phát hiện AutoCAD/lỗi ghi clipboard.

- **Kiểm chứng mới nhất:**
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 warnings)**
  - `cargo xwin clippy` (`x86_64-pc-windows-msvc` & `aarch64-pc-windows-msvc`) `-- -D warnings`: **PASS (0 warnings)**
  - `cargo test --workspace`: **55/55 PASS** (`zgo-core` 23, `zgo-ffi` 7, `zgo-search` 4, `zgo-translate` 15, `zgo-ui` 6)
  - `./scripts/build-windows.sh` + PE audit: `zgo-x64.exe` **17.02 MB** (`17,848,832` B, `Subsystem=2`, `vcruntime140=False`), `zgo-arm64.exe` **14.87 MB** (`15,597,056` B, `Subsystem=2`, `vcruntime140=False`). (`harper-core 3.2` chiếm ~11 MB cho mô hình ngữ pháp offline; lazy-init 0ms khi dùng chế độ Cơ bản.)

---

## 11. Sửa lỗi OTA, Tăng phiên bản `v0.0.2`, Icon Cập nhật Góc phải Dưới & Kết nối `zapp-brain` (`2026-12-25`)

1. **Sửa lỗi cập nhật OTA (`crates/zgo-core/src/updater.rs`, `crates/zgo-windows/src/updater.rs`, `platforms/macos/Sources/Updater.swift`):**
   - Bổ sung CDN host redirect mới của GitHub (`release-assets.githubusercontent.com`, `github-releases.githubusercontent.com`) vào `ALLOWED_OTA_HOSTS`.
   - Đổi endpoint từ `/releases/latest` sang `/releases?per_page=15`; bỏ qua `draft`, `prerelease`, và các release thế hệ cũ (v0.1.0, v0.1.1) thiếu asset tương thích (`zgo-x64.exe` / `zgo-arm64.exe` / `zGo-macos.zip`) để không báo lỗi giả.
   - Windows WinHTTP: thêm header `X-GitHub-Api-Version: 2022-11-28`, tăng `MAX_BINARY_BYTES` lên 96 MB, map lỗi HTTP 404/403/429 rõ ràng, ghi log chẩn đoán vào `zgo.log`, `progress_percent = 0` khi `UpToDate`, và ghi `apply-update.ps1` bằng **UTF-8 BOM + CRLF** để PowerShell 5.1 xử lý chuẩn đường dẫn Unicode.
2. **Tự động tăng mã phiên bản (`scripts/bump-version.sh`) & nâng lên `v0.0.2`:**
   - Thêm `scripts/bump-version.sh` cập nhật đồng bộ `Cargo.toml`, `build.rs`, `Info.plist`, `.github/workflows/release.yml`, `scripts/build-windows.sh`, `compact.html`, `index.html`, `README.md`.
   - Test `zgo-ui` đọc động `env!("CARGO_PKG_VERSION")`.
3. **UI Icon cập nhật + thông tin phiên bản ở góc phải dưới (`compact.html`, `index.html`):**
   - Xóa badge phiên bản & nút cập nhật phía trên ở cả 2 giao diện (`compact.html` & `index.html`).
   - Thêm icon cập nhật (có chấm báo bản mới, quay khi kiểm tra/tải, đổi màu trạng thái) và mã phiên bản ngay bên dưới ở **góc phải dưới**; nhấn khi có bản mới sẽ kích hoạt tải & cập nhật ngay.
   - Bổ sung trạng thái `installing` và tự hiển thị `ota.message` trên dòng trạng thái `compact.html`.
4. **Kết nối an toàn vào `zapp-brain` (`$HOME/.zapp-brain`):**
   - Đăng ký túi tri thức riêng `05-Apps-Knowledge/zgo/` (`zgo-PROFILE.md`, `zgo-LESSONS.md`, `zgo-CASES.md`).
   - Tạo `docs/LESSONS_LEARNED.md` (6 bài học `[GLOBAL:...]`), `docs/ARCHITECTURE_DECISIONS.md` (3 `### Case:`), `GEMINI.md`, `scripts/sync_to_brain.sh` (dùng `--preserve-profile`, không đụng `.git/hooks`), và cập nhật `AGENTS.md`.

---

## 12. Nối Dịch, Tìm tệp (`zgo-search`) & Harper sang macOS (`v0.0.3`, `2026-12-25`)

1. **Mở rộng C-ABI `crates/zgo-ffi`:**
   - Thêm phụ thuộc `zgo-search`, khai báo `ZgoSearch` và các hàm C-ABI bọc `catch_unwind` + `// SAFETY:`: `zgo_check_english_grammar_json` (chọn `basic`/`harper`), `zgo_search_new`, `zgo_search_new_with_config`, `zgo_search_free`, `zgo_search_config_json`, `zgo_search_status_json`, `zgo_search_rebuild_json`, `zgo_search_swap_table`, `zgo_search_query_json`, `zgo_search_update_config_json`, `zgo_search_record_open`.
   - Thêm test `grammar_and_search_ffi_round_trip` (`zgo-ffi` 8/8 PASS, toàn workspace **56/56 PASS**).
2. **Tích hợp host Swift macOS (`platforms/macos` + `scripts/build-macos.sh`):**
   - `build-macos.sh`: Đóng gói đủ 4 giao diện (`compact.html`, `index.html`, `translate.html`, `search.html`).
   - `RustBridge.swift`: Bổ sung `grammar_engine`, `search_hotkey` (`alt_shift_space` / `Option+Shift+Space`), `ZgoSearch` với hàng đợi nền `dev.zgo.search` (swap bảng chỉ mục không khóa tìm kiếm), quét nền trễ 3.5s, kiểm tra ngữ pháp **Cơ bản / Harper**, và `copyTextSuppressed` tái dùng `TranslateService.writeClipboardSuppressed`.
   - `SettingsWindowController.swift`: Bổ sung 2 cửa sổ độc lập `translateSlot` (`820×520`) và `searchSlot` (`780×540`) cùng đầy đủ IPC (`open_translate`, `open_translate_with_text`, `open_search`, `copy_text`, `paste_into_translate`, `check_english_grammar`, `search_query`, `search_open_file`, `search_reindex`, `search_update_config`).
   - `AppDelegate.swift`: Khởi tạo sớm `settingsController` để phím tắt `Option+Shift+Space` hoạt động ngay khi mở app; thêm mục menu **Bảng dịch văn bản...** và **Tìm kiếm tệp & nội dung (Option+Shift+Space)...**.
3. **Tăng phiên bản `v0.0.3` & Cài đặt trên Mac M4:**
   - Cài đặt `/Applications/zGo.app` (`v0.0.3`, `Mach-O 64-bit arm64`, `24 MB`, `codesign --verify --deep --strict` OK, đang chạy PID `99547`).

---

## 13. Chẩn đoán & Khắc phục Mất quyền Accessibility sau Cập nhật macOS (`v0.0.4`, `2026-12-25`)

- **Nguyên nhân gốc (từ `log show` của `tccd`):**
  - `Failed to match existing code requirement for subject dev.zgo.ime and service kTCCServiceAccessibility` → `AUTHREQ_RESULT: authValue=0, authReason=5` (từ chối), trong khi `kTCCServiceListenEvent` vẫn `authValue=2`.
  - Do `scripts/build-macos.sh` ký ad-hoc (`codesign --sign -`), `cdhash` của `v0.0.3` (`cb8f1e2f...`) khác bản `v0.0.2` đã cấp quyền nên dù công tắc trong System Settings còn **ON**, macOS vẫn chặn `AXIsProcessTrusted()` và không tạo `CGEventTap`.
- **Khắc phục:**
  - `RustBridge.swift`: Tự gắn lại `installEventTap()` trong `didActivateApplicationNotification` ngay khi `!listenerActive && AXIsProcessTrusted()`.
  - `scripts/build-macos.sh`: Hỗ trợ `ZGO_CODESIGN_IDENTITY` và tự ưu tiên chứng chỉ cố định `"zGo Local Code Sign"` nếu có trong keychain (fallback ad-hoc `-` khi chưa tạo).
  - Tăng phiên bản `v0.0.4` và cài sẵn `/Applications/zGo.app` để người dùng chỉ cần cấp lại Accessibility **1 lần**.

---

## 14. Bảng Kích hoạt Quyền macOS 27.3 (`permissions.html`, `v0.0.5`, `2026-12-25`)

- **Xác minh chênh lệch `v0.0.2` → `v0.0.3`/`v0.0.4`:**
  - `git diff 265b7cd..b0243e0` xác nhận lõi gõ Telex/VNI và `emitReplacement` không đổi.
  - Log `tccd` trên PID `20839`: `kTCCServiceListenEvent` (`authValue=2`), nhưng `kTCCServiceAccessibility` (`authValue=1`, `records=0`, `event=trusted result=0 access=none`) — do `v0.0.3` đổi ad-hoc `cdhash` làm mất quyền cũ, sau đó macOS 27.3 đã tách mục **Accessibility** cũ (chỉ dành cho trình đọc màn hình) sang **System & App Protection Override**.
- **Giải pháp:**
  - Thêm `crates/zgo-ui/assets/permissions.html` (`PERMISSIONS_HTML`, `580×520`, *Warm Paper & Matte Ink*, Dark/Light, invariant test PASS) tự động mở khi khởi chạy mà thiếu quyền bắt buộc (`AXIsProcessTrusted()` hoặc `CGPreflightListenEventAccess()`).
  - Polling trực tiếp mỗi `1s`, tự gắn lại `CGEventTap` khi đủ quyền, nút mở từng mục System Settings (nhận diện `macOS >= 27` để không đẩy nhầm vào pane Accessibility bị khóa), nút **Hiện zGo trong Finder** để kéo-thả vào danh sách quyền, và mục menu **Cấp quyền hệ thống...** luôn hiển thị.

---

## 15. Sửa Regression `guard CGPreflightListenEventAccess()` trong `v0.0.5` (`v0.0.6`, `2026-12-25`)

- **Phát hiện thực tế trên PID `32191` (`v0.0.5`, `cdhash = e18ec90d...`):**
  - `git diff 265b7cd..e45a354 -- crates/zgo-core` = **0 dòng thay đổi** (lõi gõ Telex/VNI giống hệt `v0.0.2`).
  - `kTCCServiceAccessibility` (`System & App Protection Override`): **`event=trusted result=1 access=global`** (ĐÃ CẤP!).
  - `kTCCServiceListenEvent` (`Input Monitoring`): **`authValue=0`** do TCC còn lưu `cdhash` cũ `3ab50c1a...` != `e18ec90d...`.
  - **Regression trong `v0.0.5`:** Đã thêm `guard CGPreflightListenEventAccess() else { return }` trong `installEventTap()` (điều `v0.0.2` **không** có), khiến dù đã cấp `System & App Protection Override = global`, `v0.0.5` vẫn tự từ chối tạo `CGEventTap`.
- **Khắc phục (`v0.0.6`):**
  - Gỡ bỏ `guard CGPreflightListenEventAccess()` khỏi `installEventTap()` và `hasRequiredPermissions` (chỉ yêu cầu `AXIsProcessTrusted()`, khớp 100% logic `v0.0.2`).
  - Đổi badge `Input Monitoring` trong `permissions.html` thành **Khuyến nghị** và hiển thị rõ trạng thái `Bộ bắt phím đang chạy` vs lỗi tạo tap.
  - Giữ nguyên `/Applications/zGo.app` (`v0.0.5`) chưa ghi đè để không làm mất quyền `System & App Protection Override = global` người dùng vừa cấp; người dùng chỉ cần `tccutil reset ListenEvent dev.zgo.ime` + bật lại là `v0.0.5` chạy ngay, hoặc nâng lên `v0.0.6` sau khi tạo chứng chỉ `"zGo Local Code Sign"`.

---

## 16. Nâng cấp toàn diện gõ, bảo mật ô nhập, ghost, dịch, tìm kiếm (`v0.0.7`, `2026-12-25`)

Spec, checklist và nhật ký: `docs/upgrade-v0.0.7/` (`SPEC.md`, `TASKS.md`, `HANDOFF_PROMPT.md`).

- **Chính sách theo ô nhập (`zgo-core::context`):** `FieldHints` → `InputPolicy` (`compose`, `ghost`, `learn`, `smart_enter`, `strip_accents`). Ô mật khẩu: phím thô. Ngân hàng: gõ được, không học. Windows dò bằng `field_probe.rs` (UI Automation), macOS bằng `FocusProbe.swift` (AX); cả hai chạy luồng riêng, có số thế hệ để bỏ kết quả về muộn.
- **Windows:** hook không dựng ảnh chụp trạng thái nữa (chỉ `post_tray`); dự đoán ghost chuyển sang luồng lớp phủ; Tab chỉ nhận gợi ý đang hiện; phím số phụ không thành dấu VNI; bộ gửi nhả Ctrl đang giữ trước khi xóa; thói quen ghi đĩa sau 5 s yên; WinHTTP dùng lại phiên; sửa lỗi thoát ứng dụng có thể treo ở `join()`.
- **macOS:** `KeyboardTap.swift` giữ phiên gõ và chạy event tap trên luồng riêng, không bao giờ chờ khóa; phím thay thế chèn bằng `tapPostEvent` để đứng trước phím gõ tiếp theo; `ZgoConfig.swift` để lõi Rust đọc/ghi `config.json`, không mất trường lạ.
- **Dịch:** `translate_shared` không giữ khóa khi chờ mạng, gọi gối đầu nguồn miễn phí sau 600 ms, nguồn trả phí chỉ khi mọi nguồn miễn phí hỏng. Dịch vùng chọn báo rõ khi không có vùng chọn.
- **Số đo (cùng máy, cùng chương trình, `5383672` → `v0.0.7`):**
  - Tìm nội dung, 60.000 mục / 6.000 tệp nội dung: 255 ms → 4,7 ms; từ không tồn tại 260 ms → 9,3 ms; tìm cả tên và nội dung 265 ms → 14,4 ms. Tìm theo tên không đổi (11 ms).
  - Dự đoán ghost: 331 µs → 90 µs, 175 µs → 32 µs. Xử lý một phím trong lõi: không đổi (4,6 µs).
  - macOS, giả lập gõ khi ba luồng khác tranh phiên: trung bình 6,4 µs mỗi phím, tệ nhất 0,17 ms.
- **Đã kiểm:** 86 test Rust, clippy workspace và đích Windows, build Windows và macOS, giả lập chuỗi phím qua `KeyboardTap`. **Chưa kiểm:** gõ thật trong ứng dụng trên cả hai hệ (bảng T13 trong `TASKS.md`).
- `/Applications/zGo.app` không bị ghi đè; bản mới nằm ở `dist/macos/zGo.app`.

---

## 17. Giữ quyền macOS qua các lần cập nhật và sửa lỗi khi cài thử (`v0.0.8`, `2026-12-25`)

- **Mất quyền sau mỗi bản:** macOS nhớ quyền (bắt phím, thư mục, ổ đĩa) theo điều kiện chữ ký. Ký ad-hoc thì điều kiện là `cdhash`, đổi theo từng bản build. Script cũ tìm chứng chỉ bằng `find-identity -v`, vốn không bao giờ liệt kê chứng chỉ tự ký, nên luôn rơi về ad-hoc.
- **Cách làm mới:** `scripts/setup-macos-signing.sh` tạo một lần chứng chỉ tự ký trong `~/.config/zgo-signing` (chùm khóa riêng, không đụng chùm khóa đăng nhập, không cần đặt tin cậy). `build-macos.sh` tự dùng nó. Điều kiện chữ ký chính thức nằm ở `platforms/macos/signing-requirement.txt` (công khai).
- **Khóa riêng không nằm trong repo.** Mất thư mục đó thì người dùng phải cấp quyền lại một lần, nên cần sao lưu.
- **Phát hành:** người dùng chọn giữ khóa trên máy, không đưa lên GitHub. `release.yml` chỉ build Windows vào bản nháp; `scripts/release-macos.sh` build và ký bản macOS tại máy, `--upload` ghép vào nháp kèm `SHA256SUMS.txt`, `--publish` công khai.
- **OTA:** `UpdateSignature.swift` chỉ nhận gói mang cùng chữ ký với bản đang chạy.
- **Sập ở v0.0.5 (`22:38:19`):** `makeMenuBarBadge` dựng chữ bằng CoreText mỗi lần thanh menu vẽ lại và CoreText ném `attempt to insert nil object`. Chưa rõ vì sao CoreText trả nil; `MenuBarBadge.swift` vẽ bằng nét, không còn dùng phông.
- **Giao diện:** nhãn `</>` trong tìm kiếm bị hiểu là thẻ HTML; dòng nguồn dịch đè lên nút; ba phím tắt dịch chọn trong cài đặt trước đây không có tác dụng trên macOS.

---

## 18. Mất chữ khi bỏ dấu ngay sau phím `A` (`v0.0.9`–`v0.0.10`, `2026-12-26`)

- **Triệu chứng (người dùng báo):** `s u w a r` ra `ửa`, `s u w r a` ra `sửa`; trong ô thử, `quả ăn cá và mía` mất `ả ă á à í`.
- **Bằng chứng từ `tools/key-trace`:** zGo gửi ra đúng, ứng dụng nhận thiếu; mọi từ hỏng đều có `A` là phím ngay trước phím dấu.
- **Nguyên nhân:** chữ chèn mang mã phím 0, trùng phím `A`, tạo từ nguồn `hidSystemState`. Đã đo: cùng một chữ chèn, có cờ phím lặp thì TextEdit nuốt, không có cờ thì nhận. Việc macOS tự gắn cờ khi `A` còn đang giữ là suy luận, vì phím giả lập không tạo được trạng thái phần cứng.
- **Sửa (`v0.0.10`):** chèn bằng mã phím `0x0A` (phím phụ của bàn phím ISO), nguồn `privateState`, luôn tắt cờ lặp.
- **Sửa kèm (`v0.0.9`):** mỗi ký tự một phím. Đo trên xterm.js 6.0.0, một phím mang 2 ký tự bị báo là `keyCode 229` và đi vào nhánh đoán thay đổi. Phím gặp lúc phiên bận được thử lại vài mili giây thay vì bỏ qua ngay.
- **Không phải lỗi zGo:** trong TextEdit, macOS tự viết hoa chữ đầu câu và hiếm khi chèn trùng (`Ququả`).
- **Giới hạn của phép thử giả lập:** `CGEvent.post` không đổi trạng thái phần cứng của bàn phím, nên lỗi do phím đang giữ chỉ lộ khi người bấm thật.

---

## 19. Lấy lại chữ có dấu và tự sửa phím đảo (`v0.0.11`, `2026-12-26`)

- **`kas␣` rồi `⌫` ra `ká` (người dùng yêu cầu):** dấu cách đã trả chữ về phím thô thì xóa dấu cách đó lấy lại chữ có dấu, và chữ giữ nguyên khi kết thúc lần nữa. Chỉ áp dụng ngay sau dấu cách, cho từ không có trong danh sách tiếng Anh/tên riêng; `test`, `windows` vẫn chỉ mất dấu cách. Không học lâu dài.
- **Tự sửa phím đảo (`fix_swapped_keys`, mặc định bật, trang Gõ chữ):** chạy khi kết thúc từ, chỉ khi từ không phải tiếng Việt, không có trong danh sách, và đổi chỗ một cặp phụ âm–phụ âm hoặc nguyên âm–nguyên âm cho ra đúng một âm tiết có dấu. Phím đổi raw/chữ có dấu trả lại phím gốc.
- **Đo:** đổi nhầm 0/1.136 tên lệnh, 22/227.242 từ của `/usr/share/dict/words`. Trong các lần đảo chưa tự đúng: sửa đúng 744, ra từ khác 13, để nguyên 1.303. Thêm trung bình 37 µs ở phím kết thúc từ hỏng.
- **Không mở rộng sang phím dấu/`w`:** bản đầu cho phép mọi cặp phím đã biến `tmux`, `lsof`, `cron`, `href` thành chữ Việt.
- **Không phải lỗi zGo:** TextEdit bật tự sửa chính tả đổi `tmux` thành `tux`, `nhà` thành `nhá` (đã hỏi thẳng `NSSpellChecker`). Kiểm bằng cửa sổ tắt tự sửa.
- **Đã cân nhắc bỏ:** bộ sửa có sẵn trong `ngosen-bamboo` (`set_store`/`Fixing`) cần thêm bảng ngôn ngữ và luồng `take_change`.
- **`v0.0.12`:** Git trên Windows đổi danh sách từ sang CRLF, làm phép tìm nhị phân không nhận ra tên riêng (CI Windows bắt được). Phép tìm bỏ qua `\r`, và `.gitattributes` giữ LF cho `assets/dictionaries`.

---

## 20. Sửa tiếp chữ vừa gõ, bỏ dấu bằng `z`, ép từ tiếng Anh (`v0.0.13`, `2026-12-26`)

Người dùng gõ thật 407 phím với `tools/key-trace` và báo ba lỗi:
- **`vieetj␣⌫s` ra `việts`:** xóa dấu cách hoặc dấu câu xong, phím tiếp theo nếu vẫn hợp với âm tiết thì sửa luôn vào từ (`viết`, `ca␣⌫os` ra `cáo`). Phím khác chỉ nối thêm (`việt␣⌫nam` ra `việtnam`), từ tiếng Anh trong danh sách không bị mở lại.
- **`vieetjz` ra `viêt` rồi bung thành `vieetjz`:** `viêt` thiếu dấu nên bị coi là không phải tiếng Việt. Phím bỏ dấu (`z`, VNI `0`) ở cuối từ nay được hiểu là cố ý.
- **`test` không thành `tét`:** giữ mặc định tiếng Anh. Gõ `tets` ra `tét`, hoặc nhấn phím Cứu chữ sau `test`.

---

## 21. Chrome trên macOS chỉ mô tả trang khi được hỏi (`v0.0.14`, `2026-12-26`)

- **Phát hiện khi thử trang ngân hàng giả:** Chrome 159 không đưa nội dung trang vào cây trợ năng cho tới khi có ứng dụng đọc `AXRole` của nó. Trước đó `AXFocusedUIElement` trả `-25212`, nên zGo không thấy ô nhập lẫn địa chỉ trang và áp chính sách mặc định (có học, có gợi ý) ngay cả trên trang ngân hàng. Ô mật khẩu vẫn được macOS bảo vệ.
- **Sửa:** `FocusProbe` đọc `AXRole` và hỏi lại tối đa 2 giây; trong trình duyệt, chưa biết ô thì giữ chính sách thận trọng (gõ được, không học, không gợi ý).
- **Vị trí gợi ý:** Chrome chỉ trả tọa độ con trỏ khi bật `AXEnhancedUserInterface` (chế độ trình đọc màn hình, ảnh hưởng toàn ứng dụng) nên không dùng. Gợi ý đặt dưới ô nhập. Hỏi ô đang chọn ở cấp hệ thống bị từ chối (`-25204`) nên hỏi thẳng ứng dụng.
- **Đã kiểm bằng phím thật:** trang thường có gợi ý và Tab nhận được; `ebank.tpb.vn` trỏ về máy thì gõ dấu được, mật khẩu giữ nguyên, không có gợi ý.

---

## 22. Nhận gợi ý từng từ và thử nốt trên macOS (`v0.0.15`, `2026-12-26`)

- **Lỗi:** `split_first_word` trả `None` khi gợi ý chỉ còn một từ, nên `Option+→` (Windows `Ctrl+→`) không chèn gì với phần lớn gợi ý. Nay từ cuối được nhận trọn.
- **Đã thử bằng phím thật trên macOS:** Safari (ô văn bản, mật khẩu, chat, gợi ý), dịch vùng chọn trong TextEdit (clipboard được trả lại), báo "Không có vùng chọn", Esc, Tab trong Terminal.
- **Phát hành:** v0.0.15 công khai ngày 2026-12-26 theo yêu cầu của người dùng. Gói macOS chỉ có `arm64`. Bản Windows chưa được gõ thử trên máy thật; ghi chú phát hành có nêu.
- **Khi phát hành:** không commit giữa lúc gắn thẻ và lúc `release-macos.sh --upload` xong; bản v0.1.x có số cao hơn nên `--publish` đặt nhãn "Latest" rõ ràng.

---

## 23. Kiểm toán Hallmark, tinh gọn UI/UX icon-led & sửa lỗi Ghost Inline (`v0.0.16`, `2026-12-26`)

- **Sửa Ghost Inline (`GhostOverlayController.swift` & `ghost_overlay.rs`):**
  - **Không đè chữ đang viết:** macOS đối chiếu thêm `AXBoundsForRange` của ký tự ngay trước (`cfRange.location - 1`), loại trừ rect `(0,0)` / caret rỗng quá rộng, ẩn ngay panel trước khi dời khi gõ tiếp (`keepShowing` 30ms); cả macOS và Windows đặt gợi ý cách con trỏ (`+8px` / `+6px`) và khi tràn mép phải thì chuyển sang dòng kề bên thay vì kéo ngược sang trái đè lên chữ.
  - **Hiển thị đủ chữ gợi ý:** macOS đo trực tiếp bằng `NSAttributedString.size()` + bù `8px` cell inset, trần rộng động `min(520, max(280, screen*0.42))`, cao theo text; Windows dùng chung `compute_overlay_metrics` cho cả đo và vẽ, nâng trần `560px` + bù `8px` ClearType.
  - **Nền mờ trong suốt & `Tab` nhỏ dịu:** macOS dùng alpha nền `0.56`/`0.62`, viền `0.5px`, `Tab` `8.5pt` mờ `0.32–0.34`; Windows hạ fade alpha `[36, 78, 118, 154]`, `Tab` `8px` `FW_NORMAL` màu dịu.
- **Đồng bộ & tinh gọn 5 giao diện HTML (`crates/zgo-ui/assets/*.html`):**
  - Khóa chung token *Warm Paper & Matte Ink* (`--radius-xs/sm/md/pill`, `--ease-out`, `border-top: 2px solid var(--accent)`, SVG `brand-mark`, `Hallmark · pre-emit critique`).
  - Xóa sạch tên bên thứ ba trên UI/comment/placeholder (và mở rộng kiểm tra tự động trong `crates/zgo-ui/src/lib.rs`), xóa toàn bộ đoạn văn hướng dẫn kiểu AI (`.page-desc`, `.row-desc`, banner sọc trái `permissions.html`), chuyển sang bố cục **icon + nhãn ngắn + công tắc + droplist** (`compact.html` 4-cột quick dock gọn trong `380×500`, `search.html` gộp 11 chip lọc vào droplist + công tắc `.switch`, `index.html` thay 5 thẻ kiểu gõ bằng droplist & làm dịu ghost trong sandbox, `translate.html` gọn thanh ngôn ngữ & dùng icon).
- **Kiểm chứng:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (**98/98 PASS**), `node --check` 5 HTML scripts OK, `./scripts/build-macos.sh` OK (`dist/macos/zGo.app`, ký chứng chỉ cố định zGo), `cargo xwin clippy` x64 Windows PASS (0 warnings).

---

## 24. Logo hình học mới, menu nhanh tinh gọn, phím tắt Global/Local & theme Liquid Glass (`v0.0.17`, `2026-12-26`)

- **Bộ logo & icon hình học (`assets/icons/`):** Thay biểu tượng cũ bằng nét dải gấp hình học isometric mới cho cả 2 chế độ Sáng (`#1B6B5A`) và Tối (`#45B59B` trên `#17302A`): 7 SVG (nền trong suốt + nền bo góc), 5 PNG (`1024×1024` icon & `512×512` mark trong suốt), `zgo.ico` (6 cỡ `16,24,32,48,64,256`), và `AppIcon.icns` được đóng gói tự động khi build macOS. Đồng bộ SVG inline trong `index.html`, `translate.html`, `permissions.html`.
- **Menu nhanh tinh gọn (`crates/zgo-ui/assets/compact.html`, `380×444`, không cuộn):**
  - Bỏ logo/wordmark trùng ở góc trên trái; dùng 1 nút icon động Mặt trời ↔ Mặt trăng (`#btn-theme-cycle`), nút bật Liquid Glass (`#btn-style-toggle`), và đưa icon Cài đặt sâu (`#btn-open-advanced`) lên góc trên phải; bỏ nút CTA ở đáy.
  - Chuyển *Tối ưu lập trình* và *Đặt dấu mới* (kèm chú thích `(mới: hoà, thuý · cũ: hòa, thúy)`) vào Cài đặt sâu; đưa công tắc nhanh *Chính tả & Ngữ pháp* (`english_autocorrect`) ra menu nhanh.
  - Chuyển phiên bản + đèn LED cập nhật (`#ota-dot`, tự kiểm tra / nhấn kiểm tra thủ công hoặc cài đặt) xuống thanh đáy `.botbar`.
  - Bổ sung thanh chú giải phím tắt (`#tip-bar`) hiện live khi rê chuột/focus lên từng icon, công tắc, nút kèm tag `Global` / `Local`.
- **Phím tắt Global & Local (`config.rs`, `state.rs`, `hook.rs`, `KeyboardTap.swift`, `RustBridge.swift`):**
  - Thêm `compact_hotkey` (`ctrl_shift_z` mở menu nhanh) và `convert_hotkey` (`ctrl_shift_f6` đổi mã Clipboard), cho phép `none` (`Tắt`) trên `rescue_hotkey`, gắn tag `Global`/`Local` trên các dòng cấu hình và thêm bảng tra cứu phím tắt đầy đủ tại tab **Hệ thống** (`index.html`).
  - Hỗ trợ phím tắt `Local` đồng bộ trên 5 cửa sổ (`Ctrl/Cmd+1..6`, `Ctrl/Cmd+,`, `Ctrl/Cmd+Shift+L`, `Ctrl/Cmd+Shift+G`, `Ctrl/Cmd+Shift+K`, `Ctrl/Cmd+Shift+S`, `Ctrl/Cmd+U`, `Ctrl/Cmd+R`).
- **Theme Liquid Glass (`ui_style: "paper" | "liquid"`):**
  - Bổ sung lớp kính mờ thích ứng Sáng/Tối trên cả 5 tệp HTML, tự hạ về nền đặc khi `prefers-reduced-transparency: reduce` và giảm chuyển động khi `prefers-reduced-motion: reduce`.
  - macOS: bọc `WKWebView` trong `NSVisualEffectView` (`.behindWindow`, `.hudWindow`), bật `is-native-liquid` để hiện độ trong mờ thực sau cửa sổ.
- **Kiểm chứng (`v0.0.17`):** `node --check` 5/5 HTML OK, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (**98/98 PASS**), `./scripts/build-macos.sh` OK (`dist/macos/zGo.app`, ký chứng chỉ cố định zGo), `cargo xwin clippy --target x86_64-pc-windows-msvc -p zgo-windows -- -D warnings` OK (0 cảnh báo).

---

## 25. Liquid Glass quang học, nút về menu mini, Smart Case `Shift+A` & chuyển cửa sổ mượt (`v0.0.18`, `2026-12-26`)

1. **Tinh chỉnh Liquid Glass (`crates/zgo-ui/assets/*.html`, `SettingsWindowController.swift`):**
   - Thay nền `transparent` phẳng bằng lớp khúc xạ tinted `--glass-veil`, caustic gradients, `blur(28px) saturate(210%)`, viền specular + inner top bevel, curved sheen `::before`, bo góc `14px`/`10px`/`999px`, vệt sáng theo con trỏ `--lx`/`--ly` (tắt dưới `prefers-reduced-motion: reduce`), fallback đặc khi `prefers-reduced-transparency: reduce`.
   - macOS chuyển `NSVisualEffectView` sang `material = .popover` + `titlebarAppearsTransparent = true`.
2. **Nút trở về menu mini từ Cài đặt sâu (`index.html`, `zgo-ui`, macOS & Windows):**
   - Thêm `#btn-open-compact` bên phải hàng `.brand` và phím tắt cục bộ `Ctrl/Cmd+Shift+M` gửi `UiCommand::OpenCompact` (`open_compact`).
3. **Chuyển đổi nhanh chữ HOA / chữ thường / Viết Hoa Từng Từ (`Shift+A` khi bôi đen):**
   - Lõi `crates/zgo-core/src/convert.rs`: `SmartCaseMode`, `convert_smart_case`, `next_smart_case_mode`, `cycle_smart_case` + `AppConfig.smart_case_hotkey` (mặc định `shift_a`, hỗ trợ `ctrl_shift_a`, `alt_shift_a`, `none`).
   - Giữ chữ HOA cho mã có số (`SUS304`, `B25`, `DN50`…), từ viết tắt chuyên ngành/hành chính (`PDF`, `HĐMB`, `AL`, `RC`, `CO/CQ`, `R&D`…), từ viết tắt chỉ có phụ âm, và từ không dấu chủ ý viết HOA trong câu pha trộn (`LED`, `RAM`, `IT`).
   - FFI `zgo_cycle_smart_case` + declaration trong `zgo_ffi.h`.
   - macOS (`KeyboardTap.swift`, `RustBridge.swift`): heuristic chọn chuột/phím + AX check `0.035s`, ưu tiên đọc/ghi AX trực tiếp rồi fallback `Cmd+C`/`Cmd+V`, trả lại `'A'` nếu thực tế không bôi đen.
   - Windows (`smart_case.rs`, `tray.rs`, `hook.rs`, `state.rs`): theo dõi `WM_INPUT` drag/double-click & `Ctrl+A`/`Shift+Nav` lock-free, bỏ qua khi `is_field_protected` hoặc `CodeTerminal`, copy/paste nền an toàn + tiêm lại `'A'` nếu không có vùng chọn.
4. **Chuyển đổi mượt mà Mini ↔ Cài đặt sâu:**
   - macOS (`SettingsWindowController.swift`): giữ ấm `WKWebView` (`orderOut(nil)` thay vì `.close()`), fade-out `0.12s` / fade-in `0.16s` căn theo tâm cửa sổ trước, fade-in khi mở lạnh sau `didFinish` (fallback `250ms`) chống nháy trắng.
   - Windows (`webview.rs`): `reposition_and_resize_centered` tính kích thước + vị trí theo tâm cửa sổ trước trong 1 lệnh `SetWindowPos` nguyên tử + `@keyframes shell-enter` `150ms`.
- **Kiểm chứng (`v0.0.18`):** `cc -std=c99 -Wall -Wextra -Werror` OK, `node --check` 5/5 HTML OK, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace` (**99/99 PASS**), `./scripts/build-macos.sh` OK (`dist/macos/zGo.app`, ký chứng chỉ cố định zGo), `cargo xwin clippy --target x86_64-pc-windows-msvc -p zgo-windows -- -D warnings` OK (0 cảnh báo).

---

## 26. Remote Desktop, sửa resize Mini ↔ Cài đặt sâu, toggle khay, ngoặc/cách thông minh, Capture Studio & Super Clipboard (`v0.0.19`, `2026-12-28`)

1. **Gõ tiếng Việt qua điều khiển từ xa (Win ↔ Mac):**
   - `config.rs`: `CONFIG_SCHEMA_VERSION = 2` (di chuyển 1 lần `excluded_apps` với pattern wildcard hậu tố `*` cho phần mềm điều khiển từ xa qua `matches_app_pattern`), thêm `process_remote_keys`.
   - `hook.rs`: cho phép phím `LLKHF_INJECTED` không phải `VK_PACKET` (`!= 0xE7`) khi `process_remote_keys` bật và `dwExtraInfo != ZGO_INJECTED_TAG`; xác minh mọi lời gọi `SendInput` (`sender.rs`, `smart_case.rs`, `translate_service.rs`) đều gắn `ZGO_INJECTED_TAG`.
   - `KeyboardTap.swift`: bổ sung bảng dự phòng thuần `ansiKeyCodeToScalar` (0 lệnh `TIS*` trên tap thread), xử lý `keyCode == 0` cho Space/Enter/Tab, dùng `.cgSessionEventTap` khi `proxy == nil`.
2. **Sửa lỗi kích thước cửa sổ khi chuyển Cài đặt sâu → Mini:**
   - Windows (`webview.rs`): thêm `mode_spec`, `target_logical_size`, `needs_size_verify`, unmaximize trước khi thu nhỏ, thứ tự ràng buộc không ghi đè nhau, `AdjustWindowRectExForDpi` + `SWP_FRAMECHANGED`, xác minh lại kích thước client ở `PageLoaded`/`ready`.
   - macOS (`SettingsWindowController.swift`): khóa `contentMinSize`/`contentMaxSize`/`setContentSize(380,444)` khi `showCompact()`.
3. **Nhấn đơn icon khay đổi nhanh Anh/Việt (`tray_click_toggle`):**
   - Windows (`tray.rs`): `WM_LBUTTONUP` đảo EN/VI khi bật; `WM_LBUTTONDBLCLK` hoàn tác + `SUPPRESS_NEXT_LBUTTONUP` rồi mở menu Compact.
   - macOS (`AppDelegate.swift`): nhấn trái đảo EN/VI khi bật, nhấn phải mở menu.
4. **Đóng/mở ngoặc thông minh (`smart_brackets_enabled`):**
   - `crates/zgo-core/src/smart.rs` & `session.rs`: thêm `SessionAction::ReplaceCursor { backspaces, text, move_left, move_right, forward_deletes }`, `bracket_stack` (tối đa 16), tự chèn cặp `()`, `""`, `{}`, `[]`, `''`, `` `` ``, overtype ký tự đóng, `Backspace` xóa cặp rỗng, `Tab` thoát nhanh (hoạt động cả chế độ Việt/Anh, tôn trọng `policy.compose`, bỏ qua `CodeTerminal`, bảo vệ `'` và VIQR).
   - Host: `sender.rs` (`VK_DELETE`/`VK_LEFT`/`VK_RIGHT` gắn `ZGO_INJECTED_TAG`) và `KeyboardTap.swift` (`.replaceCursor`).
5. **Tự động cách sau dấu câu (`auto_space_punctuation`):**
   - Tự chèn dấu cách sau `.`, `,`, `;`, `:`, `!`, `?` có chốt bảo vệ: bỏ qua `CadClipboard`, `CodeTerminal`, số thập phân, phiên bản, email, URL, domain đơn trong `BrowserOmnibox` và chế độ **VIQR**.
6. **Gỡ ô dịch nội tuyến & thêm nút Dịch trên menu mini:**
   - `index.html`: gỡ khung `.tr-two-pane` (`#tr-input`) và JS chết; thêm công tắc cho các tính năng mới, mục Capture Studio, Super Clipboard và bảng phím tắt.
   - `compact.html` (`380×444` không cuộn): thêm `#btn-top-translate` ở góc trên phải, chuyển quick dock sang lưới `3×2` (Dịch, Chụp/Quay, Clipboard, OCR, Tìm tệp, Đổi mã).
7. **Studio chụp & quay màn hình (`capture.html`, `960×640`):**
   - 11 công cụ ghi chú (`arrow`, `line`, `rect`, `ellipse`, `pen`, `highlighter`, `text`, `step`, `blur`, `spotlight`, `crop`), undo/redo, bảng màu, độ dày nét, dải multi-shot, tự chép PNG vào clipboard (`capture_auto_copy`), quay màn hình.
   - Windows (`capture.rs`): encode PNG thuần Rust (`flate2`), GDI capture, `CF_DIB`+`PNG`, lưu an toàn trong `%USERPROFILE%\Pictures\zGo Captures`, OCR WinRT, quay màn hình (`ffmpeg gdigrab` ưu tiên, dự phòng RIFF MJPEG `.avi`).
   - macOS (`CaptureService.swift`): `/usr/sbin/screencapture`, tự chép PNG, `AVCaptureSession`/`AVCaptureScreenInput`/`AVCaptureMovieFileOutput`, lưu vào `~/Pictures/zGo Captures`, OCR Vision.
8. **Quản lý Super Clipboard (`crates/zgo-clipboard`, `clipboard.html`, `820×560`):**
   - Crate thuần Rust (0 C deps): lịch sử bền vững, tìm kiếm fuzzy/Damerau-Levenshtein 1 chuyển vị + không dấu tiếng Việt + `#tag` + regex có trần 256 KB, che bí mật + Reveal, 11 phép biến đổi offline, `Ctrl+Click` ghép nhiều mục, hàng đợi Stack/Queue (FIFO/LIFO), lưu & xem trước ảnh + OCR.
   - C-ABI (`crates/zgo-ffi`): `ZgoClipboard` + 7 hàm `extern "C"` bọc `catch_unwind` và `// SAFETY:`; `clipboard.rs` hỗ trợ `CF_DIB`+`"PNG"`; `ClipboardService.swift` lọc loại dữ liệu ẩn/tạm của `NSPasteboard`.
   - Sửa lỗi biên dịch Swift: đổi `private func nowMs()` → `func nowMs()` trong `platforms/macos/Sources/RustBridge.swift`.
- **Kiểm chứng (`v0.0.19`):**
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 cảnh báo)**
  - `cargo test --workspace`: **PASS** (`zgo-core` 11 unit + 46 integration, `zgo-clipboard` 4, `zgo-ffi` 15, `zgo-ui` 7, v.v.)
  - `cc -std=c99 -fsyntax-only -Wall -Wextra -Werror crates/zgo-ffi/include/zgo_ffi.h`: **PASS**
  - `node --check` 7/7 HTML scripts: **PASS**
  - `cargo xwin clippy` (`x86_64-pc-windows-msvc` & `aarch64-pc-windows-msvc`) `-- -D warnings`: **PASS (0 cảnh báo)**
  - `./scripts/build-macos.sh` + `codesign --verify --deep --strict dist/macos/zGo.app`: **PASS** (đủ 7 HTML + `AppIcon.icns`, ký chứng chỉ cố định zGo)
  - `./scripts/build-windows.sh`: **PASS** (`zgo-x64.exe` **20 MB**, `zgo-arm64.exe` **17 MB**, kèm `AutoZGo.lsp`, `zgo-diagnose.{ps1,cmd}`, `README-TEST.txt`)
  - `python3 scripts/release_scan.py dist/macos/zGo.app dist/windows`: **PASS** (`exit=0`, `files=17`, `block=0`, `errors=0`, `warn=15`, `partial=2`)
- **Lưu ý kiểm thử thực tế:** Cần test trên máy thật hai chiều Win ↔ Mac qua phần mềm điều khiển từ xa, nhấn đơn/kép tray Windows, chuyển kích thước Mini ↔ Cài đặt sâu và quay màn hình trên Windows/macOS.

---

## 27. Sửa Smart Case `Shift+A` (lặp liên tục + từ/câu đang gõ) & Menu Phím tắt tập trung (`v0.0.20`, `2026-12-28`)

1. **Smart Case `Shift+A` (`crates/zgo-core/src/convert.rs`, `session.rs`, `zgo-ffi`, `smart_case.rs`, `hook.rs`, `KeyboardTap.swift`, `RustBridge.swift`):**
   - **Bôi đen & lặp liên tục:** tái bôi đen vùng chọn sau khi thay thế (`Shift+Left` cho văn bản đơn dòng `<= 120` ký tự hoặc giữ `AXSelectedTextRange` trên macOS) và gắn cờ `CYCLE_ARMED`/`cycleArmed` để nhấn `Shift+A` liên tiếp xoay ngay `HOA -> thường -> Hoa Đầu Từ -> HOA` không chờ 220 ms copy; giữ nguyên clipboard gốc xuyên suốt chuỗi nhấn liên tiếp.
   - **Đang gõ văn bản:** thêm `find_smart_case_range` + FFI `zgo_find_smart_case_target` & `zgo_session_replace_line_suffix`: con trỏ đứng cuối từ → đổi từ đó; ngay sau khoảng trắng → đổi **chỉ câu hiện tại** (giữ nguyên dấu `.` trong số thập phân/phiên bản); ngay sau `. `/`! `/`? ` hoặc đầu dòng → nhường `'A'` nguyên bản. Truyền `isRepeat` trên macOS để tránh dùng nhầm cache cũ khi đổi vùng chọn.
2. **Menu `Phím tắt` riêng & nút Record thay toàn bộ droplist (`config.rs`, `zgo-translate/src/config.rs`, `zgo-ui`, `state.rs`, `KeyboardTap.swift`):**
   - Chuẩn hóa hotkey động `normalize_hotkey_slug` (`ctrl → alt → shift → <key>`, giữ nguyên toàn bộ slug cũ như `alt_shift_space`, `ctrl_shift_d`) + `find_hotkey_conflicts` + trường `toggle_hotkey_custom` giữ tương thích ngược.
   - Parser động trên cả Windows (`state.rs`) và macOS (`KeyboardTap.swift`) nhận mọi tổ hợp hợp lệ (`ctrl`/`alt`/`shift` + chữ, số, `F1..F12`, dấu câu, phím điều hướng).
   - `index.html`: thêm tab **Phím tắt** (`Ctrl+6`, chuyển **Hệ thống** sang `Ctrl+7`) tập trung toàn bộ 14 phím tắt toàn cục + lưới 18 công tắc bật/tắt nhanh + bảng phím cục bộ; thay toàn bộ 14 `<select>` preset ở từng trang tính năng bằng nút **Record** (`.hk-rec-slot`) có `Esc` hủy, `Backspace` tắt, đặt lại mặc định và báo lỗi chặn lưu nếu trùng phím.
   - Sửa lỗi `http://` trong `svgIcon()` bằng `document.querySelector("svg").namespaceURI` để giữ bất biến 100% offline.
- **Kiểm chứng (`v0.0.20`):**
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 cảnh báo)**
  - `cargo test --workspace`: **PASS** (`zgo-core` 11 unit + 48 integration, `zgo-clipboard` 4, `zgo-ffi` 15, `zgo-search` 5, `zgo-translate` 20, `zgo-ui` 7)
  - `cc -std=c99 -fsyntax-only -Wall -Wextra -Werror crates/zgo-ffi/include/zgo_ffi.h`: **PASS**
  - `node --check` 7/7 HTML scripts: **PASS**
  - `cargo xwin clippy` (`x86_64-pc-windows-msvc` & `aarch64-pc-windows-msvc`) `-- -D warnings`: **PASS (0 cảnh báo)**
  - `./scripts/build-macos.sh` + `codesign --verify --deep --strict dist/macos/zGo.app`: **PASS** (ký chứng chỉ cố định zGo)
  - `./scripts/build-windows.sh`: **PASS** (`zgo-x64.exe` **20 MB**, `zgo-arm64.exe` **17 MB**)
  - `python3 scripts/release_scan.py dist/macos/zGo.app dist/windows`: **PASS** (`exit=0`, `files=17`, `block=0`, `errors=0`, `warn=15`, `partial=2`)

---

## 28. Sửa Smart Case (`Ctrl+Shift+A`, Excel, trình duyệt), `w` → `ww`, Smart Brackets & OTA 403/429 Fallback (`v0.0.21`, `2026-12-28`)

1. **Smart Case (`crates/zgo-core/src/config.rs`, `smart_case.rs`, `hook.rs`, `KeyboardTap.swift`, `RustBridge.swift`, `zgo-ui`):**
   - Đổi phím tắt mặc định từ `shift_a` sang **`ctrl_shift_a` (`Ctrl+Shift+A`)**, nâng `CONFIG_SCHEMA_VERSION = 3` để tự chuyển cấu hình cũ đang dùng mặc định `shift_a`.
   - **Sửa lỗi Excel dán nhầm mục cũ trong Clipboard:** tăng độ trễ hoàn trả Clipboard gốc lên `350 ms` kèm bộ đếm thế hệ (`RESTORE_GEN` trên Windows / `clipboardRestoreGen` trên macOS) để nhấn lặp không hoàn trả sớm và Excel kịp đọc xong `Ctrl+V`/`Cmd+V`; nâng thời gian chờ copy lên `300 ms`.
   - **Sửa lỗi trình duyệt chỉ đổi hoa 1 lần:** thêm `KEYEVENTF_EXTENDEDKEY` cho `VK_LEFT` trong `send_reselect_left`, tạm nhả `Ctrl`/`Alt` trước `Shift+Left` để không nhảy theo từ, tăng chờ sau paste lên `95 ms` (Windows) / `105 ms` (macOS), và bỏ nhánh xóa mù khi `!reselected`.
2. **Telex phím `w` đơn lẻ (`crates/zgo-core/src/session.rs`):**
   - Trong chế độ `InputMethod::Telex`, đặt `W2uMode::Disabled` cho `ngosen-bamboo`: nhấn `w` giữ `w`, nhấn `ww` nạp `u`+`w` gốc để ra `ư` (giữ đầy đủ dấu `wws` → `ứ`), nhấn `www` khôi phục `ww`; giữ nguyên `aw` → `ă`, `ow` → `ơ`, `uw` → `ư`, `SimpleTelex` và `TelexW`.
3. **Sửa lỗi Đóng mở ngoặc bôi đen ngoặc đóng (`crates/zgo-windows/src/{hook,sender}.rs`):**
   - Bổ sung `hook::held_shift_keys()` và tạm nhả cả `Shift` lẫn `Ctrl` trong `SendJob::ReplaceCursor` trước `VK_BACK`/`VK_DELETE`/`VK_LEFT`/`VK_RIGHT` (sau đó chỉ nhấn lại phím người dùng vẫn đang giữ vật lý), hết hoàn toàn tình trạng `Shift+Left` bôi đen dấu ngoặc đóng.
4. **OTA `HTTP 403/429` & Fallback không tốn API quota (`crates/zgo-core/src/updater.rs`, `crates/zgo-windows/src/updater.rs`, `platforms/macos/Sources/Updater.swift`):**
   - Thêm `parse_release_tag_from_url` & `build_direct_ota_status` trong `zgo-core`.
   - Khi `api.github.com` trả về `HTTP 403`/`429`, cả Windows (`WINHTTP_DISABLE_REDIRECTS` + `WINHTTP_QUERY_LOCATION`) và macOS (`HEAD /releases/latest` + kiểm tra `SHA256SUMS.txt` + tái dùng `handleReleaseJSON`) tự chuyển sang đọc tag từ URL redirect `/releases/tag/<tag>` và tải trực tiếp từ `releases/download/<tag>/...` (0 quota REST API), giữ nguyên toàn bộ rào chắn allowlist HTTPS, SemVer, SHA-256 và chữ ký cố định.
   - Bổ sung header `X-GitHub-Api-Version: 2022-11-28` và thông báo lỗi `403`/`429` tiếng Việt rõ ràng trên macOS.
- **Kiểm chứng (`v0.0.21`):**
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 cảnh báo)**
  - `cargo test --workspace`: **PASS** (`zgo-clipboard` 4, `zgo-core` 11+49, `zgo-ffi` 15, `zgo-search` 5, `zgo-translate` 1+19, `zgo-ui` 7)
  - `node` check scripts `compact.html` & `index.html`: **PASS**
  - `cargo xwin clippy` x64 & arm64 `-- -D warnings`: **PASS (0 cảnh báo)**
  - `./scripts/build-macos.sh` + `codesign --verify --deep --strict dist/macos/zGo.app`: **PASS** (ký chứng chỉ cố định zGo)
  - `./scripts/build-windows.sh`: **PASS** (`zgo-x64.exe` **20 MB**, `zgo-arm64.exe` **17 MB**)
  - `python3 scripts/release_scan.py dist/macos/zGo.app dist/windows`: **PASS** (`exit=0`, `files=17`, `block=0`, `errors=0`, `warn=15`, `partial=2`)

---

## 29. Khôi phục & làm mượt Smart Case đang gõ, sửa con trỏ bong bóng dịch & tự cách sau Ghost `Tab` (`v0.0.22`, `2026-12-28`)

1. **Khôi phục & tăng độ mượt Smart Case từ/câu đang gõ (`hook.rs`, `smart_case.rs`, `KeyboardTap.swift`, `RustBridge.swift`):**
   - Gỡ rào chắn `is_shift_a` vốn vô tình khóa mất nhánh `find_smart_case_range` khi mặc định đổi sang `ctrl_shift_a` ở `v0.0.21`. Thứ tự mới trên mọi phím tắt: `cycle_armed` → có vùng chọn → mục tiêu từ/câu đang gõ (0 ms chờ copy) → fallback chọn văn bản.
   - Bổ sung `send_replace_typing_smooth` (Windows) & `replaceTypingSmooth` (macOS) dùng `minimal_char_diff` để chỉ sửa phần đuôi khác biệt (nâng trần fast-path lên `120` ký tự, 0 clipboard), tạm nhả `Ctrl`/`Shift`/`Alt` trước `VK_BACK` để không biến thành `Ctrl+Backspace`, rồi khôi phục phím còn giữ vật lý — con trỏ luôn nằm cuối từ/câu.
2. **Sửa con trỏ xoay vòng trên bong bóng dịch nhanh (`crates/zgo-windows/src/translate_overlay.rs`):**
   - Gán `hCursor: IDC_ARROW` cho `WNDCLASSW` và xử lý `WM_SETCURSOR` (`IDC_HAND` khi rê lên nút `Chép`/`Đọc`/`Ghim`/`×`, `IDC_ARROW` vùng còn lại, trả `LRESULT(1)`).
3. **Tự động thêm dấu cách khi nhấn `Tab` nhận từ gợi ý (`hook.rs`, `KeyboardTap.swift`, `index.html`):**
   - Khi nhấn `Tab` nhận trọn gợi ý (không áp dụng cho `Ctrl+Right`/`Option+Right` nhận từng từ), tự nối `' '` nếu `replacement` chưa kết thúc bằng khoảng trắng hoặc dấu mở (`/ \ ( [ { " '`), đồng thời giữ đúng `current_line` cho gợi ý kế tiếp.
- **Kiểm chứng (`v0.0.22`):**
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo xwin clippy` x64/arm64 `-- -D warnings`: **PASS (0 cảnh báo)**
  - `cargo test --workspace`: **PASS** (`zgo-clipboard` 4, `zgo-core` 11+49, `zgo-ffi` 15, `zgo-search` 5, `zgo-translate` 1+19, `zgo-ui` 7)
  - `node` check scripts `index.html`: **PASS**
  - `./scripts/build-macos.sh` + `codesign --verify --deep --strict dist/macos/zGo.app`: **PASS** (ký chứng chỉ cố định zGo)
  - `./scripts/build-windows.sh`: **PASS** (`zgo-x64.exe` **20 MB**, `zgo-arm64.exe` **17 MB**)
  - `python3 scripts/release_scan.py dist/macos/zGo.app dist/windows`: **PASS** (`exit=0`, `files=17`, `block=0`, `errors=0`, `warn=15`, `partial=2`)


---

## 30. Icon zGo dịch khi bôi đen, Ghost Inline không nền + độ trong suốt, Smart Case im lặng, bỏ dấu tự do `z`/`zz` & nghiên cứu OCR/Scanner (`v0.0.23`, `2026-12-29`)

1. **Icon zGo nổi khi bôi đen để dịch nhanh (`selection_translate_icon`, mặc định `true`):**
   - Bổ sung trường `selection_translate_icon` trong `crates/zgo-translate/src/config.rs`, `crates/zgo-ui/src/lib.rs`, `index.html` (`#sw-tr-sel-icon`), `state.rs`, `TranslateService.swift`.
   - Windows (`crates/zgo-windows/src/selection_icon.rs`): cửa sổ `28×28` DPI-scaled trên STA thread riêng (`MA_NOACTIVATE`), vẽ logo hình học zGo, debounce 120 ms, kiểm tra UIA `TextPattern` + `GetBoundingRectangles` (fallback lọc control chrome), tự ẩn 5s (tạm dừng khi hover).
   - macOS (`platforms/macos/Sources/SelectionIconController.swift`): `NSPanel` không kích hoạt `28×28`, kiểm tra AX selection/bounds (chặn ô mật khẩu và thanh tiêu đề), tự ẩn 5s (tạm dừng khi hover).
   - Định vị thông minh chống đè chữ: giữ vùng bảo vệ (`sel_rect` hoặc `band_rect ±14 px`), ưu tiên **dưới** khi kéo xuống, **trên** khi kéo lên, tự lật khi chạm biên màn hình; bấm icon dịch ngay bằng text đọc sẵn (không đè Clipboard khi có UIA/AX).
2. **Ghost Inline bỏ nền mặc định & thanh trượt độ trong suốt (`ghost_show_background: false`, `ghost_opacity: 65`):**
   - Thêm công tắc `#sw-ghost-bg` và thanh trượt `#range-ghost-opacity` (`15..=100%`) tại **Thông minh → Trợ lý** (`index.html`), phản ánh trực tiếp trên sandbox `.u456`.
   - Windows (`crates/zgo-windows/src/ghost_overlay.rs`): chuyển sang `UpdateLayeredWindow` premultiplied ARGB + DIBSection mask xám `ANTIALIASED_QUALITY` (gỡ `SetLayeredWindowAttributes` / `SetWindowRgn` — không còn nền hộp hay viền ClearType), tự vẽ khung bo góc SDF khi bật nền.
   - macOS (`GhostOverlayController.swift`): đặt nền/viền trong suốt hoàn toàn khi tắt nền, điều chỉnh alpha động theo `ghost_opacity`.
3. **Bỏ hiệu ứng quét highlight khi xoay Smart Case (`smart_case.rs`, `RustBridge.swift`):**
   - Xóa bỏ hoàn toàn `send_reselect_left` (Windows) và `postReselectLeft` (macOS).
   - Xoay HOA/thường/Hoa Đầu Từ diễn ra im lặng: dán lần đầu không bôi đen lại; lặp liên tiếp văn bản đơn dòng `<= 120` ký tự thay tại chỗ qua `minimal_char_diff` (hoặc thay nguyên tử `AXSelectedTextRange` rồi thu con trỏ về cuối trên macOS).
4. **Bỏ dấu tự do cho từ vô nghĩa & nhấn `z` 2 lần khôi phục phím gốc (`crates/zgo-core/src/session.rs`):**
   - Mở rộng `try_free_tone_compose` / `compose_raw_with_tone` không cấp phát heap (`[char; 7]`, kiểm tra byte O(1) `2..=7`, chặn `camelCase`, từ điển `english-common`/`keep-words`, `ng`+`i`/`e`/`ê`, `gh`/`ngh`+`a`/`o`/`u`, chỉ bật `w -> ư` trong `TelexW`), giữ nguyên bộ đệm `self.typing` để tiền tố tiếng Anh vẫn tự hoàn nguyên.
   - Thêm `strip_tone_only` + trạng thái `tone_stripped_state` + `raw_locked`: `Atus` → `Atú`, nhấn `z` lần 1 → `Atu`, nhấn `z` lần 2 → `Atus` (và VNI `Atu1` → `Atú` → `0`: `Atu` → `0`: `Atu1`, `banszz ` → `bans `, `vieetjzz ` → `vieetj `).
   - Thêm chốt thoát sớm không cấp phát trong `lookup_vn_override`.
5. **Báo cáo nghiên cứu OCR / Lens Overlay / Xuất Office / Document Scanner (`docs/OCR_SCANNER_RESEARCH.md`):**
   - So sánh toàn cảnh Apple Vision / WinRT OCR, `GreatV/oar-ocr` (PaddleOCR PP-OCRv5/v6 + RapidTable ONNX thuần Rust), `opendatalab/MinerU` 2.5 (Middle JSON, giấy phép Apache-2.0 có điều kiện), IBM `Docling` (MIT), `Marker`/`Surya`, `OverTranslate`, `Umi-OCR`, `NormCap`, `manga-image-translator`, và `ossappscollective/OSS-DocumentScanner` (MIT — chuyển thể perspective warp 8×8 DLT & 5 bộ lọc sang thuần Rust).
- **Kiểm chứng (`v0.0.23`):**
  - `cc -std=c99 -fsyntax-only -Wall -Wextra -Werror crates/zgo-ffi/include/zgo_ffi.h`: **PASS**
  - `node` check scripts `index.html`: **PASS**
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 cảnh báo)**
  - `cargo test --workspace`: **PASS** (`zgo-clipboard` 4, `zgo-core` 11+50, `zgo-ffi` 15, `zgo-search` 5, `zgo-translate` 1+19, `zgo-ui` 7)
  - `telex_test_suite.csv` (release): **`7,935/8,046 (98.6%) @ 5.48 µs/key`** (ngưỡng sanity `< 8.0 µs/key`, **PASS**)
  - `cargo xwin clippy` x64 & arm64 `-- -D warnings`: **PASS (0 cảnh báo)**
  - `./scripts/build-macos.sh && codesign --verify --deep --strict dist/macos/zGo.app`: **PASS** (ký chứng chỉ cố định zGo)
  - `./scripts/build-windows.sh`: **PASS** (`zgo-x64.exe` **20 MB**, `zgo-arm64.exe` **17 MB**)
  - `python3 scripts/release_scan.py dist/macos/zGo.app dist/windows`: **PASS** (`exit=0`, `files=17`, `block=0`, `errors=0`, `warn=15`, `partial=2`)


---

## 31. Tích hợp OCR & Document Scanner Studio Phase 1 MVP (`v0.0.24`, `2026-12-29`)

1. **Lõi thuần Rust `crates/zgo-ocr` (0 C `-sys`, 0 `tokio`/`reqwest`):**
   - CamScanner thuần Rust: homography `8×8` DLT (`perspective.rs`), `jdeskew` 2D FFT (`rustfft`), 5 bộ lọc (Gốc / Magic Color / Clean Doc / Sauvola BW / Xám in), dò 4 góc (`quad_detect.rs`), tách đôi trang sách (`spread_split.rs`).
   - Đọc & xuất giữ bố cục: `pdf_oxide` (`default-features=false`) đọc PDF số tiếng Việt + bbox, `lopdf` phát hiện chữ ký số `/Sig`/`/ByteRange` (chặn ghi đè), `pdf-writer` tạo Searchable PDF (`3 Tr` + `/ToUnicode` UTF-16BE), OOXML thuần Rust xuất `.docx`, `.md`, bảng `.xlsx` (`rust_xlsxwriter`).
   - AI Extraction → Excel 3 Sheet: 5 mẫu VN, bộ tách `lopdf` giữ `open_table_state`, multimodal request planner (Gemini, Claude, OpenAI-compat, Local VLM loopback), SAP-lite JSON repair & verifier số tiền/MST/ngày VN, `checkpoint.jsonl`, `export_extraction_xlsx_3sheet` (`Tong_Hop` `=SUMIF`/`Chenh_Lech`/`=SUM` + Conditional Formatting `#FEF3C7`/`#FEE2E2`, `Chi_Tiet`, `Nhat_Ky_Kiem_Tra`).
   - Bảo mật ToS 2026: fail-closed `PrivacyMode::LocalOnly` trong lõi Rust; read-only CLI Agent bridge (`claude -p`, `gemini -p`, `codex exec`, `opencode run`) qua `argv` trực tiếp trong thư mục tạm cô lập (0 cào token, 0 cờ `--yolo`).
2. **Hợp đồng FFI & Host Windows/macOS:**
   - `crates/zgo-ffi/src/ocr.rs` & `include/zgo_ffi.h`: 18 hàm `zgo_ocr_*` (`unsafe extern "C"`, `catch_unwind`, `// SAFETY:`), khớp 1:1.
   - Windows (`crates/zgo-windows`): thêm `scanner_service.rs`, `Data_Pdf` rasterize, OCR bbox `vi-VN`, `WinHttpTransport` receive timeout `180s`, `WindowMode::Scanner`, `with_drag_drop_handler`, `zgo-local` custom protocol, `IFileOpenDialog`/`IFileSaveDialog`, `scanner_hotkey = "alt_shift_s"`, inline `capture_ocr_result`.
   - macOS (`platforms/macos`): sửa `vi-VN` trong `CaptureService.swift`, thêm `OcrService.swift` (`PDFKit`/`Vision` + `NSLock` + PDF→PNG cho `local_vlm`/`cli:codex` + HTTP `compileSchema`), `SecretStore.swift` (`0600`), `HttpTransport.swift` (`180s`), `DropAwareWebView`, `scannerSlot`, `WKURLSchemeHandler` `zgo-local://`, thay `allowedFileTypes` bằng `allowedContentTypes` (0 cảnh báo Swift).
3. **Giao diện `scanner.html` & Chrome DevTools Visual QA (Hallmark + Impeccable):**
   - Cửa sổ độc lập 3 cột (`1080×700`, min `840×540`), kính lúp 3×, vùng bỏ qua, lens overlay, công tắc `Cục bộ 100%` ↔ `AI Tăng cường`, phím tắt (`Ctrl/Cmd+O`, `Ctrl/Cmd+Enter`, `R`, `+`/`-`, `Esc`), handoff 1 chạm với `capture.html`, nút topbar `compact.html`, hotkey `index.html`.
   - Visual QA phát hiện & sửa triệt để: `.stage-empty[hidden] { display: none; }`, `notice-bar` đè header, cân đối lưới 5 bộ lọc, rút gọn tab (`Quét & Lọc` / `Xuất tệp` / `Trích xuất`) & dock (`378/378` ở `840×540`), `accent-color` checkbox, SVG strokes đọc CSS tokens sống, bỏ khoảng trống ngoặc `Xóa vùng bỏ qua (0)`, `name`/`aria-label` (0 console message), tránh dock che đáy ảnh, `nowrap` bảng xem trước. `compact.html` `380×444` giữ `scrollHeight 442` (0 scroll dọc).
- **Kiểm chứng (`v0.0.24`):**
  - `cc -std=c99 -fsyntax-only -Wall -Wextra -Werror crates/zgo-ffi/include/zgo_ffi.h`: **PASS**
  - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 cảnh báo)**
  - `cargo test --workspace` & `cargo test --workspace --locked`: **123/123 PASS** (`zgo-clipboard` 4, `zgo-core` 11+50, `zgo-ffi` 16, `zgo-ocr` 2+3+4, `zgo-search` 5, `zgo-translate` 1+19, `zgo-ui` 8)
  - `node` JS syntax check (`scanner.html`, `compact.html`, `capture.html`, `index.html`): **4/4 PASS**
  - `cargo xwin clippy` x64 & arm64 `-- -D warnings`: **PASS (0 cảnh báo)**
  - `./scripts/build-windows.sh`: **PASS** (`zgo-x64.exe` **37.99 MiB** / `39,830,528` B, `zgo-arm64.exe` **32.00 MiB** / `33,550,848` B; cả hai `Subsystem=2`, `vcruntime140.dll=False`)
  - `ZGO_REQUIRE_FIXED_SIGNATURE=1 ./scripts/build-macos.sh` + `codesign --verify --deep --strict -R=...`: **PASS** (`dist/macos/zGo.app` **61M**, 0 Swift warnings)
  - Round-trip C-ABI + Apple `PDFKit`: `PDFKIT_VI_OK=true` (`Cộng hòa Xã hội Chủ nghĩa Việt Nam | Tổng thanh toán: 14.418.000 đ`), `.docx` ZIP 5 entry giữ nguyên UTF-8 tiếng Việt, `.xlsx` ZIP hợp lệ (`Tong_Hop` + `Nhat_Ky_Kiem_Tra`, và `Chi_Tiet` trong `export_and_extract_tests`)
  - `python3 scripts/release_scan.py dist/macos/zGo.app dist/windows`: **PASS** (`exit=0`, `files=18`, `block=0`, `errors=0`, `warn=15`, `partial=2`)

---

## 32. Sửa gõ ở thanh địa chỉ & AutoCAD, bẫy log chẩn đoán (`v0.0.25`, `2027-01-02`)

1. **Thanh địa chỉ trình duyệt (`hhoa`, `pphan`):** gợi ý đang bôi đen nuốt Backspace đầu tiên. `address_bar_steps` (`crates/zgo-core/src/inject.rs`) gõ ký tự đệm rồi xóa thêm một lần, gửi trong một đợt.
2. **AutoCAD:** chỉ chuyển ngôn ngữ khi ngữ cảnh đổi (`cad_language_change`), ô nhập chữ thắng tên lệnh, nhận thêm mọi lớp ô nhập có chữ `edit`. Trình sửa chữ tại chỗ có thể vẫn chưa nhận ra: cần log `cad_focus`.
3. **Ô chat web (mất chữ, dính từ):** **chưa có nguyên nhân xác nhận.** Đã bịt một lỗ hổng thật (phím vượt hàng đợi khi phiên gõ bận, sự kiện `missed`), cần log để kết luận.
4. **Bẫy log:** cargo feature `trace`, `scripts/build-windows-trace.sh HOST:PORT`, `tools/trace_receiver.py`. **OTA `v0.0.25` chỉ có `zgo-x64.exe` và là bản chẩn đoán** (chủ dự án yêu cầu); khi có lệnh thì gỡ bản này hoặc phát hành bản mới không có `trace`.
- **Kiểm chứng:** `cargo fmt`, `clippy` workspace, `cargo test --workspace`, `cargo xwin clippy` x64 có và không có `trace`: **PASS**; `release_scan.py dist/windows` `exit=0`; hai tệp phát hành không chứa chuỗi của bộ ghi. **Chưa gõ thử trên Windows thật; chưa build lại macOS.**

---

## 33. Sửa theo log gõ thật: AutoCAD & chữ chớp (`v0.0.26`, `2027-01-02`)

1. **Log `v0.0.25`:** ô chat web và thanh địa chỉ không có lỗi nào ở các lần đối chiếu đọc được. Lỗi nằm ở AutoCAD.
2. **Ô thuộc tính (ATT):** thay chữ trực tiếp trong ô, bỏ `WM_PASTE`. **Khung WPF trong AutoCAD:** bỏ clipboard, dùng phím Unicode (nếu ra `?` thì phải quay lại clipboard).
3. **Ngôn ngữ AutoCAD:** ô lệnh cạnh con trỏ không còn bật tiếng Việt; sửa chữ trên bản vẽ giữ tiếng Việt khi cửa sổ "Text Formatting" còn hiện (chưa rõ có hiện khi dùng ribbon).
4. **Trình duyệt:** xóa và gõ lại trong một đợt để bớt chớp. Excel vốn đã gửi một đợt, **chưa có cách sửa**.
- **Kiểm chứng:** `cargo fmt`, `clippy` workspace, `cargo test --workspace`, `cargo xwin clippy` x64 có và không có `trace`: **PASS**. **Chưa gõ thử trên Windows thật; chưa build lại macOS.**
- **OTA `v0.0.26`:** đã công khai, chỉ có `zgo-x64.exe` và là bản chẩn đoán (chủ dự án yêu cầu); gỡ hoặc thay bằng bản không có `trace` khi có lệnh.

---

## 34. Sửa theo log `v0.0.26` (`v0.0.27`, `2027-01-02`)

1. **Log `v0.0.26`:** ô thuộc tính lớp `Edit`, khung WPF, ô lệnh và thanh địa chỉ đều đúng. Còn lỗi ở trình sửa chữ trên bản vẽ khi gõ nhanh.
2. **Vùng vẽ AutoCAD (`Afx:`, cửa sổ Unicode):** chuyển từ clipboard sang phím Unicode. Nếu ra `?` thì phải quay lại clipboard.
3. **Trình sửa khối ATT (`RichEdit20A`):** vẫn dùng clipboard (khoảng 76 ms, không sai chữ); lớp ANSI nên chưa có đường nhanh hơn an toàn.
4. **Gõ chữ:** `thwur`/`thwus` ra `thử`/`thứ`; `terr` giữ `ter`. **Terminal:** mặc định tiếng Anh mỗi lần chuyển vào.
- **Kiểm chứng:** `cargo fmt`, `clippy` workspace, 130 test, `cargo xwin clippy` x64 có và không có `trace`: **PASS**. **Chưa gõ thử trên Windows thật; chưa build lại macOS.**
- **OTA `v0.0.27`:** đã công khai, chỉ có `zgo-x64.exe` và là bản chẩn đoán (chủ dự án yêu cầu); gỡ hoặc thay bằng bản không có `trace` khi có lệnh.

## 35. Bản thường thay các bản chẩn đoán (`v0.0.28`, `2027-01-02`)

1. **Log `v0.0.27`:** trình sửa chữ trên bản vẽ, khung trợ lý và ô lệnh không sai chữ. Ô sửa khối ATT (`RichEdit20A`) vẫn sai khi gõ nhanh (`tốốc`) và AutoCAD báo lỗi clipboard; nhận định "không sai chữ" ở mục 34 là sai.
2. **Ô ATT:** `zgo_core::paste_in_order` chờ con trỏ của ô xác nhận phím vừa gõ, Backspace và lần dán, rồi mới ghi clipboard lần sau; chờ clipboard được đóng trước khi gửi `Ctrl+V`.
3. **Ô lệnh không tự về tiếng Anh:** khung WPF có con trỏ nhập giờ là ô nhập chữ (tự bật tiếng Việt), rời khung thì về tiếng Anh.
4. **CI:** sửa hai lỗi clippy `bool::then` ở `zgo-ocr`.
- **Kiểm chứng:** `cargo fmt`, `clippy` workspace, 133 test, `cargo xwin clippy` x64, build Windows x64/arm64 và macOS: **PASS**. **Chưa gõ thử trên Windows thật.**
- **Phát hành:** đã công khai cho Windows x64/arm64 và macOS, không có `trace` (kiểm tra bằng chuỗi nhận biết, có đối chứng `v0.0.27`); CI đạt cả ba hệ điều hành. Đã xóa bản phát hành và tag `v0.0.25`–`v0.0.27`; đã cài lên máy Mac phát triển. Chỉ tạo lại bản ghi log khi có yêu cầu.
