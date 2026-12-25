# Prompt bàn giao zGo v0.0.7

Mở agent mới **tại thư mục gốc của kho zGo, trên đúng máy và đúng thư mục làm việc này** (phần việc đã làm chưa commit, bản clone mới sẽ không có), rồi dán toàn bộ khối dưới đây.

```text
Bạn tiếp tục triển khai nâng cấp zGo từ v0.0.6 lên v0.0.7. Agent trước đã làm một phần rồi dừng.
Trả lời tôi bằng tiếng Việt có dấu.

ĐỌC TRƯỚC, THEO THỨ TỰ
1. AGENTS.md: luật bắt buộc của kho.
2. docs/upgrade-v0.0.7/SPEC.md: yêu cầu và quyết định đã chốt.
3. docs/upgrade-v0.0.7/TASKS.md: checklist, bảng tiến độ, và "Nhật ký bàn giao" ở cuối.
4. MEMORY.md, mục 13-15: các lỗi quyền macOS đã gặp.

BƯỚC ĐẦU TIÊN
- Chạy git status và git diff --stat. Cây làm việc có nhiều thay đổi CHƯA COMMIT của agent trước;
  đó là công việc cần giữ. Không chạy git checkout, restore, stash, clean hay reset --hard.
- Chạy cargo test -p zgo-core, -p zgo-search, -p zgo-translate, -p zgo-ffi để biết trạng thái thật.
  Nếu khác với TASKS.md thì tin kết quả chạy và sửa lại TASKS.md.
  zgo-windows và vỏ macOS có thể chưa biên dịch được; đó là việc của T4 và T8-T10.
- Nhánh cục bộ backup/v0.0.7-wip chỉ là bản chụp dự phòng. Đừng làm việc hay push trên nhánh đó.
- Bắt đầu ở task chưa xong đầu tiên theo bảng tiến độ.

CÁCH LÀM
- Làm từng task theo thứ tự phụ thuộc. Với logic mới, viết test trước.
- Số dòng trong tài liệu có thể đã lệch: tìm theo tên hàm.
- Đánh dấu [x] chỉ khi đã chạy lệnh kiểm chứng của bước đó và thấy đạt.
- Test hỏng thì tìm nguyên nhân và sửa mã. Không xóa, bỏ qua hay nới test cho qua.
- Các quyết định ở mục 7 của SPEC.md đã chốt, không bàn lại. Nếu thấy một quyết định sai thật,
  nêu bằng chứng và hỏi tôi.
- Tự làm liên tục. Chỉ hỏi khi cần quyền, khóa bí mật, hoặc một lựa chọn mà spec không trả lời.

RANH GIỚI
- Hook bàn phím Windows: chỉ try_lock, try_send, catch_unwind. Không khóa chờ, không IPC.
- Ô mật khẩu và chế độ nhập bảo mật của hệ điều hành: zGo tự tắt, không tìm cách vượt qua.
- Không ghi đè /Applications/zGo.app. Chỉ build vào dist/.
- Không thêm lại điều kiện CGPreflightListenEventAccess() vào installEventTap().
- Không ghi phím gõ, clipboard hay nội dung dịch vào nhật ký. Không commit bí mật.
- Không làm các mục "Ngoài phạm vi" trong SPEC.md.

KHI XONG MỌI TASK
Làm T12 rồi T14 đúng quy trình mục 3 của AGENTS.md: tăng phiên bản một lần, fmt, clippy, test,
build Windows và macOS, cập nhật tài liệu, đồng bộ brain, commit, push origin main.
Nếu fmt, clippy, test hoặc build còn lỗi thì không push; báo cho tôi.

KHI PHẢI DỪNG GIỮA CHỪNG
Thêm một dòng vào "Nhật ký bàn giao" trong TASKS.md: task, việc đã xong, lệnh cuối và kết quả,
việc kế tiếp. Cập nhật bảng tiến độ.

BÁO CÁO CUỐI
Nêu việc đã làm, lệnh kiểm chứng và kết quả thật, ca gõ tay nào chưa chạy, chỗ nào lệch spec và vì sao.
Không ghi "đạt" cho thứ chưa chạy.
```

## Prompt ngắn cho một task riêng

Dùng khi muốn chia việc. Không cho hai agent cùng sửa một thư mục làm việc. T4–T7 (Windows) và T8–T10 (macOS) độc lập về tệp, nhưng chỉ chia song song sau khi T1–T3 đã xong và đã commit.

```text
Làm đúng task <T?> trong docs/upgrade-v0.0.7/TASKS.md của kho zGo, không làm task khác.
Đọc AGENTS.md, SPEC.md (cùng thư mục) và phần Global Constraints, Review Focus của TASKS.md trước.
Cây làm việc có thay đổi chưa commit cần giữ: không checkout, restore, stash, clean, reset --hard.
Kiểm chứng bằng các lệnh ghi trong task, đánh dấu [x] từng bước đã đạt, thêm một dòng vào
"Nhật ký bàn giao". Không tăng phiên bản, không push. Báo cáo bằng tiếng Việt.
```
