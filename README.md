# zGo

Bộ gõ tiếng Việt thế hệ mới và công cụ dịch thuật tại chỗ cho nền tảng **Windows**, viết bằng **Rust** với kiến trúc **TSF COM DLL đa kiến trúc (`x64` / `x86` / `ARM64`)** và hệ thống dịch thuật lai (**Free Web + BYOK Groq / OpenAI / Gemini**).

## Cấu trúc Workspace

- [`crates/zgo-core`](crates/zgo-core): Lõi xử lý ngôn ngữ học & phiên nhập liệu (`InputSession`, `VNEngine`, `TypingBuffer`, từ điển FST, Macro, ConvertTool) — thuần Rust, độc lập hệ điều hành.
- [`crates/zgo-tsf`](crates/zgo-tsf): Windows Text Services Framework (TSF) COM In-Process Server (`zgo_tsf.dll` cho `x64`, `x86`, `ARM64`), không chứa runtime mạng/UI để đảm bảo an toàn trong mọi tiến trình (bao gồm AppContainer & Admin).
- [`crates/zgo-translate`](crates/zgo-translate): Tầng dịch thuật lai kết hợp Google Translate / Tencent TranSmart / Volcano Engine miễn phí và BYOK (Groq, OpenAI/Compatible, Gemini).
- [`crates/zgo-host`](crates/zgo-host): Tiến trình nền `zgo-host.exe` quản lý System Tray, cấu hình UI, DPAPI vault, UIA Text Capture, Floating Translation Overlay và IPC với `zgo-tsf`.

## Tài liệu Kỹ thuật

- Đặc tả kiến trúc Windows: [`docs/specs/zgo_windows_architecture_spec.md`](docs/specs/zgo_windows_architecture_spec.md)
- Báo cáo nghiên cứu XKey (REA + Source): [`docs/specs/xkey_rea_windows_feasibility.md`](docs/specs/xkey_rea_windows_feasibility.md)
- Quy tắc & Bộ nhớ dự án: [`AGENTS.md`](AGENTS.md), [`MEMORY.md`](MEMORY.md)

## Build & Kiểm thử

```bash
# Chạy unit tests (macOS / Linux / Windows)
cargo test --workspace

# Kiểm tra cross-compile Windows (x64 / x86 / ARM64) từ macOS
./scripts/check-windows.sh
```
