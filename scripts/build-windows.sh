#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT_DIR"

DIST_DIR="$ROOT_DIR/dist/windows"
mkdir -p "$DIST_DIR"

echo "==> Building zGo Windows x64 (x86_64-pc-windows-msvc)..."
cargo xwin build --release \
  --target x86_64-pc-windows-msvc \
  -p zgo-windows \
  --xwin-arch x86_64,aarch64

cp "$ROOT_DIR/target/x86_64-pc-windows-msvc/release/zgo.exe" "$DIST_DIR/zgo-x64.exe"
echo "    Copied: $DIST_DIR/zgo-x64.exe"

echo "==> Building zGo Windows ARM64 (aarch64-pc-windows-msvc)..."
if cargo xwin build --release \
  --target aarch64-pc-windows-msvc \
  -p zgo-windows \
  --xwin-arch x86_64,aarch64; then
  cp "$ROOT_DIR/target/aarch64-pc-windows-msvc/release/zgo.exe" "$DIST_DIR/zgo-arm64.exe"
  echo "    Copied: $DIST_DIR/zgo-arm64.exe"
else
  echo "    Warning: ARM64 build failed (skipping zgo-arm64.exe)."
fi

cat > "$DIST_DIR/README-TEST.txt" <<'EOF'
zGo v0.0.15 — Hướng dẫn chạy thử (Portable)
==========================================

1. Khởi chạy
   - Nhấn đúp vào `zgo-x64.exe` (hoặc `zgo-arm64.exe` trên máy Windows ARM64) sẽ mở ngay bảng **Thiết lập nhanh** (380×500) ở giữa màn hình và thêm biểu tượng `V`/`E` vào khay hệ thống.
   - Nếu trước đó có phiên bản cũ đang chạy nền hoặc bị kẹt, bản mới sẽ tự động thay thế sạch sẽ mà không cần đóng thủ công (trừ khi bản cũ chạy ở quyền Quản trị viên — khi đó zGo sẽ hiện thông báo hướng dẫn).
   - Không cần cài đặt, không bật cửa sổ dòng lệnh đen.
   - Nhật ký khởi chạy & chẩn đoán lỗi (không lưu phím gõ hay nội dung clipboard): `%LOCALAPPDATA%\zGo\zgo.log`.
   - Tham số dòng lệnh tùy chọn: `--background` (chỉ chạy khay hệ thống), `--advanced` (mở thẳng Thiết lập chuyên sâu), `--replace` (buộc khởi động lại).

2. Giao diện kép (Thiết lập nhanh & chuyên sâu)
   - Click trái (hoặc nhấn đúp) biểu tượng `V`/`E` ở khay hệ thống để mở bảng **Thiết lập nhanh** (380×500).
   - Trong bảng nhanh, nhấn nút **"Thiết lập chuyên sâu →"** (hoặc chọn từ menu chuột phải) để mở cửa sổ cấu hình đầy đủ.
   - Click phải vào biểu tượng khay để chuyển nhanh Việt/Anh, chọn kiểu gõ (Telex / VNI / Simple Telex / Telex W / VIQR), chuyển mã Clipboard, làm mới bộ bắt phím, kiểm tra cập nhật, bật/tắt khởi động cùng Windows hoặc Thoát.

3. Phím tắt mặc định
   - Chuyển nhanh Việt / Anh: theo cấu hình (mặc định Ctrl+Shift, có thể đổi sang Alt+Z hoặc Alt+Shift trong Cài đặt).
   - Cứu chữ (khôi phục từ vừa gõ): Ctrl+Shift+R.
   - Chuyển mã nhanh Clipboard (TCVN3 → Unicode): Ctrl+Shift+F6.

4. Tính năng thông minh & Chế độ Terminal/IDE
   - **Chế độ Terminal/IDE**: Tự động phát hiện cửa sổ dòng lệnh và trình soạn code, sử dụng cơ chế xóa/chèn ký tự an toàn có giãn nhịp theo cấu hình để tránh lỗi ký tự lạ khi gõ tiếng Việt nhanh.
   - **Gợi ý hoàn thành dòng (Ghost Inline Tab)**: Hiển thị gợi ý mờ cạnh con trỏ soạn thảo; nhấn `Tab` để nhận gợi ý, nhấn `Esc` hoặc di chuyển con trỏ/click chuột để ẩn.
   - **Enter thông minh**: Tự động chuẩn hóa nội dung dòng trước khi xuống dòng ở các ô soạn thảo thông thường (có thể bật/tắt trong Cài đặt).
   - **Backspace gia tốc**: Giữ phím `Backspace` để xóa nhanh hơn theo tốc độ tùy chỉnh.
   - **Cập nhật tự động (OTA)**: Kiểm tra và tải bản cập nhật mới từ menu khay hoặc mục Cập nhật trong Cài đặt, tự động xác minh chữ ký băm SHA-256 trước khi thay thế.

5. Cách thoát
   - Click phải biểu tượng zGo ở khay hệ thống -> chọn "Thoát".

6. Lưu ý về giao diện Cài đặt
   - Windows 11 đã tích hợp sẵn thành phần hiển thị giao diện hệ thống.
   - Nếu máy Windows 10 chưa có thành phần hiển thị giao diện hệ thống, zGo sẽ thông báo nhẹ nhàng; bộ gõ và menu khay hệ thống vẫn hoạt động đầy đủ 100%.
EOF

cp "$ROOT_DIR/scripts/windows/zgo-diagnose.ps1" "$DIST_DIR/zgo-diagnose.ps1"
cp "$ROOT_DIR/scripts/windows/zgo-diagnose.cmd" "$DIST_DIR/zgo-diagnose.cmd"
mkdir -p "$DIST_DIR"
cp "$ROOT_DIR/scripts/autocad/AutoZGo.lsp" "$DIST_DIR/AutoZGo.lsp"

echo "==> Done! Output in $DIST_DIR:"
ls -lh "$DIST_DIR"
