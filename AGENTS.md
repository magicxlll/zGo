# zGo v2 Workspace Rules (AGENTS.md)

Bộ quy tắc kỹ thuật bắt buộc khi làm việc trong kho mã nguồn **zGo v2**.

## 1. Đọc Memory đầu phiên
- Đầu mỗi phiên làm việc, đọc [`MEMORY.md`](MEMORY.md) để nắm bối cảnh mới nhất, trạng thái build/test và bài học tránh lặp lại lỗi treo máy của v0.1 (`archive/v0.1-tsf`).

## 2. Kiến trúc & Kỷ luật An toàn
- **Giấy phép:** `GPL-3.0-or-later` (do tích hợp trực tiếp lõi Rust `ngosen-bamboo` từ `ngosen/ngosen`).
- **Tách lớp nghiêm ngặt:**
  - `crates/zgo-core`: Thuần Rust edition 2024, OS-agnostic, bọc `ngosen-bamboo`, nhúng tĩnh từ điển offline qua `include_str!` (`OnceLock<Lists>`), 0 I/O trên hot path gõ phím.
  - `crates/zgo-ui`: 1 file HTML tự chứa offline (inline CSS/JS/SVG), khóa semantic tokens Dark/Light theo [`docs/design/DESIGN.md`](docs/design/DESIGN.md) và [`docs/design/PHILOSOPHY.md`](docs/design/PHILOSOPHY.md). Cấm CDN, Inter/Roboto/Open Sans, gradient AI tím, emoji, `shadow-md`/`shadow-lg`, `window.confirm`.
  - `crates/zgo-ffi`: C-ABI (`staticlib` + `rlib`) + `include/zgo_ffi.h`. Mọi hàm `extern "C"` phải bọc `std::panic::catch_unwind`, kiểm tra null/UTF-8, và gắn `// SAFETY:`.
  - `crates/zgo-windows`: Binary portable 1 file (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`, `+crt-static`). **CẤM** nạp COM DLL in-process vào Explorer, **CẤM** blocking lock/IPC trong hook `WH_KEYBOARD_LL` (luôn dùng `try_lock` + `try_send` + `catch_unwind`).
  - `platforms/macos`: Vỏ Swift thuần + `WKWebView` + `CGEventTap` (`AXUIElementSetMessagingTimeout(0.1)`), liên kết tĩnh `libzgo_ffi.a`.
- **Chính sách 0đ:** Không phụ thuộc chứng chỉ ký số trả phí hay dịch vụ đám mây bắt buộc.
- **Không track thư mục tham chiếu / output:** `xkey/` và `dist/` luôn nằm trong `.gitignore`.

## 3. Quy trình kiểm chứng sau mỗi thay đổi
1. Chạy `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
2. Khi sửa UI/Windows/macOS, build lại `./scripts/build-windows.sh` và/hoặc `./scripts/build-macos.sh`.
3. Cập nhật [`MEMORY.md`](MEMORY.md), `git commit` rõ ràng và `git push origin main`.
