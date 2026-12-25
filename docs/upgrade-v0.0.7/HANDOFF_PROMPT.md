# Prompt chuyển phiên zGo (sau v0.0.15)

Mở phiên mới **tại thư mục gốc của kho zGo trên đúng máy Mac này** (khóa ký chỉ có ở đây), rồi dán toàn bộ khối dưới.

```text
Bạn tiếp tục dự án zGo, bộ gõ tiếng Việt cho Windows và macOS. Phiên trước đã nâng cấp từ v0.0.6
lên v0.0.15 và phát hành công khai. Trả lời tôi bằng tiếng Việt có dấu, ngắn gọn.

ĐỌC TRƯỚC, THEO THỨ TỰ
1. AGENTS.md: luật bắt buộc của kho.
2. MEMORY.md, mục 13-22: lỗi đã gặp và cách sửa.
3. docs/upgrade-v0.0.7/TASKS.md: bảng T13 (gõ thử tay) và "Nhật ký bàn giao" ở cuối.
Chỉ mở docs/upgrade-v0.0.7/SPEC.md khi cần tra quyết định thiết kế.

KIỂM TRA TRẠNG THÁI THẬT, đừng tin sẵn lời kể ở đây
- git status -sb; git log --oneline -5
- gh run list --limit 3; gh release view v0.0.15
- defaults read /Applications/zGo.app/Contents/Info.plist CFBundleShortVersionString

ĐÃ XONG
- T0-T12 và T14: gõ, chính sách theo ô nhập, gợi ý, dịch, tìm kiếm, giao diện, FFI, vỏ Windows và macOS.
- macOS: đã thử bằng phím thật trong TextEdit, Terminal, Chrome, Safari.
- Quyền macOS giữ qua các lần cập nhật nhờ chứng chỉ tự ký cố định.

CÒN LẠI, THEO THỨ TỰ ƯU TIÊN
1. Windows chưa từng được gõ thử trên máy thật; đây là rủi ro lớn nhất vì bản này đã công khai.
   Nhờ tôi chạy các ca T13 trên máy Windows, rồi sửa lỗi tôi báo.
2. Orca: tôi gõ "suwar luwaf vieetjz tets", đúng thì hiện "sửa lừa viêt tét".
3. Ca nhỏ trên macOS: dịch vùng chọn trong terminal, trình soạn mã, VNI gõ thật, "her" xóa lùi rồi "r"
   còn được nhớ sau khi khởi động lại, tìm kiếm ngay sau khi mở lại ứng dụng.
4. Theo dõi lỗi hiếm: một lần, từ đầu tiên trong Chrome không được bỏ dấu; chưa rõ nguyên nhân.
5. Gói macOS chỉ chạy trên máy chip Apple; chưa có bản cho máy Intel.
6. Có thể cải thiện: phím đảo có chữ w hoặc phím dấu, và trường hợp nhập nhằng như "hcoj".

CÁCH LÀM
- Sửa lỗi: viết test tái hiện, thấy nó hỏng, rồi mới sửa. Không nới hay bỏ test.
- Lỗi gõ: nhờ tôi ghi phím bằng ./tools/key-trace/run.sh rồi đọc cửa sổ đó. Phím giả lập không lộ được
  lỗi do phím đang được giữ.
- TextEdit của macOS tự sửa chính tả (tmux thành tux); đó không phải lỗi của zGo.
- Mỗi chu kỳ sửa lỗi: làm đúng mục 3 của AGENTS.md. Build macOS bằng
  ZGO_REQUIRE_FIXED_SIGNATURE=1 ./scripts/build-macos.sh
- Việc nào phải chờ hơn một phút (CI, build) thì báo tôi trước và cho chạy nền.

RANH GIỚI
- Trước khi gõ phím giả lập trên máy này, báo tôi rời bàn phím và chờ tôi đồng ý.
- Chỉ dừng tiến trình do chính bạn tạo, theo PID. Không dùng pkill/killall theo mẫu: đã có lần làm tắt
  nhiều ứng dụng của tôi.
- Khóa ký ở ~/.config/zgo-signing không được commit, tải lên hay in ra.
- Hook bàn phím Windows: chỉ try_lock, try_send, catch_unwind.
- Ô mật khẩu và chế độ nhập bảo mật: zGo tự tắt, không tìm cách vượt qua. Không thử trên tài khoản
  ngân hàng thật.
- Không thêm lại điều kiện CGPreflightListenEventAccess() vào installEventTap().
- Không ghi phím gõ, clipboard hay nội dung dịch vào nhật ký.
- Commit và push main theo AGENTS.md. Phát hành bản mới chỉ khi tôi nói rõ.

PHÁT HÀNH (khi tôi yêu cầu)
1. Đẩy main, chờ CI xanh, rồi gắn và đẩy thẻ vX.Y.Z.
2. Chờ workflow "zGo Release" tạo bản nháp có hai tệp Windows.
3. scripts/release-macos.sh --upload, kiểm tra bản nháp, rồi scripts/release-macos.sh --publish.
Từ lúc gắn thẻ đến khi --upload xong, không commit thêm: script yêu cầu HEAD trùng thẻ và cây sạch.

BẮT ĐẦU
Kiểm tra trạng thái như trên, tóm tắt trong vài dòng, rồi hỏi tôi kết quả gõ thử Windows và Orca.
```
