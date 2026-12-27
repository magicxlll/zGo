# zGo v2 Workspace Rules (AGENTS.md)

> Thuộc hệ sinh thái **zApp** · Stack: `rust+webview` · UI: `custom` (Warm Paper & Matte Ink) · Bảo mật: `s1` · Hạ tầng: `ota`  
> Kho tri thức trung tâm: `$HOME/.zapp-brain` · Túi tri thức riêng: `05-Apps-Knowledge/zgo/`

Bộ quy tắc kỹ thuật bắt buộc khi làm việc trong kho mã nguồn **zGo v2**.

## 1. Đọc Memory đầu phiên & Truy vấn `zapp-brain`
- Đầu mỗi phiên làm việc, đọc [`MEMORY.md`](MEMORY.md) để nắm bối cảnh mới nhất, trạng thái build/test và bài học tránh lặp lại lỗi treo máy của v0.1 (`archive/v0.1-tsf`).
- **KHÔNG** đọc tràn lan tài liệu trong `$HOME/.zapp-brain`. Khi cần tra cứu chuẩn chung hoặc bài học liên dự án, chạy:
  ```sh
  zapp-brain query "<từ khóa>" --budget 1500
  ```

## 2. Kiến trúc & Kỷ luật An toàn
- **Giấy phép:** `GPL-3.0-or-later` (do tích hợp trực tiếp lõi Rust `ngosen-bamboo` từ `ngosen/ngosen`).
- **Tách lớp nghiêm ngặt:**
  - `crates/zgo-core`: Thuần Rust edition 2024, OS-agnostic, bọc `ngosen-bamboo`, nhúng tĩnh từ điển offline qua `include_str!` (`OnceLock<Lists>`), 0 I/O trên hot path gõ phím.
  - `crates/zgo-search`: Thuần Rust (0 C deps), chỉ mục tệp & nội dung cục bộ.
  - `crates/zgo-translate`: Thuần Rust (0 `tokio`/`reqwest`), dịch thuật đa nguồn, glossary, LRU cache.
  - `crates/zgo-ui`: HTML tự chứa offline (inline CSS/JS/SVG), khóa semantic tokens Dark/Light theo [`docs/design/DESIGN.md`](docs/design/DESIGN.md), [`docs/design/PHILOSOPHY.md`](docs/design/PHILOSOPHY.md) và [`docs/design/CANVAS_TRANSLATE_SEARCH.md`](docs/design/CANVAS_TRANSLATE_SEARCH.md). Cấm CDN, Inter/Roboto/Open Sans, gradient AI tím, emoji, `shadow-md`/`shadow-lg`, `window.confirm`, tên bên thứ ba.
  - `crates/zgo-ffi`: C-ABI (`staticlib` + `rlib`) + `include/zgo_ffi.h`. Mọi hàm `extern "C"` phải bọc `std::panic::catch_unwind`, kiểm tra null/UTF-8, và gắn `// SAFETY:`.
  - `crates/zgo-windows`: Binary portable 1 file (`#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]`, `+crt-static`). **CẤM** nạp COM DLL in-process vào Explorer, **CẤM** blocking lock/IPC trong hook `WH_KEYBOARD_LL` (luôn dùng `try_lock` + `try_send` + `catch_unwind`).
  - `platforms/macos`: Vỏ Swift thuần + `WKWebView` + `CGEventTap` (`AXUIElementSetMessagingTimeout(0.1)`), liên kết tĩnh `libzgo_ffi.a`.
- **Chính sách 0đ:** Không phụ thuộc chứng chỉ ký số trả phí hay dịch vụ đám mây bắt buộc.
- **Không track thư mục tham chiếu / output:** `xkey/`, `dist/` và `.orca/` luôn nằm trong `.gitignore`.
- **Chặn lộ bí mật khi phát hành:** Mọi artifact phát hành phải qua `python3 scripts/release_scan.py` (không cờ bỏ qua; thiếu bộ quét hoặc mã thoát khác 0 phải dừng) trước khi tải lên hoặc công khai bản phát hành.

## 3. Quy trình kiểm chứng, tăng phiên bản & đồng bộ `zapp-brain`
Sau **mỗi lần debug, sửa lỗi hoặc kết thúc phiên**:
1. Tăng mã phiên bản tự động (mỗi chu kỳ debug +1 patch):
   ```sh
   bash scripts/bump-version.sh
   ```
2. Chạy `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
3. Khi sửa UI/Windows/macOS, build lại `./scripts/build-windows.sh` và/hoặc `./scripts/build-macos.sh`.
4. Ghi bài học mới vào [`docs/LESSONS_LEARNED.md`](docs/LESSONS_LEARNED.md) (gắn `[GLOBAL:security|uiux|audio|git]` cho bài học dùng chung), case kiến trúc vào [`docs/ARCHITECTURE_DECISIONS.md`](docs/ARCHITECTURE_DECISIONS.md) (`### Case: ...`), và cập nhật [`MEMORY.md`](MEMORY.md).
5. Đồng bộ tri thức về `zapp-brain` (hoặc dùng `zapp-brain learn --app zgo [--case] [--promote-global] ...`):
   ```sh
   bash scripts/sync_to_brain.sh
   ```
6. `git commit` rõ ràng và `git push origin main`.
