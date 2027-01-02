# Bẫy log gõ phím & sửa lỗi ô chat / thanh địa chỉ / AutoCAD (v0.0.25)

**Vì sao:** lỗi chỉ xuất hiện khi gõ thật trên Windows, còn mã nguồn và việc sửa lỗi nằm trên Mac. Cần thấy phím, quyết định của zGo và chữ thực tế trên màn hình trong cùng một dòng thời gian.

**Phạm vi**
- Sửa: dư chữ trên thanh địa chỉ (`hhoa`); AutoCAD ép về tiếng Anh khi đang ở ô nhập; phím vượt hàng đợi khi phiên gõ đang bận.
- Bẫy: ô chat web (mất chữ, dính từ) và trình sửa chữ tại chỗ của AutoCAD, vì chưa đủ bằng chứng để sửa.

**Cách làm đã cân nhắc**
1. Ghi file rồi chép tay: đơn giản nhưng chậm.
2. Ghi file và tự gửi về Mac qua Tailscale: **đã chọn**, không mở cổng nào trên Windows.
3. SSH vào Windows: cần quyền quản trị; để dành nếu cách 2 không đủ.

**Ràng buộc**
- Chỉ có khi build với `--features trace`. Bản phát hành thông thường không chứa mã ghi phím. Ngoại lệ do chủ dự án quyết định: OTA `v0.0.25` (Windows x64) là bản chẩn đoán, sẽ gỡ hoặc thay khi gỡ lỗi xong.
- Địa chỉ nhận (`ZGO_TRACE_SINK`) chỉ truyền lúc build, không nằm trong kho mã công khai.
- Mặc định tắt; bật từ khay, biểu tượng đổi khi đang ghi, tự tắt sau 30 phút; bỏ qua ô mật khẩu nhận diện được.
- Bộ bắt phím chỉ `try_send` vào kênh; ghi đĩa, mạng và UI Automation chạy ở luồng khác.

**Dữ liệu (JSON Lines):** phím (kể cả phím zGo tự chèn quay lại), lệnh gửi, trạng thái phiên gõ, ô đang chọn, chuỗi cửa sổ AutoCAD, ảnh chụp chữ trước con trỏ khi ngừng gõ 400 ms kèm cờ `mismatch`, và dấu `mark` (`Ctrl+Alt+F9`).

**Giới hạn đã biết:** nhấn Backspace khi thanh địa chỉ đang bôi đen gợi ý chỉ xóa gợi ý, trong khi phiên gõ tưởng đã xóa một chữ.
