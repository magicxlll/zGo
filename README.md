# zGo (`v0.0.16`)

Bộ gõ tiếng Việt tối giản, hiện đại và ngoại tuyến viết bằng **Rust**, hỗ trợ **Windows (1 file portable)** và **macOS (`zGo.app`)**, cùng hai tầng giao diện **Dark / Light**.

## Điểm nổi bật (`v0.0.16`)

- **Windows portable 1 file (`zgo-x64.exe` / `zgo-arm64.exe`):** Chạy thẳng không cần cài đặt, không cửa sổ dòng lệnh đen, không cần thư viện runtime rời, không chèn mã vào tiến trình ứng dụng khác.
- **macOS native (`zGo.app`):** Chạy nền gọn trên thanh menu (`V` / `E`), giao diện mượt mà đồng bộ Sáng / Tối.
- **Hai tầng giao diện Dark / Light ngoại tuyến:**
  - **Thiết lập tinh gọn (`380×500`):** Mở ngay khi nhấn đúp vào biểu tượng `zGo`, gồm chuyển Việt/Anh, kiểu gõ nhanh, 5 công tắc thiết yếu, nút nhanh **Dịch OCR / Dịch Clipboard**, chuyển mã nhanh và kiểm tra cập nhật.
  - **Thiết lập chuyên sâu (`860×600`):** Tự ẩn thanh cuộn tinh tế, đầy đủ 6 trang (**Gõ chữ**, **Thông minh**, **Gõ tắt**, **Code & Ứng dụng**, **Dịch thuật**, **Cập nhật & Kiểm tra**) kèm ô gõ thử trực tiếp.
- **Dịch thuật đa nguồn tinh gọn (`crates/zgo-translate`, 0 runtime phụ):**
  - 24 ngôn ngữ, 3 máy chủ dịch miễn phí (bật sẵn) + 3 tùy chọn AI/Local (Ollama/LM Studio/Cloud với khóa API mã hóa DPAPI trên Windows / `0600` trên macOS).
  - Tiền xử lý văn bản (lọc dấu câu, thẻ định dạng, khử lặp OCR), thuật ngữ cố định (`ZX..Z`), sửa lỗi sau dịch, bộ đệm LRU 512 mục, ngữ cảnh trượt và lịch sử 100 mục.
  - Dịch vùng chọn (`Ctrl+Shift+D` / `Cmd+Shift+D`), chụp màn hình OCR offline native (`Ctrl+Shift+O` / `Cmd+Shift+O` — WinRT OCR / Apple Vision), tự động dịch Clipboard, đọc phát âm TTS native (SAPI / AVSpeech) và cửa sổ dịch nổi *Warm Paper & Matte Ink* (Chép / Đọc / Ghim / Đóng).
- **Bộ bắt phím chống dư ký tự khi gõ nhanh:** Hàng đợi FIFO tuần tự, khớp `KEYDOWN`/`KEYUP`, khóa gõ độc lập không tranh chấp với giao diện.
- **Tối ưu cho Terminal, IDE và CLI:** Tự nhận diện ứng dụng lập trình, giữ nguyên token code/flag/path (`--flag`, `/path`, `snake_case`, `camelCase`, `::`, `->`), không bung gõ tắt khi nhấn Enter trong Terminal, tách nhịp xóa/chèn cho console.
- **Nhận biết ô đang gõ:** Ô mật khẩu cho phím đi thẳng, không bỏ dấu, không gợi ý, không học. Trang ngân hàng vẫn gõ tiếng Việt bình thường nhưng không gợi ý và không học, có tùy chọn gõ không dấu cho nội dung chuyển khoản. Ô chat/prompt giữ nguyên phím Enter để gửi. zGo không vượt qua cơ chế chặn phím của hệ điều hành hay của trang web.
- **Trợ lý gõ thông minh cục bộ:**
  - **Gợi ý mờ tại chỗ (Ghost Inline):** Từ ghép tiếng Việt, từ điển tiếng Anh thông dụng + tự học theo thói quen ngay trên máy (tự lọc bỏ dữ liệu nhạy cảm). `Tab` nhận cả cụm, `Ctrl+→` (macOS: `Option+→`) nhận từng từ. Mặc định tắt trong cửa sổ dòng lệnh.
  - **Enter xuống dòng thông minh:** Tự tiếp nối bullet (`-`, `*`), danh sách số (`1.` → `2.`), checkbox (`- [ ]`), giữ mức thụt lề và tự giảm cấp khi dòng rỗng.
  - **Backspace thông minh có gia tốc:** Chỉnh được tốc độ 5 mức (Chậm → Siêu nhanh), leo thang từ từng ký tự → nguyên từ → mệnh đề → đầu câu.
- **Tìm kiếm tệp & nội dung tức thì (`crates/zgo-search`):** Gõ có hoặc không dấu, có kết quả ngay sau khi mở lại nhờ chỉ mục lưu sẵn, chỉ quét lại tệp đã thay đổi.
- **Cập nhật OTA an toàn:** Tự kiểm tra bản phát hành mới qua HTTPS, xác minh SHA-256 trước khi thay thế và tự khởi động lại.

## Build từ mã nguồn

```bash
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
./scripts/build-windows.sh
./scripts/build-macos.sh
```

Trên macOS, chạy `./scripts/setup-macos-signing.sh` một lần trước khi build để các bản sau giữ nguyên quyền đã cấp. Khóa ký nằm ở `~/.config/zgo-signing`, hãy sao lưu và không đưa vào repo.

## Giấy phép

Phát hành theo **[GPL-3.0-or-later](LICENSE)**. Các tệp giấy phép thành phần đi kèm nằm trong [`LICENSES/`](LICENSES/).
