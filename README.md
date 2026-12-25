# zGo v2

Bộ gõ tiếng Việt mã nguồn mở viết bằng **Rust** (`edition = 2024`), chạy **Windows (1 file portable)** và **macOS (`zGo.app`)**, xây dựng trên lõi gõ đã kiểm chứng [`ngosen-bamboo`](https://github.com/ngosen/ngosen) kết hợp giao diện tối giản **Dark / Light** ngoại tuyến.

> Phiên bản v0.1 TSF cũ được lưu trữ an toàn tại nhánh `archive/v0.1-tsf`.

## Tính năng nổi bật

- **1 file Windows portable, chạy ngay không cần cài:** `dist/windows/zgo-x64.exe` (~4.4 MB) và `zgo-arm64.exe` (~4.0 MB), liên kết tĩnh CRT (không cần `vcruntime140.dll`), không cửa sổ CMD đen, không nạp DLL vào Explorer nên không gây treo máy.
- **macOS native nhẹ gọn:** `dist/macos/zGo.app` (Swift thuần + `WKWebView` + `CGEventTap` có timeout AX 0.1s), liên kết tĩnh `libzgo_ffi.a`.
- **Lõi `ngosen-bamboo` mạnh mẽ & kiểm thử chặt:** Hỗ trợ Telex, VNI, Simple Telex, Telex W, VIQR; đặt dấu mới (`hoà/thuý`) & cũ (`hòa/thúy`); tự khôi phục từ tiếng Anh (`windows`, `issue`, `test`); gõ `w → ư`, phím ngoặc `[ ]`, Gõ ngắn, Teencode, Gõ tắt (Macros), Cứu chữ (`Ctrl+Shift+R`), SmartSwitch theo ứng dụng, Chuyển mã Clipboard (`Unicode ↔ TCVN3 ↔ VNI Windows`).
- **Giao diện tối giản Light / Dark ngoại tuyến:** Thiết kế theo trường phái *Tactile Ink & Warm Paper* ([`docs/design/PHILOSOPHY.md`](docs/design/PHILOSOPHY.md), [`docs/design/DESIGN.md`](docs/design/DESIGN.md)), 100% SVG nội tuyến, không CDN, không quảng cáo, không thu thập dữ liệu.

## Cấu trúc kho mã nguồn

- `crates/zgo-core/` — Lõi OS-agnostic bọc `ngosen-bamboo`, cấu hình JSON atomic, từ điển offline nhúng tĩnh, diff tối thiểu, unit & corpus tests.
- `crates/zgo-ui/` — Giao diện HTML/CSS/JS tự chứa offline dùng chung cho Windows WebView2 & macOS WKWebView.
- `crates/zgo-ffi/` — Giao diện C99 (`staticlib` + `include/zgo_ffi.h`) bọc `catch_unwind` cho macOS.
- `crates/zgo-windows/` — Ứng dụng Windows portable (Hook thread không block, Sender thread `SendInput`, Focus/SmartSwitch watcher, Win32 Tray `V`/`E`, Settings WebView2 on-demand).
- `platforms/macos/` — Vỏ Swift mỏng (`CGEventTap`, `NSStatusItem`, `WKWebView`).
- `assets/` — Từ điển offline (`english-common.txt`, `keep-words.txt`), icons đa kích thước, poster nhận diện.
- `docs/design/` — Tài liệu triết lý thiết kế & hệ thống token Light/Dark.

## Build từ mã nguồn

```bash
# Kiểm thử & lint
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Build Windows portable (cross-compile từ macOS bằng cargo-xwin)
./scripts/build-windows.sh

# Build macOS app bundle
./scripts/build-macos.sh
```

## Giấy phép

Phát hành theo **[GPL-3.0-or-later](LICENSE)** (kế thừa `ngosen-bamboo` và `timsen`). Các giấy phép thành phần đi kèm nằm trong [`LICENSES/`](LICENSES/).
