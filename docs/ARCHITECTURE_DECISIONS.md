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

### Case: Field-Aware Input Policy (`FieldHints` → `InputPolicy`)
- **Bối cảnh:** Cùng một ứng dụng có ô mật khẩu, ô chat, thanh địa chỉ, terminal; phân loại theo tên tiến trình là không đủ, và học nhầm ô mật khẩu là rủi ro bảo mật.
- **Quyết định:** Vỏ chỉ thu thập dữ kiện trợ năng (vai trò, nhãn, cờ mật khẩu, địa chỉ trang) trên luồng riêng; lõi `zgo-core::context` quyết định chính sách bằng hàm thuần, dùng chung cho hai hệ. Chưa rõ ô thì gõ được nhưng không học.
- **Kết quả:** Luật nằm một chỗ và có test; ô mật khẩu không bị bỏ dấu, gợi ý hay học; không vượt qua cơ chế bảo vệ nhập liệu của hệ điều hành hoặc trang ngân hàng.

### Case: Lock-Free Network Wait With Hedged Free Providers (`translate_shared`)
- **Bối cảnh:** Engine dịch bị khóa suốt thời gian chờ mạng; một nguồn chậm làm chậm cả lần dịch và cả giao diện.
- **Quyết định:** Tách lập kế hoạch, gửi, ghi kết quả; chỉ khóa ở hai đầu. Nguồn miễn phí kế tiếp được gọi gối đầu sau 600 ms; nguồn trả phí chỉ gọi khi mọi nguồn miễn phí đã hỏng.
- **Kết quả:** Giao diện không chờ mạng; không phát sinh chi phí ngoài ý muốn. macOS dùng cùng quy tắc qua `zgo_translator_prepare_json` / `zgo_translator_commit_json`.

### Case: Dedicated Event-Tap Thread With Non-Waiting Session Access (macOS)
- **Bối cảnh:** Event tap chạy trên luồng chính nên WebView, truy vấn trợ năng hay ghi đĩa đều làm trễ phím.
- **Quyết định:** `KeyboardTap` sở hữu phiên gõ và chạy trên run loop riêng. Callback chỉ thử khóa; phiên bận thì phím đi qua và bộ đệm được xóa ở phím kế tiếp. Lệnh có giao diện chuyển về luồng chính.
- **Kết quả:** Giả lập với ba luồng tranh phiên: trung bình 6,4 µs mỗi phím, tệ nhất 0,17 ms, không treo và không sai chữ sau khi hết tranh chấp.

### Case: Fixed Self-Signed Identity for macOS Builds and Updates
- **Bối cảnh:** Chính sách 0đ không dùng chứng chỉ trả phí, nhưng ký ad-hoc làm người dùng phải xóa và cấp lại quyền sau mỗi bản.
- **Quyết định:** Một chứng chỉ tự ký cố định, khóa riêng chỉ nằm trên máy người phát hành; CI build Windows vào bản nháp, bản macOS được ký tại máy rồi ghép vào. Điều kiện chữ ký công khai được ghi trong repo; bản phát hành phải thỏa điều kiện đó. Trình cập nhật từ chối gói có chữ ký khác.
- **Kết quả:** Hai bản build khác `cdhash` cùng thỏa một điều kiện chữ ký. Ứng dụng vẫn chưa được Apple công chứng nên lần mở đầu tiên sau khi tải bằng trình duyệt vẫn có cảnh báo của Gatekeeper.

### Case: Pure-Rust Super Clipboard Crate (`crates/zgo-clipboard`)
- **Bối cảnh:** Cần tích hợp trình quản lý lịch sử Clipboard nâng cao (bền vững qua khởi động lại, tìm mờ/regex/`#tag`, che mật khẩu/API key, biến đổi văn bản offline, dán gộp `Ctrl+Click`, hàng đợi dán FIFO/LIFO, lưu ảnh & OCR) cho cả Windows và macOS mà không thêm phụ thuộc C hay nền tảng web ngoài.
- **Quyết định:** Tách lớp thành crate thuần Rust `crates/zgo-clipboard` (chỉ dùng `serde`, `serde_json`, `sha2`, `regex`, `zgo-core`), lưu lịch sử tại `clipboard_history.json` (ghi nguyên tử) + ảnh tại `clipboard_media/<hash>.png` (trần 50 MB), và phơi bày qua C-ABI `ZgoClipboard` (7 hàm `extern "C"` bọc `catch_unwind`).
- **Kết quả:** Dùng chung một lõi logic trên Windows và macOS, 4/4 test tích hợp + FFI round-trip PASS, biên dịch chéo sạch 0 cảnh báo.

### Case: Native + Canvas Hybrid Capture & Screen Recording Studio (`capture.html`)
- **Bối cảnh:** Cần tính năng chụp vùng/toàn màn hình, quay phim màn hình kèm 11 công cụ ghi chú nâng cao và tự động chép ảnh chụp vào Clipboard mà không kéo binary nặng hay phụ thuộc đám mây.
- **Quyết định:** Thiết kế `crates/zgo-ui/assets/capture.html` (`960×640`, offline *Warm Paper & Matte Ink* + *Liquid Glass*) đảm nhiệm canvas ghi chú (mũi tên, đường thẳng, khung, elip, bút vẽ, bút dạ quang, chữ inline, đánh số bước, làm mờ, đèn rọi, cắt ảnh, undo/redo, dải nhiều ảnh). Lớp native Windows (`capture.rs`) dùng bộ mã hóa PNG thuần Rust (`flate2`), `CF_DIB`+`PNG` kép cho Clipboard, và quay video ưu tiên `ffmpeg gdigrab` (fallback 0-dep WinRT `JpegEncoderId` + muxer RIFF MJPEG `.avi`); lớp macOS (`CaptureService.swift`) dùng `/usr/sbin/screencapture` + `AVCaptureSession`/`AVCaptureScreenInput` + `Vision` OCR.
- **Kết quả:** Chụp ảnh tự động vào Clipboard tức thì, ghi chú cập nhật lại Clipboard có debounce, 0 phụ thuộc trả phí.

### Case: Centralized Keyboard Hub & Universal Recorded Hotkeys (`v0.0.20`)
- **Bối cảnh:** Người dùng muốn một tab **Phím tắt** riêng tập trung toàn bộ 14 phím tắt toàn cục + bật/tắt nhanh thiết lập zGo, đồng thời thay mọi droplist preset cứng ở từng trang tính năng bằng nút **Record** ghi phím trực tiếp có báo lỗi trùng phím.
- **Quyết định:** Bổ sung `normalize_hotkey_slug` / `find_hotkey_conflicts` trong `zgo-core` (và bản đồng bộ trong `zgo-translate`), thêm trường tùy chọn `toggle_hotkey_custom` giữ tương thích ngược với `toggle_hotkey`, chuyển bộ mã hóa hotkey trên Windows (`state.rs`) và macOS (`KeyboardTap.swift`) sang parser động cho mọi tổ hợp hợp lệ (`ctrl`/`alt`/`shift` + phím chữ/số/F1–F12/dấu câu/điều hướng). Trên UI (`index.html`), tạo tab `Phím tắt` (`Ctrl+6`, đẩy `Hệ thống` sang `Ctrl+7`) và thay toàn bộ 14 `<select>` bằng widget `.hk-rec-slot` dùng chung một `HOTKEY_DEFS` + kiểm tra trùng tức thì.
- **Kết quả:** Không còn droplist preset bị khóa cứng; thay đổi ở trang tính năng hay menu `Phím tắt` đều đồng bộ hai chiều, chặn lưu phím trùng và cảnh báo rõ tên tính năng xung đột.

### Case: Zero-Quota OTA Fallback via GitHub Releases Redirect (`v0.0.21`)
- **Bối cảnh:** Người dùng gặp lỗi HTTP 403 khi kiểm tra OTA trên macOS/Windows do vượt giới hạn 60 lượt/giờ của GitHub REST API không đăng nhập (`api.github.com`).
- **Quyết định:** Bổ sung cặp hàm thuần Rust `parse_release_tag_from_url` & `build_direct_ota_status` trong `crates/zgo-core/src/updater.rs`, gắn fallback trên cả Windows (`http_get_redirect_location` với `WINHTTP_DISABLE_REDIRECTS`) và macOS (`HEAD /releases/latest` + kiểm tra `SHA256SUMS.txt` + tái dùng `handleReleaseJSON` của lõi Rust).
- **Kết quả:** Khi `api.github.com` trả về `403`/`429`, ứng dụng tự phát hiện và tải bản mới từ `github.com/<repo>/releases/download/<tag>/...` mà không tốn quota API và giữ nguyên toàn bộ rào chắn allowlist HTTPS, SemVer, SHA-256 và chữ ký cố định.

### Case: Per-Pixel Premultiplied ARGB Backgroundless Ghost Inline (`v0.0.23`)
- **Bối cảnh:** Người dùng muốn bỏ nền hộp của Ghost Inline mặc định, đồng thời có công tắc bật/tắt nền và thanh trượt chỉnh độ trong suốt (`15..=100%`).
- **Quyết định:** Bổ sung `ghost_show_background` (mặc định `false`) và `ghost_opacity` (mặc định `65`) từ `zgo-core` qua `zgo-ui` tới cả 2 host. Trên macOS đặt nền `NSColor.clear` / `borderWidth = 0` khi tắt nền; trên Windows chuyển `ghost_overlay.rs` sang `UpdateLayeredWindow` + DIBSection mask xám `ANTIALIASED_QUALITY` (không dùng `SetLayeredWindowAttributes` hay `SetWindowRgn`), tự dựng khung bo góc SDF chỉ khi bật nền.
- **Kết quả:** Chữ gợi ý nổi trong suốt sắc nét không viền màu ClearType trên cả Windows và macOS, chỉnh độ mờ mượt mà và phản ánh trực tiếp trên sandbox cài đặt.

### Case: Floating Non-Activating Selection Translate Icon With Anti-Overlap Placement (`v0.0.23`)
- **Bối cảnh:** Người dùng muốn khi bôi đen văn bản sẽ hiện icon zGo nhỏ gần vùng chọn để bấm dịch nhanh mà không cướp focus và không che mất chữ đang đọc.
- **Quyết định:** Bổ sung `selection_translate_icon` (mặc định `true` trong `zgo-translate`), tạo `crates/zgo-windows/src/selection_icon.rs` (STA thread riêng, `MA_NOACTIVATE`, UIA `TextPattern` + `GetBoundingRectangles`, lọc control chrome) và `platforms/macos/Sources/SelectionIconController.swift` (`NSPanel` không kích hoạt, AX selection/bounds, chặn ô mật khẩu & thanh tiêu đề). Cả hai tính vùng bảo vệ (`sel_rect` hoặc `band_rect` ±14 px) và đặt icon **dưới** khi kéo xuống, **trên** khi kéo lên, tự lật khi chạm biên màn hình.
- **Kết quả:** Bấm icon dịch ngay bằng text đọc sẵn (0 ghi đè Clipboard khi có UIA/AX), không mất vùng chọn và không đè lên chữ.

### Case: Free-Tone Composition With Double-`z` Raw Restore State Machine (`v0.0.23`)
- **Bối cảnh:** Người dùng cần gõ dấu tự do cho từ không chuẩn/từ vô nghĩa (ví dụ `Atus -> Atú`), nhấn `z` bỏ dấu (`Atu`), nhấn tiếp `z` trả nguyên phím gốc (`Atus`).
- **Quyết định:** Mở rộng `try_free_tone_compose` với chốt nhanh O(1) theo byte (`2..=7` ký tự ASCII, chặn `camelCase`, từ điển `english-common`/`keep-words`, `ng`+`i`/`e`/`ê`, `gh`/`ngh`+`a`/`o`/`u`, chỉ bật `w -> ư` trong `TelexW`), giữ nguyên `self.typing` khi kích hoạt để tiền tố tiếng Anh vẫn tự hoàn nguyên. Thêm trạng thái `tone_stripped_state` + `raw_locked` để phím `z`/`0` lần 1 tách riêng dấu thanh (`strip_tone_only`) và lần 2 khôi phục phím gốc khóa raw.
- **Kết quả:** Đạt đầy đủ ca kiểm thử (`Atus`, `Atusz`, `Atuszz`, `Atu1`, `Atu10`, `Atu100`, `banszz`, `vieetjzz`), 61/61 test `zgo-core` PASS, giữ corpus `telex_test_suite.csv` ở mức `98.6%`.

### Case: OCR & Document Scanner Studio Architecture (`v0.0.24`)
- **Bối cảnh:** Người dùng cần quét/nắn phẳng tài liệu kiểu CamScanner, OCR PDF scan + chữ viết tay tiếng Việt, xuất giữ bố cục (Searchable PDF/DOCX/MD/XLSX), trích xuất AI theo schema tùy chỉnh ra Excel 3 sheet, và dùng được cả API key riêng lẫn CLI AI Agent có sẵn trên máy mà không vi phạm ToS 2026 hay làm phình C deps.
- **Quyết định:** Tạo crate thuần Rust **`crates/zgo-ocr`** (0 C `-sys`, 0 `tokio`/`reqwest`), phơi bày 18 hàm `unsafe extern "C"` (`ZgoOcrSession`) qua `crates/zgo-ffi/src/ocr.rs` & `include/zgo_ffi.h`. Tách riêng cửa sổ **`scanner.html`** (`1080×700`, `scanner_hotkey = "alt_shift_s"`, tokens *Warm Paper & Matte Ink* + *Liquid Glass*) với handoff 1 chạm qua lại `capture.html`. Chốt fail-closed `PrivacyMode::LocalOnly` trong lõi Rust; bridge CLI read-only qua `argv` trực tiếp và thư mục stage tạm. Bảo toàn chữ ký số PDF gốc (từ chối ghi đè). Tách `SecretStore.swift` / `HttpTransport.swift` (`180s` timeout) trên macOS và nới `WinHttpTransport` (`180s`) trên Windows.
- **Kết quả:** 123/123 test workspace PASS (`--locked`), `cargo xwin clippy` x64/arm64 0 cảnh báo, macOS build + fixed-cert codesign 0 cảnh báo (`allowedContentTypes`), `PDFKit` round-trip trích xuất tiếng Việt chính xác 100%, Chrome DevTools Visual QA sạch 0 lỗi console, `release_scan.py` `exit=0`. Dung lượng Windows portable `37.99 MiB` (x64) / `32.00 MiB` (arm64) với `vcruntime140.dll=False`.

### Case: Opt-In Typing Trace Streamed From The Test Machine (`v0.0.25`)
- **Bối cảnh:** Lỗi gõ chỉ xuất hiện trên máy Windows thật, còn việc sửa lỗi diễn ra trên máy khác. Đọc mã không đủ để kết luận về ô chat web và trình sửa chữ tại chỗ của AutoCAD.
- **Quyết định:** Thêm cargo feature `trace` cho `zgo-windows` (`scripts/build-windows-trace.sh`): bộ bắt phím chỉ `try_send`; luồng riêng ghi JSON Lines, so chữ trước con trỏ (UI Automation) với phiên gõ; luồng khác gửi file tới `tools/trace_receiver.py` qua kết nối đi ra. Không chọn SSH vì phải mở cổng trên máy thử.
- **Kết quả:** Mặc định bản phát hành không chứa mã ghi phím; riêng OTA `v0.0.25` (Windows x64) là bản chẩn đoán theo quyết định của chủ dự án, phải gỡ hoặc thay khi gỡ lỗi xong. Kiểm tra lint hai cấu hình đạt; chưa chạy thử trên máy Windows thật.

### Case: Per-Control Text Insertion In CAD Windows (`v0.0.26`)
- **Bối cảnh:** Log gõ thật cho thấy mọi ô trong AutoCAD dùng chung đường clipboard: ô thuộc tính sai chữ vì `WM_PASTE` vượt Backspace, khung WPF mất khoảng 70 ms mỗi lần bỏ dấu và lặp chữ.
- **Quyết định:** `cad_insert_for` (`zgo-core`) chọn đường theo lớp điều khiển: ô `Edit`/`RichEdit` thay trực tiếp, `HwndWrapper[` dùng phím Unicode, còn lại dùng clipboard. `SendJob::Replace` mang thêm phần chữ sẽ bị xóa để luồng gửi chờ đến khi nó hiện trên màn hình (tối đa 80 ms). Việc chờ nằm ở luồng gửi, không ở bộ bắt phím.
- **Kết quả:** Test lõi và lint Windows đạt; chưa xác nhận trên AutoCAD thật.

### Case: Terminal Starts In English (`v0.0.27`)
- **Bối cảnh:** Người dùng hiếm khi gõ tiếng Việt trong terminal, nhưng ngôn ngữ nhớ theo ứng dụng có thể bật lại tiếng Việt.
- **Quyết định:** `language_on_app_switch` (`zgo-core`) luôn bắt đầu bằng tiếng Anh khi chuyển vào terminal thật; IDE giữ ngôn ngữ riêng. Ngôn ngữ trước terminal được giữ lại để ứng dụng chưa có bộ nhớ không thừa hưởng tiếng Anh. Chỉ áp dụng khi bật chuyển thông minh, hiện mới nối vào bản Windows.
- **Kết quả:** Test lõi đạt; chưa xác nhận trên Windows thật.

### Case: Acknowledged Clipboard Pastes For ANSI Edit Boxes (`v0.0.28`)
- **Bối cảnh:** `RichEdit20A` không nhận phím Unicode nên phải dán, nhưng clipboard là tài nguyên chung và AutoCAD đọc nó trễ.
- **Quyết định:** `PasteTarget` + `paste_in_order` trong `zgo-core` (kiểm thử được bằng ô nhập giả lập chậm); `zgo-windows` chỉ hiện thực đọc con trỏ, ghi clipboard và gửi phím. Mỗi bước có giới hạn thời gian nên ô không phản hồi cũng không treo luồng gửi.
- **Đánh đổi:** sửa dấu trong ô ATT nhanh chậm theo AutoCAD; chữ gõ tiếp xếp hàng chờ.
