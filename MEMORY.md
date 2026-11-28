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
| **CI Workflow Template ($0)** | [`docs/ci/ci.yml`](docs/ci/ci.yml) | Mẫu GitHub Actions (cần copy sang `.github/workflows/ci.yml` hoặc chạy `gh auth refresh -s workflow` trước khi push workflow) |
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

- **Giai đoạn hiện tại:** Hoàn tất khởi tạo nền tảng & môi trường build đa kiến trúc (**Pre-M1 Setup DONE** → sẵn sàng **Milestone 1: `zgo-core`**).
- **Trạng thái các thành phần:**
  - Đã hoàn tất phân tích XKey (REA + source) và lưu đặc tả vào [`docs/specs/`](docs/specs/zgo_windows_architecture_spec.md).
  - Đã dựng Cargo Workspace 4 crates (`zgo-core`, `zgo-tsf`, `zgo-translate`, `zgo-host`), `AGENTS.md`, `MEMORY.md`, `.gitignore` (loại trừ `xkey/`), `docs/ci/ci.yml`, `scripts/check-windows.sh`.
  - Đã biên dịch thành công thật cả 3 DLL Windows (`zgo_tsf.dll` cho `x64`, `x86`, `ARM64`) và `zgo-host.exe` (`x64`, `ARM64`) ngay trên macOS qua `cargo-xwin`.
- **Nhiệm vụ tiếp theo (Milestone 1 — `zgo-core`):**
  1. Port `LogicalKey` (Windows ScanCode map hỗ trợ QWERTY/QWERTZ/AZERTY) và `TypingBuffer`.
  2. Port `VNEngine`, `VowelSequenceValidator`, `EarlyEnglishDetector` (`phf`), `EarlyLiteralGuard`, `MacroEngine`, `ConvertTool` (đủ 5 bảng mã).
  3. Nhúng tĩnh từ điển `vi-DauMoi` / `vi-DauCu` dạng `fst` trong `build.rs`.
  4. Port 8.046 test cases từ `xkey/XKeyTests/Resources/telex_test_suite.csv` và benchmark `criterion` (`< 1.5 µs/phím`).

---

## 6. Nhật ký Debug & Sao lưu (Debug Log)

| Thời gian | Commit | Hạng mục / Bản Debug | Nguyên nhân & Thay đổi chính | Kết quả Kiểm chứng |
| :--- | :--- | :--- | :--- | :--- |
| 2026-11-28 | `initial-setup` | Khởi tạo dự án **zGo**, debug `cargo-xwin` (`x86` SDK), `clippy` & GitHub `workflow` scope | Bổ sung `--xwin-arch x86_64,x86,aarch64` vào `scripts/check-windows.sh` (dùng `rust-lld`); thay manual `Default` bằng `#[derive(Default)]` cho `TsfKeyRouter`; chuyển `.github/workflows/ci.yml` sang `docs/ci/ci.yml` do token `gh` hiện tại chưa có scope `workflow`. | `cargo fmt --check`, `cargo clippy -D warnings`, `cargo test --workspace` (3/3 pass), `./scripts/check-windows.sh` build thành công `zgo_tsf.dll` (`x64`/`x86`/`ARM64`) & `zgo-host.exe` (`x64`/`ARM64`), push `origin/main` thành công. |
