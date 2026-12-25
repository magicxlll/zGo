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
zGo v2 — Hướng dẫn chạy thử (Portable)
======================================

1. Khởi chạy
   - Double-click vào `zgo-x64.exe` (hoặc `zgo-arm64.exe` trên máy Windows ARM64).
   - Không cần cài đặt, không bật cửa sổ CMD đen.
   - Biểu tượng `V` (Tiếng Việt) hoặc `E` (Tiếng Anh) sẽ xuất hiện ở khay hệ thống (góc dưới bên phải).

2. Phím tắt mặc định
   - Chuyển nhanh Việt / Anh: theo cấu hình (mặc định Ctrl+Shift, có thể đổi sang Alt+Z hoặc Alt+Shift trong Cài đặt).
   - Cứu chữ (khôi phục từ vừa gõ): Ctrl+Shift+R.
   - Chuyển mã nhanh Clipboard (TCVN3 -> Unicode): Ctrl+Shift+F6.

3. Mở Cài đặt & Menu khay hệ thống
   - Click trái (hoặc double-click) biểu tượng `V`/`E` để mở cửa sổ Cài đặt.
   - Click phải để bật/tắt Tiếng Việt, đổi kiểu gõ (Telex / VNI / Simple Telex / Telex W / VIQR), chuyển mã Clipboard, khởi động lại Hook, bật/tắt khởi động cùng Windows hoặc Thoát.

4. Cách thoát
   - Click phải biểu tượng zGo ở khay hệ thống -> chọn "Thoát".

5. Lưu ý về WebView2
   - Windows 11 đã tích hợp sẵn Microsoft Edge WebView2 Runtime.
   - Nếu máy Windows 10 chưa có WebView2 Runtime, cửa sổ Cài đặt sẽ thông báo nhẹ nhàng nhưng bộ gõ và menu khay hệ thống vẫn hoạt động đầy đủ 100%.
   - Bạn có thể tải WebView2 Evergreen Bootstrapper miễn phí từ Microsoft nếu muốn mở giao diện Cài đặt.
EOF

echo "==> Done! Output in $DIST_DIR:"
ls -lh "$DIST_DIR"
