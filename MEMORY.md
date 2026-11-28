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

- **Giai đoạn hiện tại:** Hoàn tất **Milestone 4 (App Rules, SmartSwitch, Settings UI & Đóng gói $0)** (**toàn bộ 4 Milestones M1–M4 DONE**).
- **Trạng thái các thành phần:**
  - Đã bật `.github/workflows/ci.yml` + `.github/workflows/release.yml` và lưu token GitHub (scope `repo, workflow`) bảo mật ngoài workspace (`~/.config/zgo/git-credentials`, `chmod 600`).
  - Đã hoàn thiện `crates/zgo-core` (Milestone 1 — corpus `transform` **401/401**, `keep_as_typed` **359/362**, `restore_raw` **6203/7217**, `cancel_keep_composed` **66/66**; `--release` latency **`0.271 µs/keystroke`**).
  - Đã hoàn thiện `crates/zgo-tsf` (Milestone 2 + mở rộng M4 — COM TSF DLL 3 kiến trúc `446K` x64 / `402K` x86 / `416K` ARM64, export chuẩn 4 hàm COM không `@N`, 0 import mạng/UI, hỗ trợ `AppRule`, `UiaControlKind`, `SharedConfigSnapshot` kèm `active_window_title`/`active_uia_control`, password safe-guard, và `OnTestKeyDown` dry-run bất biến).
  - Đã hoàn thiện `crates/zgo-translate` (Milestone 3): 3 Free Web + 3 BYOK (`Groq`/`OpenAI`/custom URL/`Gemini`) + LRU cache 256 mục + platform-split TLS (`rustls-tls` trên Unix, SChannel `native-tls` trên Windows).
  - Đã hoàn thiện `crates/zgo-host` (Milestone 3 + M4):
    - `rules.rs` + `config.rs` + `daemon.rs`: `SmartSwitchMap` (học & khôi phục trạng thái VN/EN + `InputMethod` theo `.exe`), `resolve_context` kết hợp user `AppRule` (`process_pattern` glob, `title_contains`, `uia_control_type`, `priority`) và rule mặc định (Windows Terminal, PowerShell, JetBrains IDEs, UIA `Terminal`, UIA `Password`), `export_sanitized_json`/`import_json` sạch secret.
    - `win/focus_watcher.rs`: `SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_OBJECT_FOCUS)` + `QueryFullProcessImageNameW` + `GetWindowTextW` + `IUIAutomation::GetFocusedElement()` (`CurrentIsPassword`/`CurrentControlType`).
    - `win/settings_ui.rs` + `win/tray.rs`: Cửa sổ Settings Win32 thuần (`0` chi phí/WebView2 bloat) chỉnh VN/EN, Input Method, Orthography, SmartSwitch, nhập BYOK API key mã hóa qua DPAPI `KeyVault`, và thêm nhanh rule `DirectCommit` cho app đang mở.
  - **Hạ tầng Đóng gói & Phân phối $0 (Milestone 4):**
    - [`installer/zgo.iss`](installer/zgo.iss): Script Inno Setup đa kiến trúc (`x64`/`ARM64` + `x86` WoW64), cấp ACL `S-1-15-2-1:(OI)(CI)RX`, đăng ký & gỡ bỏ sạch COM/TSF (`regsvr32 /s` và `/u /s`), tùy chọn Run startup.
    - [`.github/workflows/release.yml`](.github/workflows/release.yml): Release CI miễn phí trên tag `v*` build 3 DLL + 2 EXE, tạo portable `.zip`, biên dịch Inno Setup `zgo-setup-<ver>-windows.exe`, tạo `SHA256SUMS.txt` + `version.json` và phát hành GitHub Release.
    - [`packaging/winget/`](packaging/winget/) (`magicxlll.zGo*.yaml`) & [`packaging/scoop/zgo.json`](packaging/scoop/zgo.json) + [`LICENSE`](LICENSE) (MIT).
  - **Kết quả kiểm chứng Milestone 4 sau bản sửa cuối:**
    - `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, và `cargo xwin clippy` trên toàn bộ `x86_64`/`i686`/`aarch64` `-D warnings`: **PASS (0 warnings)**.
    - `cargo test --workspace`: **30/30 tests PASS** (`zgo-core` 10, `zgo-translate` 2 unit + 3 HTTP mock integration, `zgo-tsf` 1 unit + 8 controller/IPC/rules integration, `zgo-host` 6 integration).
    - `./scripts/check-windows.sh` & `--release` cross-build (`cargo-xwin`): `zgo_tsf.dll` (`446 KB` x64 / `402 KB` x86 / `416 KB` ARM64, đủ 4 COM exports, 0 import mạng/UI) & `zgo-host.exe` (`2.0 MB` x64 / `1.8 MB` ARM64).
    - Kiểm tra cú pháp `.github/workflows/release.yml`, `packaging/winget/*.yaml`, `packaging/scoop/zgo.json`, và các file tham chiếu trong `installer/zgo.iss`: **PASS**.

---

## 6. Nhật ký Debug & Sao lưu (Debug Log)

| Thời gian | Commit | Hạng mục / Bản Debug | Nguyên nhân & Thay đổi chính | Kết quả Kiểm chứng |
| :--- | :--- | :--- | :--- | :--- |
| 2026-11-28 | `initial-setup` | Khởi tạo dự án **zGo**, debug `cargo-xwin` (`x86` SDK), `clippy` & GitHub `workflow` scope | Bổ sung `--xwin-arch x86_64,x86,aarch64` vào `scripts/check-windows.sh` (dùng `rust-lld`); thay manual `Default` bằng `#[derive(Default)]` cho `TsfKeyRouter`; chuyển `.github/workflows/ci.yml` sang `docs/ci/ci.yml` do token `gh` hiện tại chưa có scope `workflow`. | `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace` (3/3 pass), `./scripts/check-windows.sh` build thành công `zgo_tsf.dll` (`x64`/`x86`/`ARM64`) & `zgo-host.exe` (`x64`/`ARM64`), push `origin/main` thành công. |
| 2026-11-28 | `686cf29` | Bảo mật token GitHub & bật CI + tải từ điển/corpus | Lưu token GitHub (scope `repo, workflow`) vào `~/.config/zgo/git-credentials` (`chmod 600`) cấu hình local git credential helper; chuyển `docs/ci/ci.yml` → `.github/workflows/ci.yml`; tải `vi-DauMoi.dic`, `vi-DauCu.dic` & `telex_test_suite.csv`. | `git push origin main` thành công kèm workflow `.github/workflows/ci.yml`. |
| 2026-11-28 | `02e46cd` | Hoàn tất **Milestone 1 (`zgo-core`)** & debug corpus regression / macro / orthography | Sửa 4 nguyên nhân gốc: (1) `process_word_break` reset `hook_state` trước khi trả về macro replacement (`"gv "` → `"giảng viên "`); (2) đồng bộ quy tắc `Dấu mới` cho `oa/oe/uy` theo `handleModernMark` và `vi-DauMoi.dic`; (3) miễn kiểm từ điển Hunspell cho chữ đơn có dấu & âm tiết mở CV có dấu mũ/móc hoặc phụ âm đầu thuần Việt (`transform` 355→399/401); (4) chuyển dấu trượt trên âm đệm `"gi"`/`"qu"` khi gõ tiếp nguyên âm (`"gisa"`→`"giá"`, `"qusy"`→`"quý"`, `transform` đạt 401/401); xử lý toàn bộ 8 cảnh báo `clippy -D warnings`. | `cargo fmt --check`, `clippy -D warnings`, `cargo test --workspace` (12/12 pass, `transform` 401/401, `keep_as_typed` 359/362, `restore_raw` 6203/7217, `cancel_keep_composed` 66/66), `--release` bench `0.271 µs/keystroke`, `./scripts/check-windows.sh` & release `zgo_tsf.dll` (`103K`/`92K`/`102K`) pass. |
| 2026-11-28 | `17e8cf8` | Hoàn tất **Milestone 2 (`zgo-tsf` COM TSF DLL + IPC)** & debug `windows 0.58` feature/ABI exports | Sửa thiếu features `Win32_Storage_FileSystem`, `Win32_System_Variant`, `Win32_System_IO` và crate root `windows-core = "0.58"` cho macro `#[implement]`; dùng `TfAnchor::TF_ANCHOR_END`, `ctx.GetStatus()` trả về `TS_STATUS`, `unsafe { self.cast() }` và struct init `TF_DISPLAYATTRIBUTE` chuẩn `clippy -D warnings`; tách `OnTestKeyDown` dry-run bất biến & thêm `zgo_tsf.def` tránh `@N` stdcall decoration trên `i686`. | `cargo fmt --check`, `cargo clippy -- -D warnings` (native + Windows), `cargo test --workspace` (19/19 pass), `./scripts/check-windows.sh` & kiểm tra PE 3 kiến trúc (`423K` x64 / `386K` x86 / `396K` ARM64, đủ 4 COM exports, 0 import mạng/UI). |
| 2026-11-28 | `7e11f68` | Hoàn tất **Milestone 3 (`zgo-translate` + `zgo-host`)**, sửa CI `windows-latest` & cross-compile TLS | Thay `AtomicU32::fetch_update` deprecated bằng `saturating_dec` (`compare_exchange_weak`) trong `zgo-tsf`; tách feature TLS (`rustls-tls` trên Unix, SChannel `native-tls` trên Windows tránh lỗi C `ring` `/imsvc` dưới `cargo-xwin`); triển khai 6 provider (3 Free Web + 3 BYOK, Gemini `x-goog-api-key` header) + LRU cache 256 mục; triển khai `zgo-host` (DPAPI `KeyVault`, 3-tier UIA/`GetClipboardSequenceNumber()`, Floating Overlay `WS_EX_NOACTIVATE`, Tray, AppContainer SHM/Pipe); sửa `InvalidateRect` (`Gdi`), `CreateNamedPipeW` `HANDLE`, và `Rc<WinRuntimeState>` (`clippy -D warnings`). | `cargo fmt --check`, `cargo clippy -- -D warnings` (native + Windows), `cargo test --workspace` (28/28 pass), `./scripts/check-windows.sh`, release `zgo_tsf.dll` (`423K`/`386K`/`396K`, 0 import mạng) & `zgo-host.exe` (`1.9M` x64 / `1.8M` ARM64), CI Run #4 xanh. |
| 2026-11-28 | `8c00aa5` | Hoàn tất **Milestone 4 (App Rules, SmartSwitch, Win32 Settings UI & Đóng gói $0)** | Mở rộng `SharedConfigSnapshot`/`AppRule`/`UiaControlKind`/`TsfSessionController` trong `zgo-tsf`; thêm `rules.rs`, `win/focus_watcher.rs`, `win/settings_ui.rs`, `installer/zgo.iss`, `.github/workflows/release.yml`, `packaging/winget/`, `packaging/scoop/zgo.json`. | `cargo test --workspace` (30/30 pass), CI Run #5 xanh, xuất bản bản đầu `v0.1.0`. |
| 2026-11-28 | `v0.1.1-fix` | Fix thực nghiệm Windows 11 (`CMD đen`, `UI Win95`, `gõ Tiếng Việt không chạy`) | 4 nguyên nhân gốc: (1) thiếu `windows_subsystem = "windows"` ở `zgo-host/src/main.rs` → CMD đen; (2) thiếu XML manifest ComCtl32 v6 + PerMonitorV2 DPI + `Segoe UI`/`RoundRect`/`WM_CTLCOLORSTATIC` & custom GDI icon → giao diện Win95; (3) `zgo_tsf.dll` link động `vcruntime140.dll` gây fail load trong AppContainer Notepad/Edge → thêm `.cargo/config.toml` `+crt-static`; (4) `register.rs` chỉ đăng ký `0x042A`, chưa có `0x0409`, chưa gọi `InstallLayoutOrTip`/`ActivateProfile` ở user session, `edit_session.rs` nuốt `Ok(TF_E_SYNCHRONOUS)` không fallback `TF_ES_ASYNCDONTCARE`, và `text_service.rs` kiểm tra nhầm `TS_SS_NOHIDDENTEXT` thay vì `TS_SD_READONLY` → sửa toàn diện cả 4, thêm `tsf_setup.rs`, `icon.rs`, `build.rs` tạo Win32 `.res` không cần `mt.exe`, và single-instance + auto-kill khi upgrade trong `zgo.iss`. | `cargo fmt --check`, `clippy -D warnings` (native + Windows `x64`/`x86`/`ARM64`), `cargo test --workspace` (30/30 pass), `./scripts/check-windows.sh`, PE audit: `zgo_tsf.dll` (`536K`/`473K`/`496K`, 0 `vcruntime`, 0 import mạng), `zgo-host.exe` (`2.1M`/`2.0M`, `Subsystem=2 WINDOWS_GUI`, nhúng `RT_MANIFEST` ComCtl32 v6). |
