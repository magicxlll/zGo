# zGo v2 — Project Memory & Engineering Log

---

## 1. Bối cảnh & Bài học từ v0.1 (`archive/v0.1-tsf`)

Phiên bản v0.1 (TSF COM DLL `zgo_tsf.dll` lưu nguyên trạng tại nhánh [`archive/v0.1-tsf`](https://github.com/magicxlll/zGo/tree/archive/v0.1-tsf)) gặp 4 lỗi gốc rễ khiến gõ không hoạt động và treo máy trên Windows 11:
1. `panic = "abort"` kết hợp `RefCell::borrow_mut()` không có `catch_unwind` trong DLL in-process → callback TSF lồng nhau làm sập/treo app chủ.
2. Named Pipe blocking đồng bộ trên UI thread của TSF (`send_pipe_command`).
3. Truyền nhầm `client_id` làm `edit_cookie` ngoài `ITfEditSession`.
4. Cài đè DLL đang bị khóa trong bộ nhớ và thiếu US substitute layout.

**Quyết định kiến trúc v2 (đã xác nhận & triển khai):**
- Đập đi làm lại sạch trên `main` theo kiến trúc **1 file Windows portable (`WH_KEYBOARD_LL` + `SendInput`, 0 nạp DLL vào Explorer)** + **macOS Swift native (`CGEventTap` + `WKWebView`)**.
- Tái sử dụng trực tiếp lõi Rust đã kiểm chứng **`ngosen-bamboo`** (`ngosen/ngosen`, rev `644bd81247ac061d266f2b3eec988d3f783fac91`, `edition = "2024"`, `GPL-3.0-or-later`).
- Giao diện tối giản Dark / Light ngoại tuyến dùng chung cho cả hai nền tảng (`crates/zgo-ui/assets/index.html`).

---

## 2. Cấu trúc `zGo v2`

| Thành phần | Đường dẫn | Vai trò |
| :--- | :--- | :--- |
| **Lõi Rust OS-agnostic** | `crates/zgo-core/` | Bọc `ngosen-bamboo`, nhúng tĩnh `english-common.txt` (88k dòng) & `keep-words.txt` (56k dòng) qua `OnceLock<Lists>`, minimal diff, Cứu chữ, Toggle raw/composed, Macro, ConvertText, `AppConfig` atomic save. |
| **Giao diện dùng chung** | `crates/zgo-ui/` | 1 file HTML tự chứa offline (inline CSS/JS/SVG `stroke-width="1.75"`), khóa tokens Light/Dark (*Tactile Ink & Warm Paper*), 5 trang (**Gõ chữ**, **Thông minh**, **Gõ tắt**, **Ứng dụng**, **Kiểm tra**), Live Typing Sandbox, IPC `UiCommand`/`UiSnapshot`. |
| **C-ABI cho macOS** | `crates/zgo-ffi/` | `staticlib` + `rlib` + `include/zgo_ffi.h` (13 hàm C99 bọc `catch_unwind`, null/UTF-8 check, `// SAFETY:`). |
| **Windows Portable** | `crates/zgo-windows/` | `zgo.exe` (`#![windows_subsystem = "windows"]`, `+crt-static`, PerMonitorV2 DPI + ComCtl32v6 manifest + 3 icons nhúng qua `build.rs` không cần `rc.exe`/`mt.exe`), 4 luồng tách biệt (`sender`, `config-saver`, `hook`, `focus`) + Win32 Tray `V`/`E` + WebView2 Settings on-demand. |
| **macOS Native** | `platforms/macos/` | Swift thuần (`CGEventTap`, `AXUIElementSetMessagingTimeout(0.1)`, `NSStatusItem` `V`/`E`, `WKWebView`, ad-hoc signed). |
| **Thiết kế & Tài sản** | `docs/design/`, `assets/` | `PHILOSOPHY.md`, `DESIGN.md`, `zgo-poster.png`, `zgo-logo.svg`, `zgo-icon.png`, `zgo.ico`, `tray-v.ico`, `tray-e.ico`, từ điển offline. |
| **Build & CI** | `scripts/`, `.github/workflows/` | `build-windows.sh`, `build-macos.sh`, `ci.yml`, `release.yml`. |

---

## 3. Kết quả Kiểm chứng Mới nhất (`2026-12-25`)

- **Rust Gates:**
  - `cargo fmt --check`: **PASS**
  - `cargo clippy --workspace --all-targets -- -D warnings`: **PASS (0 warnings)**
  - `cargo test --workspace`: **21/21 tests PASS** (`zgo-core` 12, `zgo-ffi` 4, `zgo-ui` 5)
  - Corpus `telex_test_suite.csv` (8.046 ca / 65.811 phím): **7.961/8.046 (98.9%)**, độ trễ release **`4.84 µs/key`**
  - `cc -std=c99 -fsyntax-only -Wall -Wextra -Werror crates/zgo-ffi/include/zgo_ffi.h`: **PASS**
- **Windows Artifacts (`dist/windows/`, cross-built bằng `cargo-xwin`):**
  - `zgo-x64.exe`: **4.569.600 bytes (~4.4 MB)**, PE `machine=0x8664`, `Subsystem=2 (WINDOWS_GUI)`, **0** `vcruntime140.dll`/`MSVCP140.dll`/`ucrtbase`, `14` `RT_ICON` / `3` `RT_GROUP_ICON` / `1` `RT_MANIFEST` (xác minh bằng REA `inspect_pe_imports` + `inspect_pe_resources`).
  - `zgo-arm64.exe`: **4.244.480 bytes (~4.0 MB)**, PE `machine=0xaa64`, `Subsystem=2 (WINDOWS_GUI)`.
  - `README-TEST.txt`: hướng dẫn chạy test nhanh tiếng Việt.
- **macOS Artifact (`dist/macos/`):**
  - `zGo.app`: Mach-O 64-bit `arm64` (~5.3 MB), chỉ liên kết framework hệ thống (`AppKit`, `WebKit`, `ApplicationServices`, `Carbon`, `CoreGraphics`, `Foundation`), `codesign --verify`: `valid on disk`.
- **Visual QA & Anti-AI-Slop (Chrome DevTools MCP, độc lập 2 vòng):**
  - Verdict cuối: **PASS — 5.0/5 trên cả 6 trục Hallmark**, **0** lỗi console, **0** tràn ngang ở `840×580` và `520×580` (Light & Dark, 5/5 tab), tương phản WCAG AA/AAA PASS 100%, 0 emoji / gradient tím / shadow nặng / Inter / fake chrome.
  - Đã sửa toàn bộ 10 điểm phát hiện từ vòng 1 (2 `MAJOR`: `[hidden]` trên `#toast-undo`, placeholder `#macro-trigger`; 8 `MINOR`: `.method-hint`, `VIQR` full width, custom `<select>` chevron, `.app-chip-x` 24×24, mock warning, mobile header 32px, copy About, `aria-labelledby`/`aria-hidden`).

---

## 4. Lưu ý Khi Test Thực Tế & Tiếp Theo
- **Windows:** Copy `dist/windows/zgo-x64.exe` (hoặc `zgo-arm64.exe`) sang máy Windows 10/11 và chạy trực tiếp; chưa kiểm thử runtime thực tế trên phần cứng Windows tại phiên dev macOS này (nếu máy thiếu WebView2 Runtime, app sẽ báo hộp thoại nhẹ nhàng nhưng khay hệ thống & gõ phím vẫn chạy bình thường).
- **macOS:** Lần đầu mở `dist/macos/zGo.app` cần cấp quyền **Accessibility** trong *System Settings → Privacy & Security → Accessibility*.
- **Git & Backup:** Nhánh `archive/v0.1-tsf` đã push lên `origin`; `xkey/` và `dist/` luôn nằm trong `.gitignore`.
