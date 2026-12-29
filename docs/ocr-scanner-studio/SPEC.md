# zGo — Đặc tả Tài liệu, Quét CamScanner, OCR & Trích xuất AI → Excel (`docs/ocr-scanner-studio/`)

> Nền xuất phát: **`zGo v0.0.23`** (Rust edition 2024, MSRV 1.88, `GPL-3.0-or-later`, Windows portable `+crt-static` x64 `20 MB` / arm64 `17 MB`, macOS `24 MB` signed cố định, UI *Warm Paper & Matte Ink* + *Liquid Glass*).
> Tệp đi kèm: [`TASKS.md`](TASKS.md) (checklist triển khai 3 giai đoạn) · [`../OCR_SCANNER_RESEARCH.md`](../OCR_SCANNER_RESEARCH.md) (tổng hợp khảo sát & đối chiếu mã nguồn mở 2025–2026).
> Luật bắt buộc của kho: [`../../AGENTS.md`](../../AGENTS.md). Khi spec này mâu thuẫn với `AGENTS.md`, `AGENTS.md` thắng.

---

## 1. Mục tiêu & Phạm vi (đã chốt qua phỏng vấn)

Biến zGo thành công cụ desktop **quét tài liệu kiểu CamScanner, OCR PDF scan / chữ viết tay tiếng Việt, giữ nguyên hình ảnh/bố cục/format và trích xuất dữ liệu theo yêu cầu tổng hợp ra Excel** — nhưng vẫn giữ binary chính gọn nhẹ, chính sách 0đ, đa nền tảng Windows/macOS và tuân thủ tuyệt đối an toàn/bảo mật `s1`.

| Giai đoạn | Phạm vi chính | Dung lượng tăng thêm vào binary gốc | Trạng thái thiết kế |
| :--- | :--- | :--- | :--- |
| **Phase 1 — MVP** *(Ưu tiên triển khai ngay)* | • Cửa sổ độc lập **`scanner.html`** (`1080×700`, min `840×540`, phím tắt `alt_shift_s`) kèm đẩy ảnh 1 chạm qua lại với `capture.html`.<br>• **Crate mới `crates/zgo-ocr`** (100% thuần Rust, 0 C deps, 0 `tokio`/`reqwest`).<br>• **CamScanner thuần Rust:** tự bắt 4 góc cơ bản, kéo lưới 4 điểm + kính lúp 3×, `8×8 DLT Homography`, `jdeskew` 2D FFT, tách trang sách đôi, xóa viền đen, 5 bộ lọc (*Gốc*, *Magic Color*, *Tài liệu sạch*, *Đen trắng Sauvola*, *Xám*), lưới thumbnail trang ảo, **Ignore Area** cho cả batch.<br>• **Digital PDF Fast Path + Native OS OCR (3 tầng):** macOS `PDFKit` + `Vision` (`#available(macOS 26, *)` `RecognizeDocumentsRequest` / fallback `VNRecognizeTextRequest` sửa `vi-VN`), Windows `pdf_oxide` (hoặc `oxidize-pdf`) cho text layer + `Windows.Data.Pdf` **chỉ** để rasterize + `Windows.Media.Ocr` (kiểm tra gói `Language.OCR~~~vi-VN`).<br>• **Xuất giữ định dạng:** **Searchable PDF** (`pdf-writer`, `3 Tr` + `/ToUnicode` CMap UTF-8 VN, bảo vệ PDF đã ký số), **Word (`.docx`)**, **Markdown (`.md`)**, **Excel (`.xlsx` 3 sheet)**.<br>• **AI Extraction → Excel:** 5 preset VN + prompt tiếng Việt → **Schema Compiler + xem/chỉnh cột trước khi chạy** → chunking `lopdf` + `carry_over_context` → SAP-lite JSON repair + Deterministic Rust Verifier (kế toán/MST/ngày/`_evidence`) + Retry (max 2) → JSONL Checkpoint/Resume → `.xlsx` 3 sheet (`Tong_Hop`, `Chi_Tiet`, `Nhat_Ky_Kiem_Tra`) + Conditional Formatting.<br>• **AI Auth:** BYOK API Key (Gemini Native PDF, OpenAI, Claude, Local VLM Ollama/LM Studio) tái dùng `SecretVault` + **CLI Agent Subprocess Bridge chỉ đọc** (`claude -p`, `gemini -p`, `codex exec`, `opencode run`).<br>• **Privacy Gate cấp phiên (fail-closed):** `Cục bộ 100% (Tài liệu mật)` vs `AI Tăng cường (Tài liệu thường)`. | **~1–2 MB** *(trần chấp nhận `<= 2.5 MB`)* | **Đầy đủ chi tiết — sẵn sàng code (`T0–T10`)** |
| **Phase 2 — Gói Offline Tải Rời & Lens Overlay** | • Trình quản lý model tải rời qua **`zai.zit.io.vn`** hoặc GitHub Releases (kiểm tra SHA-256, ghi nguyên tử) vào thư mục chung `zApp/ai_models/zgo-ocr/`.<br>• **Pack A — Scanner Pro ONNX (~28–43 MB, MIT/Apache-2.0):** `DocAligner` (`lcnet100`, 4.8 MB) + `PP-LCNet_x1_0_doc_ori` (6.8 MB) + `UVDoc` (~16 MB FP16 / 31.7 MB FP32) chạy qua `ort` **`load-dynamic`** (`ORT_DYLIB_PATH`).<br>• **Pack B — OCR & Layout Offline (0 Python):** `oar-ocr` (`PP-OCRv6` + `PP-DocLayoutV4` cắt hình minh họa tự động + `PP-StructureV3`/`RapidTable`) và `oar-ocr-vl` (`candle`: `PaddleOCR-VL-1.8` 0.9B, `GLM-OCR` 0.9B, `LightOnOCR-3` 0.8B/1B, `MonkeyOCRv2` 0.6B); tùy chọn runner 2-stage ONNX `VietOCR` (`encoder.onnx` + `decoder.onnx`).<br>• **Interactive Lens Overlay + Dịch đè tại chỗ + Pin-to-Screen** + tùy chọn `MI-GAN` (~30 MB) inpainting.<br>• **Append-to-Template `.xlsx`** (`umya-spreadsheet`). | **0 MB** trên binary gốc | Đặc tả kiến trúc (`T11–T13`) |
| **Phase 3 — Hệ sinh thái Mở rộng** | • **OpenRouter OAuth PKCE** (`127.0.0.1`, 0 đăng ký app) & **OpenAI "Sign in with ChatGPT" PKCE** (`chatgpt.tokens.use.direct`).<br>• **ACP Client** (`agent-client-protocol` Rust crate) giữ warm session cho batch lớn.<br>• Cầu nối HTTP loopback tới **`MinerU` / `Docling`** người dùng tự chạy cục bộ (`127.0.0.1`). | **0 MB** trên binary gốc | Định hướng tích hợp (`T14`) |

**Ngoài phạm vi (không làm lén):**
- Không nhúng Python, PyTorch, Node.js, OpenCV C++, Tesseract C++, MuPDF (`AGPL-3.0`), `pdfium` tĩnh, hay weights `Open RAIL-M` (`Marker`/`Surya`/`Chandra`) vào binary chính.
- Không đọc trộm, trích xuất hoặc chuyển tiếp OAuth token từ `~/.claude`, `~/.gemini`, `~/.codex`, `~/.config/opencode` hay cookie trình duyệt.
- Không xây hệ thống quản lý tài liệu doanh nghiệp (DMS) server đa người dùng hay watch-folder chạy nền 24/7 trong Phase 1.
- Không xử lý vượt cơ chế bảo vệ PDF có mật khẩu hoặc chữ ký số (luôn cảnh báo và giữ nguyên file gốc).

**Quy mô vận hành mục tiêu:** **1–50 file/lô, 1–100 trang/file** (PDF scan, PDF điện tử, ảnh PNG/JPG/WebP, ảnh chụp chữ viết tay), có ước tính token/chi phí trước khi chạy và checkpoint/resume khi rớt mạng hoặc chạm giới hạn tốc độ.

---

## 2. Ràng buộc Bất biến của zGo

1. **Cách ly lõi gõ phím:** `crates/zgo-core` giữ **0 I/O** trên hot path. `zgo-ocr` là crate độc lập, không nằm trên đường đi của hook `WH_KEYBOARD_LL` hay `CGEventTap`. Việc bổ sung duy nhất vào `zgo-core` là trường cấu hình `scanner_hotkey` (mặc định `"alt_shift_s"`).
2. **Không kéo runtime async/HTTP nặng:** `crates/zgo-ocr` **không** phụ thuộc `tokio` hay `reqwest`. HTTP payload được dựng thành dữ liệu thuần và gửi qua lớp transport native (`WinHttpTransport` trên Windows, `URLSession` trên macOS).
3. **Cross-compile Windows `+crt-static`:** Mọi crate Phase 1 trong `crates/zgo-ocr` phải là **100% thuần Rust (0 C deps)** để biên dịch sạch qua `cargo xwin` cho cả `x86_64-pc-windows-msvc` và `aarch64-pc-windows-msvc` với `-C target-feature=+crt-static` (`/MT`). Phase 2 khi dùng `ort` **bắt buộc** dùng feature `load-dynamic` (`ORT_DYLIB_PATH`), tuyệt đối không link tĩnh prebuilt `/MD` ONNX Runtime.
4. **Hợp đồng FFI an toàn:** Mọi hàm `extern "C"` trong `crates/zgo-ffi/src/ocr.rs` bọc `std::panic::catch_unwind`, kiểm tra null + UTF-8, gắn chú thích `// SAFETY:`, khai báo khớp 1:1 với `crates/zgo-ffi/include/zgo_ffi.h`, và giải phóng chuỗi bằng `zgo_string_free`.
5. **Bất biến UI (`crates/zgo-ui/src/lib.rs` & `docs/design/DESIGN.md`):** `scanner.html` tự chứa 100% offline, khóa đủ 29 tokens Light/Dark + Liquid Glass, **cấm tuyệt đối**:
   - `http://`, `https://`, `@import`, CDN, `Inter`/`Roboto`/`Open Sans`.
   - Emoji (`U+1F300..=1FAFF`, `U+2600..=27BF`, `U+FE0F`), `shadow-md`/`shadow-lg`, `window.confirm`/`window.alert`.
   - **Mọi tên thương hiệu/công cụ bên thứ ba** trên giao diện (không ghi *"CamScanner"*, *"Google Lens"*, *"MinerU"*, *"Docling"*, *"PaddleOCR"*, *"OpenAI"*, *"Gemini"*, *"Claude"*, *"Ollama"*, *"OpenRouter"* — dùng nhãn tiếng Việt trung lập: *"Quét tài liệu"*, *"Nhận diện chữ"*, *"Mô hình AI đám mây"*, *"Mô hình cục bộ"*, *"Trợ lý CLI cục bộ"*).
6. **Bảo mật & ToS 2026 (`s1`):**
   - `PrivacyMode::LocalOnly` phải được cưỡng chế **fail-closed trong lõi Rust** (chặn mọi URL ngoài loopback và mọi CLI agent không chạy cục bộ trước khi phát request).
   - Không bao giờ ghi nội dung tài liệu, ảnh, kết quả OCR hay API key vào `zgo.log` hoặc `stdout`.
   - Mọi artifact phát hành phải qua `python3 scripts/release_scan.py` (mã thoát `0`, không cờ bỏ qua); không đặt chuỗi giống API key thật trong code/test/doc.
   - Không bao giờ gọi CLI agent kèm `--yolo` / `--dangerously-skip-permissions`.
7. **Kỷ luật nền tảng:** `GPL-3.0-or-later`; mọi model Pack A/B tải rời phải có giấy phép MIT hoặc Apache-2.0 sạch; không ghi đè `/Applications/zGo.app` khi thử nghiệm (chỉ build vào `dist/`).

---

## 3. Kiến trúc Tổng thể & Phân lớp Crate

```mermaid
flowchart LR
    subgraph Input["Đầu vào (Native Paths — 0 base64 IPC)"]
        I1["Kéo-thả 1–50 PDF / Ảnh"]
        I2["Đẩy 1 chạm từ capture.html"]
        I3["Hộp thoại mở tệp OS"]
    end

    subgraph Gate["Privacy & Tier Router (Fail-Closed)"]
        P["PrivacyMode:\nLocalOnly | CloudAllowed"]
        R{"Loại trang?"}
    end

    subgraph Scan["CamScanner Pipeline (Non-destructive)"]
        S1["Recipe: Xoay · 4 góc · Skew · Split · Filter · Ignore"]
        S2["Phase 1: DLT 8×8 · jdeskew FFT · Sauvola · Magic Color"]
        S3["Phase 2 Pack A: DocAligner · DocOri · UVDoc"]
    end

    subgraph Engine["Lõi OCR & Trích xuất (3 tầng)"]
        E0["Digital PDF Fast Path\nmacOS PDFKit | Win pdf_oxide"]
        E1["OS Native OCR\nVision (vi-VN / macOS 26+) | WinRT OCR"]
        E2["Phase 2 Pack B\noar-ocr (PP-OCRv6 + DocLayoutV4) | oar-ocr-vl"]
        E3["AI Extraction (CloudAllowed / Loopback)\nBYOK API · Local VLM · CLI Read-Only Bridge"]
    end

    IR["DocumentIr (Middle JSON)\npages · blocks · lines · words · tables · figures"]
    VER["SAP JSON Repair + Rust Verifier\n(SL×ĐG, VAT, MST, Ngày, _evidence) + Retry ≤2"]

    subgraph Out["Xuất đa định dạng & Kiểm toán"]
        O1["Searchable PDF (3 Tr + /ToUnicode)"]
        O2["Word (.docx) & Markdown (.md)"]
        O3["Excel 3 Sheet (.xlsx)\nTong_Hop · Chi_Tiet · Nhat_Ky_Kiem_Tra"]
        O4["Phase 2: Lens Overlay & Dịch đè"]
    end

    Input --> Gate --> R
    R -->|PDF điện tử có text| E0 --> IR
    R -->|PDF scan / Ảnh / Viết tay| S1 --> S2 --> S3
    S2 --> E1 --> IR
    S3 --> E2 --> IR
    S2 --> E3 --> VER --> O3
    E0 --> VER
    IR --> O1 & O2 & O4
    IR --> VER
```

### Bố trí mô-đun theo lớp

| Crate / Thành phần | Vai trò & Thay đổi | Ràng buộc phụ thuộc |
| :--- | :--- | :--- |
| **`crates/zgo-ocr`** *(Mới)* | Lõi thuần Rust: `ir.rs`, `recipe.rs`, `privacy.rs`, `perspective.rs`, `jdeskew.rs`, `filters.rs`, `spread_split.rs`, `quad_detect.rs`, `pdf_text.rs`, `table_heuristic.rs`, `export_pdf.rs`, `export_docx.rs`, `export_md.rs`, `export_xlsx.rs`, `schema.rs`, `chunker.rs`, `providers.rs`, `verify.rs`, `checkpoint.rs`, `cli_bridge.rs`. | Chỉ pure-Rust (0 C deps, 0 `tokio`/`reqwest`): `serde`, `serde_json`, `thiserror`, `sha2`, `image` (`default-features = false`, chỉ `png`/`jpeg`/`webp`), `rustfft`, `lopdf`, `pdf_oxide` *(hoặc `oxidize-pdf` — xác minh MSRV 1.88 ở T0)*, `pdf-writer`, `rust_xlsxwriter`, `docx-rs` *(kiểm tra 0 C-sys ở T0; fallback OOXML writer thuần Rust trên `flate2` `rust_backend` nếu kéo `bzip2-sys`/`zstd-sys`)*. |
| **`crates/zgo-core`** *(Tối thiểu)* | Thêm `scanner_hotkey` (mặc định `"alt_shift_s"`) vào `config.rs`, đưa vào `find_hotkey_conflicts`. **Không** đụng `session.rs` hay `lexicon.rs`. | Giữ nguyên 0 I/O trên hot path. |
| **`crates/zgo-ffi`** | Thêm `src/ocr.rs` (`ZgoOcrSession` + hàm `zgo_ocr_*`) và cập nhật `include/zgo_ffi.h`. | Tái dùng `zgo_string_free`. |
| **`crates/zgo-ui`** | Thêm `assets/scanner.html` (`SCANNER_HTML`), nối nút 1 chạm trên `capture.html` & `compact.html`, thêm mục phím tắt/cấu hình OCR trong `index.html`, mở rộng invariant tests trong `src/lib.rs`. | Đủ 29 tokens Light/Dark + Liquid Glass, 0 URL/CDN/emoji/tên bên thứ ba. |
| **`crates/zgo-windows`** | • Hợp nhất logic OCR bị lặp giữa `ocr.rs` và `capture.rs`, bổ sung trả `OcrPage` kèm word bbox + kiểm tra gói `Language.OCR~~~vi-VN`.<br>• Bật feature `Data_Pdf` (chỉ rasterize PDF) & `Win32_UI_Shell_Common` (`IFileOpenDialog`/`IFileSaveDialog`).<br>• Nới `WinHttpTransport` (`translate_service.rs:153`) tách connect timeout `15s` / receive timeout `120–180s` và hỗ trợ body binary.<br>• Thêm `WindowMode::Scanner`, giữ `tao::with_drag_drop(false)` (`webview.rs:1443`) và gắn `wry::WebViewBuilder::with_drag_drop_handler` (`CF_HDROP` → `Vec<PathBuf>`) + `with_custom_protocol("zgo-local", ...)`. | Giữ sạch `+crt-static`, không phá `Capture` state khi OCR/Lens. |
| **`platforms/macos`** | • Sửa bug thiếu `recognitionLanguages = ["vi-VN", "en-US"]` ở `CaptureService.swift:141-159`.<br>• Thêm `OcrService.swift` (`#available(macOS 26, *)` `RecognizeDocumentsRequest`, fallback `VNRecognizeTextRequest` đảo trục `y = 1 - y - h`, và `PDFKit` text + render).<br>• Tách `SecretStore.swift` & `HttpTransport.swift` dùng chung ngoài `TranslateService.swift`.<br>• Thêm `scannerSlot` + `DropAwareWebView: WKWebView` (`registerForDraggedTypes([.fileURL])`) + `NSOpenPanel`/`NSSavePanel`.<br>• Link `-framework PDFKit` và đóng gói `scanner.html` trong `scripts/build-macos.sh`. | Tương thích tối thiểu macOS 12 (`#available` guard cho macOS 14/26). |

> **Xác minh phụ thuộc mới tại `T0`:** trước khi viết logic, chạy `cargo tree -p zgo-ocr --target x86_64-pc-windows-msvc` để chứng minh **0** crate `-sys` C/C++ bị kéo gián tiếp.

---

## 4. Lược đồ Trung gian `DocumentIr` (Middle JSON) & `PageEditRecipe`

Mọi tọa độ `BBox` trong `DocumentIr` được **chuẩn hóa `[0.0, 1.0]` với gốc trên-trái (`origin = top-left`)** để triệt tiêu sai lệch giữa WinRT OCR (pixel gốc trên-trái) và Apple Vision (chuẩn hóa gốc dưới-trái).

```rust
/// Chuẩn hóa [0.0..=1.0], gốc trên-trái.
#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct BBox {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DocumentIr {
    pub doc_id: String,
    pub source_path: String,
    pub source_sha256: String,
    pub source_kind: SourceKind, // DigitalPdf | ScannedPdf | MixedPdf | Image
    pub has_digital_signature: bool,
    pub pages: Vec<PageIr>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageIr {
    pub page_index: u32,       // 0-based
    pub width_px: u32,
    pub height_px: u32,
    pub rotation_deg: u16,     // 0 | 90 | 180 | 270
    pub engine_used: String,   // "pdfkit" | "pdf_oxide" | "vision_doc" | "vision_text" | "winrt" | "pp_ocr_v6" | "vlm"
    pub confidence: f32,       // 0.0..=1.0
    pub warnings: Vec<String>, // vd: "print_only_engine_on_handwriting"
    pub blocks: Vec<BlockIr>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BlockIr {
    Heading { level: u8, reading_order: u32, bbox: BBox, lines: Vec<LineIr> },
    Paragraph { reading_order: u32, bbox: BBox, lines: Vec<LineIr> },
    List { ordered: bool, reading_order: u32, bbox: BBox, items: Vec<Vec<LineIr>> },
    Table { reading_order: u32, bbox: BBox, rows: u32, cols: u32, cells: Vec<TableCell> },
    Figure { reading_order: u32, bbox: BBox, caption: Option<String>, crop_asset_id: Option<String> },
    Header { bbox: BBox, text: String },
    Footer { bbox: BBox, text: String },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LineIr {
    pub bbox: BBox,
    pub text: String,
    pub words: Vec<WordIr>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordIr {
    pub bbox: BBox,
    pub text: String,
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TableCell {
    pub row: u32,
    pub col: u32,
    pub rowspan: u32,
    pub colspan: u32,
    pub text: String,
    pub bbox: Option<BBox>,
    pub confidence: Option<f32>,
}
```

### Non-destructive `PageEditRecipe`
Ảnh gốc độ phân giải cao **không bao giờ bị ghi đè**. Mọi chỉnh sửa chỉ lưu thành công thức JSON nhỏ gọn và được commit bằng Rust khi chạy OCR hoặc xuất file:

```rust
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageEditRecipe {
    pub rotation_deg: u16,          // 0 | 90 | 180 | 270
    pub quad: Option<[[f32; 2]; 4]>,// TL, TR, BR, BL chuẩn hóa [0..1]
    pub skew_deg: f32,              // -45.0..=45.0 (do jdeskew tính hoặc tay)
    pub split_spread_x: Option<f32>,// 0.25..=0.75 khi tách 2 trang sách đôi
    pub trim_dark_borders: bool,
    pub filter: ScanFilter,         // Original | MagicColor | CleanDoc | AdaptiveBw | Grayscale
    pub contrast: f32,              // 0.5..=2.0 (mặc định 1.0)
    pub brightness: f32,            // -0.5..=0.5 (mặc định 0.0)
    pub ignore_regions: Vec<BBox>,  // Ignore Area áp dụng riêng hoặc đồng bộ cả batch
    pub selected: bool,
}
```

---

## 5. Phân hệ CamScanner & Quản lý Trang PDF

### 5.1. Pipeline thuần Rust — Phase 1 (`< 800 KB` vào binary, ảnh 2K `< 60 ms`)
Học tinh hoa từ `ossappscollective/OSS-DocumentScanner` (MIT), `phamquiluan/jdeskew` (MIT), `ScanTailor Advanced` & `unpaper` (GPL):

1. **Xoay trang & Tách trang sách đôi (`spread_split.rs`):** Tìm rãnh sáng/tối dọc trung tâm (`0.35..0.65` chiều rộng) bằng vertical projection valley để tự tách đôi trang sách mở thành 2 trang logic độc lập; hỗ trợ người dùng kéo chỉnh đường cắt. Tùy chọn cắt viền đen mép máy scan bằng mật độ pixel tối sát 4 cạnh.
2. **Tự bắt 4 góc (`quad_detect.rs`):** Ảnh thu nhỏ cạnh dài `640px` → grayscale → Gaussian blur → gradient/Canny đơn giản → gom biên/tìm tứ giác lồi có điểm diện tích + vuông góc cao nhất. Nếu độ tự tin thấp, giữ `[0,0],[1,0],[1,1],[0,1]` để người dùng kéo tay.
3. **Kéo lưới 4 điểm & Kính lúp trên UI (`scanner.html`):** Kéo 4 chốt trên canvas kèm lưới chia 3×3 canh thẳng dòng chữ; khi đang giữ chốt, hiển thị **kính lúp (loupe) phóng to 3× ở góc đối diện** tránh bị con trỏ che khuất mép giấy.
4. **Nắn phối cảnh (`perspective.rs`):** Giải hệ phương trình tuyến tính **`8×8` DLT (Direct Linear Transform)** bằng khử Gauss chọn phần tử trụ (partial pivoting) để tìm ma trận homography $3 \times 3$ → nội suy song tuyến tính/bicubic về khung chữ nhật đích `(W × H)` trên ảnh độ phân giải gốc.
5. **Chỉnh nghiêng tự động (`jdeskew.rs`):** Port thuật toán Adaptive Radial Projection trên phổ biên độ **2D FFT** bằng `rustfft` (~120 LOC, `< 30 ms` cho vùng mẫu `512×512`): khử thành phần DC trung tâm, chiếu xuyên tâm theo góc tìm đỉnh năng lượng vuông góc với các dòng chữ.
6. **5 Bộ lọc quét nâng cao (`filters.rs`):**
   - `Original`: Ảnh gốc đã nắn phẳng.
   - `MagicColor`: Ước lượng nền sáng không đều bằng **box-blur / morphological closing bán kính lớn** trên kênh độ sáng → chia chuẩn hóa `clamp(I / (Bg + ε) * 255)` (khử sạch bóng tay/bóng đèn) + kéo dãn Levels nhẹ + tăng bão hòa dịu.
   - `CleanDoc`: Làm trắng nền, giữ màu chữ/dấu đỏ sắc nét (rất hợp hóa đơn mộc đỏ).
   - `AdaptiveBw`: Ngưỡng hóa cục bộ **Sauvola / Bradley** (integral image O(1)/pixel) giúp chữ đen sắc nét cả khi một góc bị bóng tối.
   - `Grayscale`: Đen trắng mượt + Unsharp Mask nhẹ tối ưu cho in ấn & OCR.
7. **Xem trước mượt không base64 lớn:** Host trả ảnh preview đã resize cạnh dài `~1600px` qua custom protocol **`zgo-local://page/<doc_id>/<page_idx>?rev=<n>`** (Windows) / URL scheme handler tương ứng (`WKURLSchemeHandler` trên macOS).
8. **Lưới Thumbnail ảo & Ignore Area:** Render lười theo viewport (`PDFKit` / `Windows.Data.Pdf`), chọn nhanh kiểu máy in (`1-3, 5, 8-12`), `Shift+Click`, *Tất cả / Lẻ / Chẵn / Đảo*, kéo đổi thứ tự, xoay 90°, xóa trang trắng (phát hiện tỷ lệ pixel sáng > `99.3%` và phương sai thấp), **Áp dụng recipe sang trang đang chọn / toàn bộ**. **Ignore Area** cho vẽ 1–3 khung loại trừ header/footer/số trang/watermark áp dụng đồng bộ cả batch (học `Umi-OCR`).

### 5.2. Nâng cấp Pack A — *Scanner Pro ONNX* (Phase 2, ~28–43 MB tải rời, MIT/Apache-2.0)
Drop-in vào đúng trait `QuadDetector` / `OrientationDetector` / `Dewarper` của `zgo-ocr` qua `ort` `load-dynamic`:
- **`PP-LCNet_x1_0_doc_ori`** (~6.8 MB, Apache-2.0): tự phát hiện trang lộn `0°/90°/180°/270°`.
- **`DocAligner lcnet100_h_e_bifpn_256_fp32.onnx`** (~4.8 MB, Apache-2.0, `<50 ms` CPU): heatmap regression bắt chuẩn 4 góc ngay cả giấy trắng đặt trên bàn trắng hoặc có ngón tay che góc.
- **`UVDoc`** (~16 MB FP16 / ~31.7 MB FP32, MIT): dự đoán lưới unwarping rồi remap ở độ phân giải gốc để **nắn phẳng sách cong/giấy nhàu** mà vẫn giữ nguyên độ sắc nét của chữ.

---

## 6. Phân hệ OCR, PDF Scan & Chữ viết tay tiếng Việt (3 Tầng)

### 6.1. Tier Routing cho từng trang PDF
1. **Kiểm tra chữ ký số (`has_digital_signature`):** dò `/Sig` / `/ByteRange` qua `lopdf` (chỉ đọc). Nếu có, hiện banner cảnh báo màu hổ phách và **cấm ghi đè file gốc** (học `Paperless-ngx` / `OCRmyPDF`).
2. **Digital PDF Fast Path (0 OCR, chính xác 100%):**
   - **macOS:** `PDFKit` (`-framework PDFKit`, 0 MB) đọc cả `PDFPage.string`, `characterBounds` lẫn render ảnh preview.
   - **Windows:** **Tuyệt đối không dùng `Windows.Data.Pdf` để đọc text** (API WinRT này *chỉ* render ảnh). Dùng crate thuần Rust **`pdf_oxide`** *(hoặc `oxidize-pdf`)* để đọc vector text + bbox + tiếng Việt Unicode; dùng `Windows.Data.Pdf` **chỉ** để rasterize trang thành ảnh bitmap cho preview và OCR/VLM.
   - Ngưỡng phân loại trang: nếu một trang có text layer Unicode hợp lệ (`>= 30` ký tự không bị lỗi font/tofu ``) và không ép *Chế độ Quét lại / Viết tay*, đi thẳng Fast Path. Trang hỗn hợp (`MixedPdf`) tự định tuyến từng trang riêng biệt.

### 6.2. 3 Tầng OCR & Chiến lược Chữ viết tay tiếng Việt

| Tầng | Động cơ | Tiếng Việt chữ in | Chữ viết tay tiếng Việt | Bố cục / Bảng / Hình | Giai đoạn |
| :--- | :--- | :---: | :---: | :---: | :--- |
| **Tầng 1 (Tốt nhất cho viết tay & hóa đơn khó)** | AI Cloud VLM (`Gemini`, `Claude`, `OpenAI`) · CLI Agent Bridge · Local VLM (`Qwen3-VL`, `Vintern-1B`, `DeepSeek-OCR` qua Ollama/LM Studio) | Xuất sắc | **Rất tốt** *(nhờ ngữ cảnh câu cứu dấu hỏi/ngã)* | Xuất sắc | **Phase 1** *(khi `CloudAllowed` hoặc Loopback)* |
| **Tầng 2 (Offline chuyên sâu, 0 Python)** | **Pack B:** `oar-ocr` (`ort` `load-dynamic`): `PP-OCRv6` (50 ngôn ngữ gồm VN) + `PP-DocLayoutV4` + `RapidTable`/`PP-StructureV3`; **`oar-ocr-vl` (`candle`, CPU/Metal/CUDA):** `PaddleOCR-VL-1.8` (0.9B), `GLM-OCR` (0.9B), `LightOnOCR-3` (0.8B/1B), `MonkeyOCRv2` (0.6B); tùy chọn 2-stage ONNX `VietOCR` (`encoder`+`decoder`) | Rất tốt (`PP-OCRv6`) | **Khá–Tốt** (`LightOnOCR-3` / `VietOCR` UIT-HWDB CER ~3.2–5.1% trên dòng đã cắt) | **Rất tốt** (`PP-DocLayoutV4` cắt tự động vùng hình minh họa) | **Phase 2** *(tải rời `zai.zit.io.vn` / GitHub Releases, SHA-256)* |
| **Tầng 3 (OS Native Fallback, 0 MB)** | • **macOS:** `#available(macOS 26, *)` dùng `RecognizeDocumentsRequest` (nhận trực tiếp bảng, đoạn, danh sách!); macOS 14–15 fallback `VNRecognizeTextRequest` với `["vi-VN", "en-US"]` *(sửa bug thiếu `recognitionLanguages` ở `CaptureService.swift:141-159`)*.<br>• **Windows:** `Windows.Media.Ocr` (kiểm tra `TryCreateFromLanguage("vi-VN")`; nếu `null`, hiện hướng dẫn cài gói `Language.OCR~~~vi-VN`). | Tốt *(WinRT cần gói `vi-VN` & ảnh thẳng)* | • macOS: Trung bình (dễ sửa nhầm chữ thảo)<br>• **Windows WinRT: KHÔNG hỗ trợ (print-only)** → cảnh báo rõ và gợi ý chuyển sang Local VLM / AI / Pack B | macOS 26+: Bảng gốc; còn lại: heuristic từ word bbox | **Phase 1** *(mặc định `0 MB`, offline)* |

**Lưu trữ & Phân phối Gói Model Phase 2 (tái dùng chuẩn `zapp-brain`):**
- APK/binary gốc giữ sạch **0 MB model**.
- Nguồn tải: `https://zai.zit.io.vn` (Cloudflare R2 manifest.json) hoặc GitHub Releases dự phòng; kiểm chứng **SHA-256 bắt buộc**, ghi file tạm → đổi tên nguyên tử (atomic rename).
- Thư mục chung hệ sinh thái `zApp` để không tải trùng:
  - Windows: `%LOCALAPPDATA%\zApp\ai_models\zgo-ocr\`
  - macOS: `~/Library/Application Support/zApp/ai_models/zgo-ocr/`
- **Chính sách giấy phép model:** chỉ phân phối các weights **MIT / Apache-2.0** (`DocAligner`, `PP-LCNet_doc_ori`, `UVDoc`, `PP-OCRv6`, `PP-DocLayoutV4`, `PaddleOCR-VL-1.8`, `GLM-OCR`, `LightOnOCR-3`, `VietOCR`). Không phân phối weights `Open RAIL-M` (`Marker`/`Surya`/`Chandra`) hay `Qwen Research License`.

### 6.3. Ghép đoạn & Dựng bảng Heuristic (`table_heuristic.rs`, Phase 1)
- Loại bỏ mọi `WordIr` có tâm rơi vào `ignore_regions`.
- 4 chế độ hậu xử lý (học `Umi-OCR` / `NormCap`): *Tự nhiên (đa cột — Gap Tree)*, *Một dòng*, *Giữ thụt lề / Mã nguồn*, *Bảng biểu*.
- Dựng bảng heuristic từ `WordIr.bbox`: gom dòng theo giao cắt trục Y (`>= 0.5 * min_height`), tính biểu đồ khoảng trống dọc (vertical gap histogram) để tìm ranh giới cột, phát hiện ô gộp ngang (`colspan`) khi một từ/cụm vượt qua khe giữa hai cột mà các dòng lân cận tách biệt rõ.

---

## 7. Phân hệ Trích xuất Dữ liệu theo Yêu cầu → Tổng hợp Excel (`.xlsx`)

Học kết hợp kiến trúc của **Google `langextract`** (evidence grounding), **`ExtractThinker`** (schema contract & splitter), **`DocETL`** (map-reduce & entity resolution), **`Instructor`** (validation retry loop), và **`BAML`** (SAP-lite JSON repair).

### 7.1. Quy trình 5 bước (người dùng kiểm soát trước khi tốn token)
1. **Chọn Template hoặc Prompt tiếng Việt:**
   - 5 Preset VN dựng sẵn trong `schema.rs`:
     1. *Hóa đơn GTGT* (`so_hd`, `ky_hieu`, `ngay_hd`, `ten_ncc`, `mst_ncc`, `tien_hang`, `thue_suat`, `tien_thue`, `tong_tien` + `chi_tiet_hang[]`).
     2. *Bảng kê / Sao kê ngân hàng* (`ngay_gd`, `so_tham_chieu`, `dien_giai`, `ghi_no`, `ghi_co`, `so_du`).
     3. *Hợp đồng* (`so_hop_dong`, `ngay_ky`, `ben_a`, `ben_b`, `gia_tri`, `thoi_han`, `dieu_khoan_chinh`).
     4. *Hồ sơ nhân sự / CV* (`ho_ten`, `sdt`, `email`, `vi_tri`, `kinh_nghiem_nam`, `hoc_van`, `ky_nang`).
     5. *Phiếu thu – chi / Ghi chú viết tay* (`loai_phieu`, `so_phieu`, `ngay`, `nguoi_giao_nhan`, `ly_do`, `so_tien`, `ghi_chu`).
   - Hoặc người dùng nhập yêu cầu tiếng Việt tự do → **Schema Compiler** (1 lượt LLM nhanh hoặc rule-based khi offline) sinh **Strict JSON Schema** tách rõ `summary_fields` + tùy chọn `line_items[]` (quan hệ 1-nhiều).
2. **Xem trước Schema & Ước tính Chi phí:** Hiển thị bảng các cột sẽ xuất ra (tên cột, kiểu: `Text | Number | Currency | Date | Percent | Bool`, bắt buộc hay không) để người dùng thêm/bớt/đổi tên **TRƯỚC** khi chạy cả lô. Kèm thanh ước tính: *số file · số trang · ước tính token · provider đang dùng*.
3. **Chunking thông minh & Carry-Over Context (`chunker.rs`):**
   - Provider hỗ trợ Native PDF & PDF `<= 25` trang → gửi thẳng file PDF (giữ nguyên dấu mộc đỏ, bố cục và chữ viết tay).
   - PDF dài `> 25` trang (tới 100+ trang) → tách bằng **`lopdf`** thành cửa sổ **8–10 trang**. Sau mỗi chunk $k$, truyền `open_table_state` (tên cột bảng đang mở + 2 dòng cuối) sang chunk $k+1$ để nối bảng liên trang và khử trùng lặp dòng biên.
   - Local VLM / CLI chỉ nhận ảnh → rasterize PNG bằng `PDFKit` / `Windows.Data.Pdf` (mặc định cạnh dài `1600–2000px` đảm bảo rõ dấu tiếng Việt mà tiết kiệm token).
4. **Constrained Extraction + Repair + Deterministic Rust Verifier (`verify.rs`):**
   - Ưu tiên **native structured outputs** (`response_json_schema` trên Gemini, `response_format: json_schema` `strict: true` trên OpenAI/Local VLM GBNF, `output_config.format` trên Claude, `--json-schema`/`--output-schema` trên CLI).
   - **BAML SAP-lite JSON Repair:** cắt bỏ markdown fences / lời dẫn, vá dấu phẩy dư / ngoặc thiếu nhẹ, ép kiểu số tiền VN (`1.250.000` vs `1,250,000.00`) không tốn thêm lượt gọi LLM.
   - **Bọc metadata Grounding tự động:** mỗi bản ghi luôn mang `_source_file`, `_page`, `_confidence` (`0.0..=1.0`), `_evidence` (trích dẫn ngắn nguyên văn), `_needs_review`, `_review_note`.
   - **Hậu kiểm xác định thuần Rust (0 token):**
     - Kiểm tra số học: `SL × Đơn giá ≈ Thành tiền` (sai số làm tròn `<= 1`), `Σ Thành tiền ≈ Tiền hàng`, `Tiền hàng + Tiền thuế ≈ Tổng thanh toán`.
     - Kiểm tra định dạng VN: MST (`^\d{10}(-\d{3})?$`), ngày (`DD/MM/YYYY` hợp lệ lịch), phát hiện dòng trùng theo `(so_hd, mst_ncc, ngay_hd, tong_tien)`.
     - Đối chiếu `_evidence` với text layer / OCR (nếu có) để hạ điểm `_confidence` nếu có nghi ngờ ảo giác.
   - **Instructor Validation Retry:** nếu JSON sai schema hoặc fail check nghiêm trọng, gửi lỗi cụ thể yêu cầu sửa tối đa **2 lần**. Nếu vẫn lệch, **không bỏ dòng** — giữ lại và đánh dấu `_needs_review = true` kèm lý do tiếng Việt rõ ràng.
   - **Chuẩn hóa thực thể (Entity Resolution nhẹ):** khi nhiều hóa đơn có cùng MST, thống nhất về một cách viết `ten_ncc` phổ biến nhất.
5. **Checkpoint & Resume (`checkpoint.rs`):**
   - Ghi tăng dần vào `<app_data>/ocr_jobs/<job_id>/checkpoint.jsonl` theo khóa `(file_sha256, page_range, schema_hash)`.
   - Mất mạng, `429 Rate Limit` (backoff mũ + jitter), hoặc tắt app → mở lại nhấn **Tiếp tục** chỉ chạy phần chưa xong. Nút **Dọn lịch sử tạm** xóa sạch ảnh tạm và checkpoint.

### 7.2. Cấu trúc File Excel 3 Sheet (`export_xlsx.rs` bằng `rust_xlsxwriter`)
1. **`Tong_Hop` (Master Sheet):** 1 dòng = 1 chứng từ (`Ma_Dong` như `HD-001`, các cột người dùng chốt). Khi có bảng con `Chi_Tiet`, tự chèn cột công thức động **`Doi_Chieu_CT = SUMIF(Chi_Tiet!$A:$A, A2, Chi_Tiet!$H:$H)`** và **`Chenh_Lech = Tong_Tien - Doi_Chieu_CT`**, hàng tổng `=SUM(...)` cuối bảng, freeze header, auto-filter, định dạng số/tiền tệ `#,##0`, ngày `dd/mm/yyyy`, `autofit()` (có trần độ rộng tối đa).
2. **`Chi_Tiet` (Line-Items Sheet — tạo tự động khi schema có mảng con):** Mỗi dòng gắn kèm khóa ngoại `Ma_Dong` + thông tin lặp nhẹ (`So_HD`, `Ngay_HD`, `Ten_NCC`) để tạo PivotTable ngay lập tức; công thức `=So_Luong * Don_Gia`; kèm `Nguon_File`, `Trang`.
3. **`Nhat_Ky_Kiem_Tra` (Audit Sheet):** Danh sách toàn bộ file/trang đã xử lý, trạng thái (`OK` / `Cần kiểm tra` / `Lỗi`), phương thức xử lý, tổng token/thời gian, cảnh báo chữ ký số hoặc thiếu gói ngôn ngữ.
- **Conditional Formatting bắt buộc:**
  - Nền hổ phách nhạt **`#FEF3C7`**: dòng có `Can_Kiem_Tra = TRUE` hoặc `Do_Tin_Cay < 0.80`.
  - Nền đỏ nhạt **`#FEE2E2`**: ô `Chenh_Lech <> 0`.

---

## 8. Phân hệ AI Provider, CLI Agent Bridge & Bảo mật Theo Phiên

### 8.1. BYOK API Key & Local VLM (Phase 1 — Tái dùng `SecretVault`)
Tách helper HTTP dùng chung khỏi luồng dịch (`WinHttpTransport` trên Windows, `URLSession` trên macOS) và khắc phục 3 rào cản đã kiểm toán:
- Nới receive timeout từ trần **`30s`** ([`translate_service.rs:153`](../../crates/zgo-windows/src/translate_service.rs#L153)) lên **`120_000–180_000 ms`** cho tác vụ AI vision/PDF (giữ connect timeout `15_000 ms`), hỗ trợ `body: Vec<u8>` cho Files API / multipart Phase 3.
- Gỡ trần hardcode `"max_tokens": 2048` của Claude ([`providers.rs:369`](../../crates/zgo-translate/src/providers.rs#L369)), cho phép cấu hình `8192–16384` cho trích xuất bảng nhiều dòng.
- Mở getter nội bộ đọc key từ `SharedApp.secrets` (Windows DPAPI `secrets.bin`) và `SecretStore.swift` (macOS `0600` `secrets.json`) — không tạo thêm hộp thoại Keychain lặp.

| Provider | Input PDF / Ảnh | Structured Outputs | Ghi chú |
| :--- | :--- | :--- | :--- |
| **Google Gemini API** *(khuyến nghị #1)* | Inline base64 `<20 MB`; Files API `20 MB–2 GB`; tới **1.000 trang** | `response_json_schema` | Đọc PDF + chữ viết tay tiếng Việt & bảng rất mạnh, chi phí Flash thấp. |
| **Anthropic Claude API** | Native `document` block (100 trang; 600 trang với 1M context, `<=128 MB`) | `output_config.format` | Mạnh suy luận hợp đồng, pháp lý, cấu trúc lồng sâu. |
| **OpenAI Responses/Chat API** | Native `input_file` (`<=100 trang`, `<=50 MB`) | `response_format: { type: "json_schema", strict: true }` | Schema ổn định cao. |
| **Local VLM (OpenAI-compatible)** | Raster PNG qua `PDFKit` / `Windows.Data.Pdf` | `json_schema` → GBNF grammar (Ollama / LM Studio / `llama-server`) | **100% Offline** (chỉ cho phép `http://` trên `localhost`/`127.0.0.1`/`[::1]`); khuyến nghị `Qwen3-VL`, `Vintern-1B`, `Gemma 3`. |

### 8.2. CLI Agent Subprocess Bridge — Chế độ Chỉ đọc (Phase 1)
Tận dụng gói thuê bao AI người dùng đã đăng nhập chính chủ trên máy **mà không đọc trộm token**:

| CLI chính chủ | Cờ gọi non-interactive (chỉ đọc) | Truyền file | Đầu ra có cấu trúc |
| :--- | :--- | :--- | :--- |
| **`claude`** | `claude -p "<prompt>" --output-format json --json-schema '<schema>' --allowedTools Read` | Đường dẫn PDF/ảnh trong thư mục tạm cô lập | Native `--json-schema` |
| **`gemini`** | `gemini -p "<prompt>" --output-format json @<staged_file>` | Native `@file.pdf` / `@image.png` | JSON envelope → Rust repair/verify |
| **`codex`** | `codex exec "<prompt>" --output-schema <schema.json> --json --sandbox read-only --image <pngs>` | Raster PNG (`--image`) | Native `--output-schema` |
| **`opencode`** | `opencode run "<prompt>" --format json --file <staged_file>` | Native `--file` | JSONL stream → Rust repair/verify |

**Kỷ luật an toàn bắt buộc cho Subprocess Bridge (`cli_bridge.rs`):**
1. Tự dò binary trong `PATH` (hoặc đường dẫn người dùng chỉ định đã xác thực là file thực thi hợp lệ). Không thực thi qua shell (`sh -c` / `cmd /c`) — luôn truyền `argv` trực tiếp để chống command injection từ tên file PDF lạ.
2. Tạo thư mục tạm cô lập `<temp>/zgo_ocr_stage_<uuid>/` chỉ chứa bản sao read-only (hoặc hardlink an toàn) của đúng các file trong batch hiện tại và đặt `current_dir` vào đó.
3. Gắn `timeout` (mặc định `180s`/chunk) + nút **Hủy** giết trọn cây tiến trình con (Windows Job Object / macOS process group `killpg`), xóa sạch thư mục stage khi kết thúc hoặc panic (`Drop` guard).
4. **Cấm tuyệt đối** thêm cờ bỏ quyền (`--yolo`, `--dangerously-skip-permissions`) hoặc đọc/scrape file credential của bên thứ ba (`~/.claude`, `~/.gemini`, `~/.codex`, `~/.config/opencode`).

### 8.3. Privacy Gate Fail-Closed Theo Phiên
```rust
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PrivacyMode {
    /// Mặc định an toàn cho tài liệu mật:
    /// chỉ cho phép OS Native OCR, Pack Offline và Loopback (127.0.0.1/localhost/[::1]).
    LocalOnly,
    /// Người dùng chủ động bật cho phiên hiện tại:
    /// cho phép BYOK Cloud API và CLI Agent Bridge.
    CloudAllowed,
}
```
- **Mặc định khi mở cửa sổ mới cho lô tài liệu chưa xác định:** giữ `LocalOnly` (hoặc hiển thị rõ badge nổi bật khi người dùng đã chuyển sang `CloudAllowed` cho phiên hiện tại).
- Trong `LocalOnly`, hàm `assert_transport_allowed(mode, target)` trong lõi Rust **từ chối cứng** mọi URL không phải loopback và mọi CLI Agent không xác nhận là cục bộ; trả lỗi rõ ràng kèm lý do thay vì âm thầm gửi dữ liệu ra ngoài.
- Khi dùng `CloudAllowed`, luôn hiện dòng xác nhận phạm vi ngắn (*"Gửi N trang tới nhà cung cấp đã chọn"*) trước khi chạy batch.

> **Cảnh báo đỏ ToS 2026 (bất biến):** Không xây tính năng đọc/chuyển tiếp OAuth token của Claude Pro/Max hay Gemini CLI/Antigravity (Anthropic chặn cứng từ 04/04/2026; Google khóa tài khoản 02–03/2026). Mọi kết nối gói thuê bao trong Phase 1 chỉ đi qua binary CLI chính chủ ở mục 8.2; OAuth chính thức (OpenRouter PKCE & OpenAI `chatgpt.tokens.use.direct`) nằm ở Phase 3.

---

## 9. Phân hệ Xuất Giữ nguyên Hình ảnh, Bố cục & Format

1. **Searchable PDF (`export_pdf.rs`, thuần Rust `pdf-writer`):**
   - Nhúng ảnh trang đã làm sạch (JPEG chất lượng tùy chọn / Flate cho đen trắng) giữ nguyên **100% ảnh, dấu đỏ, chữ ký, bảng, bố cục gốc**.
   - Chèn lớp chữ tàng hình đúng vị trí từng `WordIr.bbox` bằng toán tử PDF **Text Rendering Mode `3 Tr`** (không fill, không stroke) kèm font tối giản + **`/ToUnicode` CMap UTF-8** hỗ trợ trọn bộ dấu tiếng Việt (mở ra bôi đen, copy, `Ctrl+F` chuẩn như `OCRmyPDF`).
   - Nếu `has_digital_signature == true`: không ghi đè bản gốc; chỉ cho phép *"Lưu bản sao mới..."*.
2. **Word (`.docx`, `export_docx.rs`):**
   - Sinh từ `DocumentIr`: giữ thứ tự đọc đa cột, heading (`H1..H3`), đoạn văn, danh sách, bảng biểu có viền + `rowspan`/`colspan`, header/footer, và nhúng hình minh họa (`BlockIr::Figure`).
   - **Kiểm chứng trung thực về cắt hình minh họa:**
     - Ở **Phase 1**, `Figure` có ảnh cắt từ: (a) **Digital PDF** (trích hình nhúng trực tiếp hoặc rasterize vùng), (b) **`bbox` vùng hình do AI VLM trả về** khi chạy `CloudAllowed`/Loopback, hoặc (c) **vùng do người dùng khoanh thủ công**. OCR native của OS (`WinRT` / `Vision` text) chỉ trả `bbox` của chữ nên không tự tách hình trên ảnh scan thuần.
     - Từ **Phase 2 (Pack B — `PP-DocLayoutV4`)**, mọi trang scan đều được tự động phát hiện và cắt lại hình minh họa/logo/chữ ký độ phân giải cao.
3. **Markdown (`.md`, `export_md.rs`):**
   - Bảng đơn giản xuất GFM (`| ... |`), bảng có `rowspan`/`colspan` xuất HTML `<table>` theo chuẩn `DocumentIr` (không vỡ cấu trúc cột); hình minh họa lưu thư mục `<ten_file>_assets/` và chèn liên kết tương đối.
4. **Excel (`.xlsx`, `export_xlsx.rs`):**
   - Hai chế độ: (a) **Xuất bảng từ `DocumentIr`** (giữ `merge_range`, viền, kiểu số, auto-width) và (b) **Xuất Trích xuất AI 3 Sheet** (mục 7.2).

---

## 10. Thiết kế Giao diện `scanner.html` & Tích hợp Host

### 10.1. Bố cục `crates/zgo-ui/assets/scanner.html` (`1080×700`, min `840×540`)
Tuân thủ 100% *Warm Paper & Matte Ink* + *Liquid Glass* (`DESIGN.md`), 0 đoạn văn hướng dẫn kiểu AI (ưu tiên icon + nhãn ngắn + phím tắt), **0 tên bên thứ ba**:

- **Thanh tiêu đề / Top Bar:** Nút quay lại/đẩy sang `Chụp màn hình` · Công tắc **Chế độ riêng tư** (`Cục bộ 100%` ↔ `AI Tăng cường`) · Bộ chọn **Động cơ OCR/AI** (hiện chấm trạng thái sẵn sàng) · Nút mở tệp & Nút **Chạy**.
- **Cột trái (`240px`) — Hàng đợi Tệp & Lưới Trang:** Dropzone kéo-thả PDF/ảnh, danh sách 1–50 file kèm badge (*PDF điện tử / PDF scan / Có chữ ký / Số trang / Trạng thái*), lưới thumbnail ảo có checkbox, dải trang `1-3,5,8-12`, nút nhanh *Tất cả / Lẻ / Chẵn / Xoay / Tách đôi / Xóa trắng*.
- **Cột giữa (Co giãn) — Canvas Tương tác:** Xem trang ở độ phân giải cao qua `zgo-local://`, kéo 4 góc có kính lúp 3× góc đối diện + lưới 3×3, vẽ **Ignore Area**, đường cắt tách trang đôi, xem lớp highlight `bbox` kiểm tra nhanh, thanh trượt so sánh gốc ↔ đã lọc và thanh zoom.
- **Cột phải (`320px`) — 3 Tab điều khiển gọn:**
  1. **`Quét & Lọc`:** 5 preset bộ lọc có preview nhỏ (*Gốc*, *Magic Color*, *Tài liệu*, *Đen trắng*, *Xám*), thanh sáng/tương phản, nút *Tự nắn & xoay*, *Áp dụng cho trang chọn / tất cả*, *Đẩy ảnh sang Chụp màn hình*.
  2. **`Xuất tài liệu`:** Chế độ ghép đoạn (*Tự nhiên / 1 dòng / Mã nguồn / Bảng*), chọn định dạng (**Searchable PDF / Word / Markdown / Excel bảng**), nút *Lưu tệp...* và thanh tiến độ.
  3. **`Trích xuất Excel`:** Droplist 5 Preset VN + ô nhập yêu cầu tiếng Việt, nút **Tạo cấu trúc cột**, bảng xem/sửa cột trước khi chạy, ước tính token/chi phí, tiến độ + **Tạm dừng / Tiếp tục**, bảng xem trước kết quả có tô màu dòng nghi ngờ + nút **Xuất Excel 3 Sheet**.
- **Liên kết 1 chạm từ các cửa sổ hiện có:**
  - `capture.html`: thêm nút **`Quét & OCR →`** đẩy ảnh đang chụp/chỉnh sang `scanner.html` (và chiều ngược lại *`Chỉnh ghi chú →`*).
  - `compact.html`: thêm lối vào mở nhanh **`scanner.html`** trong cụm tiện ích (giữ nguyên khung gọn không cuộn).
  - `index.html`: thêm phím tắt `scanner_hotkey` (`alt_shift_s`) vào tab **Phím tắt** và mục quản lý AI provider / CLI Agent / Gói mô hình (Phase 2) trong cài đặt.

### 10.2. Native Drag-and-Drop, File Dialogs & IPC mới
- **Windows (`crates/zgo-windows/src/webview.rs`):**
  - Thêm `WindowMode::Scanner` độc lập (sửa luôn lỗi `ocr_image_png` làm mất state `capture.html`).
  - **Giữ nguyên** `.with_drag_and_drop(false)` ở `tao::WindowBuilder` (`webview.rs:1443`).
  - Gắn `wry::WebViewBuilder::with_drag_drop_handler` (`CF_HDROP` → `Vec<PathBuf>`) truyền sự kiện `{ type: "files_dropped", data: { paths } }` thẳng về JS khi ở `WindowMode::Scanner` (0 base64).
  - Đăng ký `with_custom_protocol("zgo-local", ...)` để phục vụ ảnh preview resize (`~1600px`) từ bộ nhớ/cache tạm có kiểm tra chống path traversal (`doc_id` allowlist UUID, chỉ đọc trong thư mục job).
  - Bổ sung `IFileOpenDialog` / `IFileSaveDialog` (`Win32_UI_Shell_Common`).
- **macOS (`platforms/macos/Sources/SettingsWindowController.swift`):**
  - Thêm `scannerSlot` (`ManagedWebWindow` độc lập `1080×700`).
  - Tạo subclass `DropAwareWebView: WKWebView` (`registerForDraggedTypes([.fileURL])`), trả `true` trong `performDragOperation` để chặn WebKit tự mở file PDF, gửi `{ type: "files_dropped", data: { paths } }`.
  - Đăng ký `WKURLSchemeHandler` cho `zgo-local://` và `NSOpenPanel`/`NSSavePanel`.
- **Danh sách lệnh IPC mới (`scanner_*`):**
  `open_scanner`, `send_capture_to_scanner`, `send_scanner_to_capture`, `scanner_pick_files`, `scanner_add_paths`, `scanner_remove_doc`, `scanner_update_recipe`, `scanner_apply_recipe_batch`, `scanner_auto_deskew`, `scanner_auto_quad`, `scanner_run_ocr`, `scanner_export_document`, `scanner_compile_schema`, `scanner_run_extraction`, `scanner_pause_job`, `scanner_resume_job`, `scanner_clear_jobs`, `scanner_list_cli_agents`, `scanner_save_dialog`, `scanner_open_output_file`, `scanner_set_privacy_mode`.

---

## 11. Hợp đồng FFI (`crates/zgo-ffi/src/ocr.rs` & `include/zgo_ffi.h`)

Mọi hàm trả `char*` được giải phóng bằng `zgo_string_free`; lỗi trả `NULL` / `false`. Toàn bộ bọc `std::panic::catch_unwind`, kiểm tra null/UTF-8 và gắn `// SAFETY:`.

```c
typedef struct ZgoOcrSession ZgoOcrSession;

ZgoOcrSession* zgo_ocr_session_new(const char* jobs_dir_utf8);
void           zgo_ocr_session_free(ZgoOcrSession* session);

/* Privacy Gate & Diagnostics */
bool  zgo_ocr_set_privacy_mode(ZgoOcrSession* session, const char* mode_utf8); /* "local_only" | "cloud_allowed" */
char* zgo_ocr_list_cli_agents_json(void);
char* zgo_ocr_probe_pdf_json(const char* path_utf8); /* page_count, has_sig, is_digital per page */

/* CamScanner Pure-Rust Image Processing (0 C deps) */
char* zgo_ocr_detect_quad_json(const uint8_t* rgba, uint32_t w, uint32_t h);
float zgo_ocr_estimate_skew_deg(const uint8_t* rgba, uint32_t w, uint32_t h);
int32_t zgo_ocr_detect_spread_split(const uint8_t* rgba, uint32_t w, uint32_t h); /* <0 if single page */
char* zgo_ocr_apply_recipe_file_json(const char* src_path, const char* dst_path, const char* recipe_json);

/* DocumentIr & Exporters */
char* zgo_ocr_build_doc_ir_json(const char* pages_json, const char* mode_utf8, const char* ignore_regions_json);
char* zgo_ocr_export_json(const char* doc_ir_json, const char* format_utf8, const char* out_path_utf8, const char* options_json);

/* AI Extraction -> 3-Sheet Excel (2-phase HTTP plan/commit like zgo_translator_*) */
char* zgo_ocr_preset_schemas_json(void);
char* zgo_ocr_plan_schema_request_json(const ZgoOcrSession* session, const char* prompt_utf8, const char* provider_json);
char* zgo_ocr_plan_extract_request_json(const ZgoOcrSession* session, const char* job_json, const char* chunk_json, const char* provider_json);
char* zgo_ocr_commit_extract_response_json(ZgoOcrSession* session, const char* job_id, const char* chunk_id, const char* raw_body_utf8, const char* schema_json, const char* evidence_text_utf8);
char* zgo_ocr_run_cli_extract_json(const ZgoOcrSession* session, const char* agent_id, const char* staged_paths_json, const char* prompt_utf8, const char* schema_json, uint32_t timeout_ms);
char* zgo_ocr_export_extract_xlsx_json(const ZgoOcrSession* session, const char* job_id, const char* schema_json, const char* out_path_utf8);
```

---

## 12. Tiêu chuẩn Nghiệm thu, Ngân sách Hiệu năng & Rủi ro

### Tiêu chí Pass Phase 1 (`T0–T10`)
1. **Biên dịch & Test:** `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cc -std=c99 -fsyntax-only -Wall -Wextra -Werror crates/zgo-ffi/include/zgo_ffi.h`, và `cargo xwin clippy` cho cả `x86_64-pc-windows-msvc` và `aarch64-pc-windows-msvc` đạt **0 lỗi, 0 cảnh báo**.
2. **Sạch phụ thuộc & Dung lượng:** `cargo tree -p zgo-ocr --target x86_64-pc-windows-msvc` xác nhận **0** crate `-sys` C/C++; `zgo-x64.exe` không xuất hiện `vcruntime140.dll`; chênh lệch dung lượng binary so với `v0.0.23` (`20 MB` Win x64 / `17 MB` Win arm64 / `24 MB` macOS) **`<= +2.5 MB`**.
3. **Ngân sách tốc độ (đo Release trên ảnh `2048×1536`):**
   - `8×8 DLT Homography` + bộ lọc `MagicColor`/`AdaptiveBw`: **`< 60 ms`/ảnh**.
   - `jdeskew` 2D FFT: **`< 30 ms`/ảnh**.
   - Hot path gõ phím `zgo-core` (`telex_test_suite.csv`): **không đổi** (~`5 µs/key`).
4. **An toàn, UI & Quét bí mật:**
   - Unit test chứng minh `PrivacyMode::LocalOnly` chặn cứng mọi URL ngoài loopback và CLI Agent không cục bộ (fail-closed).
   - Unit test `cli_bridge.rs` chứng minh **không** dùng shell, không chứa `--yolo`/`--dangerously-skip-permissions`, dọn sạch thư mục stage khi kết thúc/lỗi.
   - Unit test `zgo-ui` trên `SCANNER_HTML`: đủ 29 tokens Light/Dark + Liquid Glass, 0 URL/CDN/emoji/tên bên thứ ba.
   - `python3 scripts/release_scan.py` đạt `exit=0`, `block=0`, `errors=0`.
5. **Kiểm chứng thực tế (`T10`):** Ghi rõ `Đạt / Hỏng / Chưa chạy` (không ghi "Đạt" cho ca chưa test trên máy thật) cho: PDF scan tiếng Việt, ảnh chữ viết tay, lô hóa đơn 1-nhiều ra `.xlsx` 3 sheet (đối chiếu `SUMIF` + highlight `#FEF3C7`/`#FEE2E2`), PDF đã ký số, Searchable PDF bôi đen tiếng Việt chính xác, chế độ `LocalOnly` ngắt mạng, và đẩy ảnh `capture.html` ↔ `scanner.html`.

### Rủi ro chính & Phương án dự phòng
| Rủi ro | Biện pháp giảm thiểu |
| :--- | :--- |
| `docx-rs` kéo phụ thuộc C hoặc phình binary `> 2.5 MB` | Kiểm tra `cargo tree` ngay ở `T0`; nếu vướng, viết OOXML `.docx` writer gọn (~350 LOC thuần Rust) dùng `flate2` `rust_backend` giống cách `zgo-search` đọc ZIP. |
| `pdf_oxide` chưa tương thích MSRV 1.88 hoặc thiếu dấu tiếng Việt trên font CID lạ | Fallback so sánh với `oxidize-pdf` ở `T2`; mọi trang trả text rỗng/`` tự động định tuyến sang OCR/VLM thay vì xuất văn bản hỏng. |
| Máy Windows tiếng Anh thiếu gói `Language.OCR~~~vi-VN` | Phát hiện ngay khi mở `scanner.html`, hiện hướng dẫn ngắn cài gói ngôn ngữ Windows hoặc dùng Local VLM / AI / Pack B (Phase 2). |
| PDF lớn `> 50` trang vượt token/RAM khi gửi AI | Ép chunking `lopdf` 8–10 trang + `carry_over_context` + JSONL Checkpoint/Resume + hiển thị ước tính trước khi chạy. |
