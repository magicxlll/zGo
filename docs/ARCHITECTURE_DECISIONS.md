# Quyết định Kiến trúc — zGo (`zgo`)

> Tự động đồng bộ các mục `### Case:` về `$HOME/.zapp-brain/05-Apps-Knowledge/zgo/zgo-CASES.md` qua `bash scripts/sync_to_brain.sh`.

### Case: zGo v2 Portable Single-Binary IME (Zero COM TSF DLL, FIFO Lock-Free Hot Path)
- **Bối cảnh:** Kiến trúc v0.1 cũ (`archive/v0.1-tsf`) nạp COM TSF DLL in-process vào Explorer và dễ gây treo/sập hệ thống.
- **Quyết định:** Viết lại bằng Rust edition 2024 tách lớp (`zgo-core`, `zgo-ffi`, `zgo-ui`, `zgo-windows`, `platforms/macos`), đóng gói 1 binary portable Windows (`+crt-static`, `windows_subsystem = "windows"`). Hook `WH_KEYBOARD_LL` chỉ dùng `try_lock`, `try_send`, `catch_unwind`, tách riêng `session_lock`, dùng hàng đợi FIFO (`pending_jobs`) + bảng bit `CONSUMED_VKS` 256-bit để chống dư ký tự khi gõ nhanh.
- **Kết quả:** 0 phụ thuộc `vcruntime140.dll`, không nạp DLL vào ứng dụng khác, stress test 500 từ liên hoàn đạt 0 dư ký tự.

### Case: Lean Pure-Rust Translation & Instant Search Crates (Zero C Deps)
- **Bối cảnh:** Muốn tích hợp dịch thuật/OCR/TTS và tìm kiếm tệp/nội dung tức thì nhưng không kéo Python/PyQt/ONNX/OpenGL nặng hàng trăm MB.
- **Quyết định:** Tạo `crates/zgo-translate` (6 provider, glossary, cache LRU, OCR/TTS native WinRT/SAPI/Vision/AVSpeech) và `crates/zgo-search` (port lõi `prash-p/anything` chỉ dùng `serde`, `serde_json`, `flate2` `rust_backend`).
- **Kết quả:** Biên dịch chéo sạch cho cả `x86_64-pc-windows-msvc` và `aarch64-pc-windows-msvc` với 0 cảnh báo Clippy.

### Case: Dual Offline Warm Paper & Matte Ink UI (Compact 380x500 + Advanced 860x600)
- **Bối cảnh:** Cần giao diện tối giản, chạy 100% ngoại tuyến, Dark/Light tự động, mở nhanh không cuộn khi nhấn đúp khay và có bảng chuyên sâu khi cần.
- **Quyết định:** Đóng gói HTML tự chứa (inline CSS/JS/SVG) trong `crates/zgo-ui/assets/` (`compact.html`, `index.html`, `translate.html`, `search.html`), biểu tượng cập nhật + mã phiên bản đặt gọn ở góc phải dưới (không chiếm thanh trên).
- **Kết quả:** Đạt đầy đủ invariant kiểm thử tự động (0 CDN, 0 emoji, 0 tên bên thứ ba, Dark/Light chuẩn tokens).

### Case: Off-Thread Search Reindex Swap Over C-ABI (`ZgoSearch`)
- **Bối cảnh:** Khi nối `zgo-search` sang macOS qua C-ABI, việc khóa `SearchEngine` trong lúc quét hàng chục nghìn tệp sẽ làm treo ô tìm kiếm tức thì.
- **Quyết định:** Cung cấp cặp `zgo_search_new_with_config` + `zgo_search_rebuild_json` trên luồng nền `DispatchQueue`, sau đó hoán đổi bảng chỉ mục O(1) qua `zgo_search_swap_table(dst, src)` dưới `NSLock`.
- **Kết quả:** Giao diện `search.html` phản hồi ngay cả khi đang lập lại chỉ mục nền.
