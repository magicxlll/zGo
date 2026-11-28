# zGo Workspace Rules (AGENTS.md)

Đây là bộ quy tắc bắt buộc cho mọi tác nhân (agent) và kỹ sư làm việc trong kho mã nguồn **zGo**.

## 1. Đọc Memory và Tuân thủ Rules đầu phiên
- Đầu mỗi phiên làm việc hoặc trước khi sửa mã nguồn, **BẮT BUỘC** đọc tệp [`MEMORY.md`](MEMORY.md) để nắm ngữ cảnh mới nhất, trạng thái các Milestone và toàn bộ **RULES BẮT BUỘC** được ghim ở đầu [`MEMORY.md`](MEMORY.md).
- Mọi thiết kế kỹ thuật mới phải đối chiếu với [`docs/specs/zgo_windows_architecture_spec.md`](docs/specs/zgo_windows_architecture_spec.md).

## 2. Kỷ luật Kiến trúc & Bảo mật
- **Thương hiệu:** Dự án mang tên chính thức **zGo** (`zgo-core`, `zgo-tsf`, `zgo-translate`, `zgo-host`).
- **Tách lớp nghiêm ngặt:**
  - `crates/zgo-core` phải thuần Rust, độc lập hệ điều hành (OS-agnostic), zero-allocation trên hot path, không phụ thuộc Win32/HTTP/UI.
  - `crates/zgo-tsf` là COM In-Process Server đa kiến trúc (`x64`, `x86`, `ARM64`), **cấm tuyệt đối** nhúng `tokio`, `reqwest`, TLS hay WebView2 vào DLL.
  - Trong `ITfKeyEventSink::OnTestKeyDown`, chỉ thực hiện dry-run `peek`; tuyệt đối không làm biến đổi trạng thái `VNEngine`/`TypingBuffer`.
  - Mọi tệp DLL và dữ liệu đọc trực tiếp từ TSF phải tuân thủ tương thích sandbox **AppContainer** (`S-1-15-2-1`).
- **Không chi phí (Zero-Cost Policy):** Không phụ thuộc chứng chỉ ký số có phí hay dịch vụ đám mây bắt buộc trả phí. API key BYOK (Groq / OpenAI / Gemini) phải mã hóa qua **Windows DPAPI**, tuyệt đối không lưu plaintext hay commit lên Git.
- **Không theo dõi thư mục tham chiếu:** Thư mục `xkey/` chỉ dùng để đối chiếu thuật toán macOS và luôn phải nằm trong `.gitignore`.

## 3. Quy trình Bắt buộc sau mỗi lần Debug / Sửa lỗi
Sau **MỖI** lần debug, sửa lỗi, hoặc hoàn tất một hạng mục công việc:
1. **Kiểm chứng:** Chạy `cargo test --workspace` và `./scripts/check-windows.sh` (khi sửa `zgo-core` hoặc `zgo-tsf`) và ghi nhận kết quả thực tế (không đoán).
2. **Cập nhật Memory:** Ghi lại tình trạng mới nhất, nguyên nhân lỗi đã tìm ra, cách khắc phục, kết quả kiểm thử và bước tiếp theo vào [`MEMORY.md`](MEMORY.md) (cập nhật cả phần Tình trạng hiện tại và bảng Nhật ký Debug).
3. **Sao lưu Git định kỳ:** Thực hiện `git add` → `git commit` với thông điệp mô tả rõ ràng thông tin bản debug (khuyến nghị format `debug(<crate>): <tóm tắt lỗi/sửa> — <kết quả test>`) → `git push origin main` lên `https://github.com/magicxlll/zGo.git`.
