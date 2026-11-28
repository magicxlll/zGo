# zGo — Project Memory & Engineering Log

---

## 1. RULES BẮT BUỘC TUÂN THEO KHI CODE DỰ ÁN

> **CẢNH BÁO:** Mọi phiên làm việc, thay đổi mã nguồn hoặc debug đều phải tuân thủ tuyệt đối các quy tắc dưới đây trước khi viết code hoặc commit.

1. **Đầu tư ngay TSF COM DLL đa kiến trúc (`x64` / `x86` / `ARM64`)**:
   - Cung cấp trải nghiệm composition gạch chân gốc của Windows Text Services Framework (`ITfTextInputProcessorEx`).
   - Hỗ trợ đầy đủ cả 3 target: `x86_64-pc-windows-msvc`, `i686-pc-windows-msvc`, `aarch64-pc-windows-msvc`.
2. **Ngôn ngữ Rust & Kỷ luật Cô lập Tiến trình**:
   - Toàn bộ workspace viết bằng **Rust**.
   - `crates/zgo-core` thuần OS-agnostic, zero-allocation trên hot path, không kéo dependency Win32/HTTP/UI.
   - `crates/zgo-tsf` (`zgo_tsf.dll`) là COM In-Process Server chạy trong mọi tiến trình đích (kể cả Admin và AppContainer): **CẤM TUYỆT ĐỐI** nhúng `tokio`, `reqwest`, TLS, hoặc WebView2 vào DLL.
   - Trong `ITfKeyEventSink::OnTestKeyDown` chỉ dùng chế độ **dry-run (`peek`)** — tuyệt đối không mutate buffer trước `OnKeyDown`.
   - Từ điển kiểm tra chính tả biên dịch tĩnh thành **FST** nhúng trong binary (`include_bytes!`) để hoạt động an toàn trong **AppContainer** (`S-1-15-2-1`).
3. **Chính sách 0 Chi phí (Zero-Cost / Không ký số có phí)**:
   - Không phụ thuộc chứng chỉ ký số thương mại (EV/Trusted Signing) hay dịch vụ đám mây trả phí.
   - Đóng gói và phân phối miễn phí qua GitHub Actions, Inno Setup/WiX, GitHub Releases, WinGet/Scoop.
   - Không bao giờ commit secrets, `.pfx`, `.key`, hoặc API key plaintext. Key BYOK trên Windows bắt buộc mã hóa bằng **DPAPI (`CryptProtectData`)**.
4. **Dịch thuật Lai (Free Web + BYOK)**:
   - Kết hợp 3 endpoint web miễn phí (Google Translate, Tencent TranSmart, Volcano Engine) làm tầng mặc định 0 chi phí và cho phép bổ sung **BYOK** (**Groq**, **OpenAI / OpenAI-Compatible**, **Gemini**).
   - Toàn bộ HTTP/TLS, UIA selection capture, `GetClipboardSequenceNumber()` fallback và Floating Overlay (`WS_EX_NOACTIVATE`) phải chạy ở tiến trình riêng `zgo-host.exe`, tách khỏi `zgo-tsf.dll`.
5. **Kiểm chứng & Chất lượng Ngôn ngữ học**:
   - Mọi chỉnh sửa `zgo-core` phải chạy test hồi quy đối chứng `telex_test_suite.csv` (8.046 ca) và giữ độ trễ keystroke `< 1.5 µs/phím`.
   - Không được sửa/giảm ngưỡng test để làm xanh CI.
6. **Quy trình Memory & Sao lưu Git sau mỗi lần Debug**:
   - **Sau mỗi lần debug:** Bắt buộc cập nhật [`MEMORY.md`](MEMORY.md) với tình trạng mới nhất, nguyên nhân gốc rễ, thay đổi đã làm và kết quả kiểm thử.
   - **Sao lưu định kỳ lên Git:** Ngay sau khi cập nhật `MEMORY.md`, bắt buộc `git commit` với thông điệp ghi rõ thông tin bản debug và `git push origin main` lên `https://github.com/magicxlll/zGo.git`.
   - Không bao giờ add thư mục tham chiếu `xkey/` vào git của `zGo`.

---

## 2. Mục tiêu & Thương hiệu Dự án

- **Tên thương hiệu:** **zGo**
- **Sứ mệnh:** Xây dựng bộ gõ tiếng Việt thế hệ mới kiêm công cụ dịch thuật tại chỗ cho Windows (lấy cảm hứng kiến trúc và chuẩn chất lượng ngôn ngữ học từ XKey trên macOS), đạt hiệu năng cấp vi giây, gõ composition gốc mượt mà trên mọi ứng dụng (bao gồm Win11 AppContainer & Admin apps mà không cần ký số trả phí), hỗ trợ đa kiểu gõ (Telex, VNI, Simple Telex 1/2, Adaptive), đa bảng mã và dịch thuật lai Free + BYOK.
- **Kênh sao lưu Git chính thức:** `https://github.com/magicxlll/zGo.git` (branch `main`).

---

## 3. Đường dẫn Tài liệu Spec, Plan & Tham chiếu

| Tài liệu / Thư mục | Đường dẫn | Vai trò |
| :--- | :--- | :--- |
| **Đặc tả Kiến trúc & Lộ trình Windows (Spec chính)** | [`docs/specs/zgo_windows_architecture_spec.md`](docs/specs/zgo_windows_architecture_spec.md) | Thiết kế chi tiết 4 crates, TSF COM DLL x64/x86/ARM64, Dịch thuật lai & 4 Milestones |
| **Báo cáo Phân tích REA & Tính khả thi từ XKey** | [`docs/specs/xkey_rea_windows_feasibility.md`](docs/specs/xkey_rea_windows_feasibility.md) | Bằng chứng REA trên `XKey.dmg`, giải phẫu engine XKey & ánh xạ macOS → Windows |
| **Rules dự án cho Agent** | [`AGENTS.md`](AGENTS.md) | Quy tắc tự động nạp theo workspace |
| **Script kiểm tra build đa kiến trúc** | [`scripts/check-windows.sh`](scripts/check-windows.sh) | Chạy `cargo test` + cross-build Windows MSVC `x64`/`x86`/`ARM64` từ macOS |
| **CI Workflow ($0)** | [`.github/workflows/ci.yml`](.github/workflows/ci.yml) | GitHub Actions CI tự động chạy test workspace & build Windows `x64`/`x86`/`ARM64` |
| **Kho tham chiếu XKey (macOS)** | `xkey/` *(gitignored)* | Mã nguồn gốc `xmannv/xkey` dùng để đối chiếu thuật toán & `telex_test_suite.csv` |

---

## 4. Môi trường Build & Lệnh Kiểm chứng

- **Toolchain đã xác minh trên máy dev (macOS ARM64):**
  - `rustc 1.97.0 (2d8144b78 2026-07-07)` / `cargo 1.97.0 (c980f4866 2026-06-30)` (`stable` trong [`rust-toolchain.toml`](rust-toolchain.toml))
  - `cargo-xwin 0.23.1` + `rust-lld` (`llvm-tools`) + cache CRT/Windows SDK cho cả `x86_64`, `x86`, `aarch64` tại `~/Library/Caches/cargo-xwin/xwin/`
  - **Targets đã cài:** `aarch64-apple-darwin`, `x86_64-pc-windows-msvc`, `i686-pc-windows-msvc`, `aarch64-pc-windows-msvc`
  - **PATH cần thiết:** `export PATH="$HOME/.cargo/bin:$PATH"`
- **Lệnh kiểm chứng nhanh:**
  - Native unit tests: `cargo test --workspace`
  - Windows cross-compile build (3 kiến trúc `zgo-tsf.dll` + `zgo-host.exe`): `./scripts/check-windows.sh`

---

## 5. Tình trạng Mới nhất & Ngữ cảnh Hiện tại

- **Giai đoạn hiện tại:** Hoàn tất **Milestone 3 (`zgo-translate` + `zgo-host`)** (**Milestone 1, 2 & 3 DONE** → sẵn sàng **Milestone 4: App Rules, SmartSwitch & Đóng gói $0**).
- **Trạng thái các thành phần:**
  - Đã bật `.github/workflows/ci.yml` và lưu token GitHub (scope `repo, workflow`) bảo mật ngoài workspace (`~/.config/zgo/git-credentials`, `chmod 600`).
  - Đã hoàn thiện `crates/zgo-core` (Milestone 1 — corpus `transform` **401/401**, `keep_as_typed` **359/362**, `restore_raw` **6203/7217**, `cancel_keep_composed` **66/66**; `--release` latency **`0.271 µs/keystroke`**).
  - Đã hoàn thiện `crates/zgo-tsf` (Milestone 2 — COM TSF DLL 3 kiến trúc `423K` x64 / `386K` x86 / `396K` ARM64, export 4 hàm COM chuẩn không `@N`, 0 import mạng/UI, đã thay `AtomicU32::fetch_update` deprecated bằng `saturating_dec` `compare_exchange_weak` cho `windows-latest` CI).
  - Đã hoàn thiện `crates/zgo-translate` (Milestone 3):
    - `types.rs` / `prompt.rs`: `TonePreset` (`Natural`, `TechnicalIt`, `FormalEmail`), `GlossaryEntry`, `build_system_prompt`, `preserve_case`.
    - `providers/free_web.rs`: 3 provider miễn phí (`GoogleFreeProvider`, `TencentTransmartProvider`, `VolcanoEngineProvider` — timeout 5s).
    - `providers/byok.rs`: 3 provider BYOK (`GroqByokProvider`, `OpenAiByokProvider` hỗ trợ custom `base_url`/Ollama/LM Studio, `GeminiByokProvider` truyền key độc quyền qua header `x-goog-api-key` — timeout 10s).
    - `engine.rs`: `HybridTranslationEngine` sắp xếp theo priority, tự fallback khi `429`/timeout/lỗi mạng/thiếu key, và **LRU cache 256 mục**.
    - Platform-split TLS trong `Cargo.toml`: `rustls-tls` trên Unix/CI + Windows SChannel `native-tls` trên Windows (0 phụ thuộc C/OpenSSL, biên dịch chéo mượt qua `cargo-xwin`).
  - Đã hoàn thiện `crates/zgo-host` (Milestone 3):
    - `config.rs`: `HostConfig` lưu nguyên tử không chứa bất kỳ API key nào.
    - `vault.rs` + `win/dpapi.rs`: `KeyVault` chuẩn `ApiKeyLookup`, mã hóa BYOK key qua **Windows DPAPI** (`CryptProtectData`/`CryptUnprotectData`), `Debug` ẩn bí mật `[REDACTED]`.
    - `capture.rs` + `win/uia_capture.rs`: pipeline 3 tầng (`UIA TextPattern::GetSelection` → `Ctrl+C` + poll `GetClipboardSequenceNumber()` mỗi `5 ms` tối đa `150 ms` kèm khôi phục clipboard → `UIA ValuePattern`) + thay thế văn bản qua clipboard & `SendInput`.
    - `overlay_model.rs` + `win/overlay.rs` + `win/tray.rs` + `win/ipc_server.rs` + `daemon.rs`: Floating Overlay `WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW` + DWM Acrylic backdrop, System Tray, Shared Memory Publisher + Named Pipe Server với SDDL cấp quyền AppContainer `S-1-15-2-1`.
  - **Kết quả kiểm chứng Milestone 3 sau bản sửa cuối:**
    - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, và `cargo xwin clippy -p zgo-tsf -p zgo-host --target x86_64-pc-windows-msvc -- -D warnings`: **PASS (0 warnings)**.
    - `cargo test --workspace`: **28/28 tests PASS** (`zgo-core` 10, `zgo-translate` 2 unit + 3 HTTP mock integration, `zgo-tsf` 1 unit + 7 controller/IPC integration, `zgo-host` 5 integration).
    - **Biên dịch chéo Windows MSVC (`cargo-xwin` + `rust-lld`) bản `--release`:**
      - `zgo_tsf.dll`: `x86_64` = **423 KB**, `i686` = **386 KB**, `aarch64` = **396 KB** (đủ 4 COM exports, 0 import mạng/UI).
      - `zgo-host.exe`: `x86_64` = **1.9 MB**, `aarch64` = **1.8 MB**.
- **Nhiệm vụ tiếp theo (Milestone 4 — App Rules, SmartSwitch & Đóng gói $0):**
  1. SmartSwitch theo `.exe` (WinEventHook `EVENT_SYSTEM_FOREGROUND`), App/Window Title & UIA ControlType Rules tự động chọn Composition/DirectCommit hoặc tắt tiếng Việt.
  2. Settings UI hoàn chỉnh + script đóng gói Inno Setup (x64/ARM64/x86 WoW64 + ACL `S-1-15-2-1`), GitHub Actions Release workflow, manifest WinGet/Scoop ($0).

---

## 6. Nhật ký Debug & Sao lưu (Debug Log)

| Thời gian | Commit | Hạng mục / Bản Debug | Nguyên nhân & Thay đổi chính | Kết quả Kiểm chứng |
| :--- | :--- | :--- | :--- | :--- |
| 2026-11-28 | `initial-setup` | Khởi tạo dự án **zGo**, debug `cargo-xwin` (`x86` SDK), `clippy` & GitHub `workflow` scope | Bổ sung `--xwin-arch x86_64,x86,aarch64` vào `scripts/check-windows.sh` (dùng `rust-lld`); thay manual `Default` bằng `#[derive(Default)]` cho `TsfKeyRouter`; chuyển `.github/workflows/ci.yml` sang `docs/ci/ci.yml` do token `gh` hiện tại chưa có scope `workflow`. | `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace` (3/3 pass), `./scripts/check-windows.sh` build thành công `zgo_tsf.dll` (`x64`/`x86`/`ARM64`) & `zgo-host.exe` (`x64`/`ARM64`), push `origin/main` thành công. |
| 2026-11-28 | `686cf29` | Bảo mật token GitHub & bật CI + tải từ điển/corpus | Lưu token GitHub (scope `repo, workflow`) vào `~/.config/zgo/git-credentials` (`chmod 600`) cấu hình local git credential helper; chuyển `docs/ci/ci.yml` → `.github/workflows/ci.yml`; tải `vi-DauMoi.dic`, `vi-DauCu.dic` & `telex_test_suite.csv`. | `git push origin main` thành công kèm workflow `.github/workflows/ci.yml`. |
| 2026-11-28 | `02e46cd` | Hoàn tất **Milestone 1 (`zgo-core`)** & debug corpus regression / macro / orthography | Sửa 4 nguyên nhân gốc: (1) `process_word_break` reset `hook_state` trước khi trả về macro replacement (`"gv "` → `"giảng viên "`); (2) đồng bộ quy tắc `Dấu mới` cho `oa/oe/uy` theo `handleModernMark` và `vi-DauMoi.dic`; (3) miễn kiểm từ điển Hunspell cho chữ đơn có dấu & âm tiết mở CV có dấu mũ/móc hoặc phụ âm đầu thuần Việt (`transform` 355→399/401); (4) chuyển dấu trượt trên âm đệm `"gi"`/`"qu"` khi gõ tiếp nguyên âm (`"gisa"`→`"giá"`, `"qusy"`→`"quý"`, `transform` đạt 401/401); xử lý toàn bộ 8 cảnh báo `clippy -D warnings`. | `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace` (12/12 pass, `transform` 401/401, `keep_as_typed` 359/362, `restore_raw` 6203/7217, `cancel_keep_composed` 66/66), `--release` bench `0.271 µs/keystroke`, `./scripts/check-windows.sh` & release `zgo_tsf.dll` (`103K`/`92K`/`102K`) pass. |
| 2026-11-28 | `17e8cf8` | Hoàn tất **Milestone 2 (`zgo-tsf` COM TSF DLL + IPC)** & debug `windows 0.58` feature/ABI exports | Sửa thiếu features `Win32_Storage_FileSystem`, `Win32_System_Variant`, `Win32_System_IO` và crate root `windows-core = "0.58"` cho macro `#[implement]`; dùng `TfAnchor::TF_ANCHOR_END`, `ctx.GetStatus()` trả về `TS_STATUS`, `unsafe { self.cast() }` và struct init `TF_DISPLAYATTRIBUTE` chuẩn `clippy -D warnings`; tách `OnTestKeyDown` dry-run bất biến & thêm `zgo_tsf.def` tránh `@N` stdcall decoration trên `i686`. | `cargo fmt --check`, `cargo clippy -- -D warnings` (native + Windows), `cargo test --workspace` (19/19 pass), `./scripts/check-windows.sh` & kiểm tra PE 3 kiến trúc (`423K` x64 / `386K` x86 / `396K` ARM64, đủ 4 COM exports, 0 import mạng/UI). |
| 2026-11-28 | `m3-translate-host` | Hoàn tất **Milestone 3 (`zgo-translate` + `zgo-host`)**, sửa CI `windows-latest` & cross-compile TLS | Thay `AtomicU32::fetch_update` deprecated bằng `saturating_dec` (`compare_exchange_weak`) trong `zgo-tsf`; tách feature TLS (`rustls-tls` trên Unix, SChannel `native-tls` trên Windows tránh lỗi C `ring` `/imsvc` dưới `cargo-xwin`); triển khai 6 provider (3 Free Web + 3 BYOK, Gemini `x-goog-api-key` header) + LRU cache 256 mục; triển khai `zgo-host` (DPAPI `KeyVault`, 3-tier UIA/`GetClipboardSequenceNumber()`, Floating Overlay `WS_EX_NOACTIVATE`, Tray, AppContainer SHM/Pipe); sửa `InvalidateRect` (`Gdi`), `CreateNamedPipeW` `HANDLE`, và `Rc<WinRuntimeState>` (`clippy -D warnings`). | `cargo fmt --check`, `cargo clippy -- -D warnings` (native + Windows), `cargo test --workspace` (28/28 pass), `./scripts/check-windows.sh`, release `zgo_tsf.dll` (`423K`/`386K`/`396K`, 0 import mạng) & `zgo-host.exe` (`1.9M` x64 / `1.8M` ARM64). |
