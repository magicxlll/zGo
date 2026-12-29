# zGo — Kế hoạch triển khai & Checklist OCR, CamScanner & AI Extraction → Excel

> **Cho agent thực thi:** làm lần lượt từng task, đánh dấu `- [x]` ngay khi bước đó đã được kiểm chứng. Tham chiếu thiết kế chi tiết tại [`SPEC.md`](SPEC.md).

**Goal:** Tích hợp cửa sổ **Tài liệu & OCR (`scanner.html`)** độc lập, crate thuần Rust **`crates/zgo-ocr`** (CamScanner + Digital PDF + Searchable PDF/DOCX/MD/XLSX + AI Extraction 3-sheet Excel + CLI Agent Read-Only Bridge), gói offline tải rời (Phase 2), và mở rộng hệ sinh thái AI Auth/ACP (Phase 3).

**Architecture:** `crates/zgo-ocr` thuần Rust (0 C deps, 0 `tokio`/`reqwest`) xử lý ảnh/PDF/IR/AI verifier/export; `crates/zgo-ffi` phơi bày C-ABI `ZgoOcrSession` cho Swift macOS; vỏ Windows/macOS giữ Native OCR, PDF rendering, HTTP transport timeout dài (`120–180s`), custom protocol `zgo-local`, và native Drag-and-Drop (`CF_HDROP` / `.fileURL`).

**Tech Stack:** Rust edition 2024 (MSRV 1.88), C-ABI, Swift 5 + AppKit (`PDFKit`/`Vision`), Win32 (`windows` 0.58: `Data_Pdf`, `Media_Ocr`, `WinHttp`, `Shell_Common`), HTML tự chứa (*Warm Paper & Matte Ink* + *Liquid Glass*).

**Spec:** [`SPEC.md`](SPEC.md) · **Research:** [`../OCR_SCANNER_RESEARCH.md`](../OCR_SCANNER_RESEARCH.md)

## Global Constraints

- `zgo-core`: 0 I/O trên hot path gõ phím (chỉ thêm `scanner_hotkey = "alt_shift_s"`).
- `crates/zgo-ocr`: 0 C/C++ deps trong Phase 1 (phải sạch `cargo xwin` `+crt-static` x64+arm64); 0 `tokio`/`reqwest`.
- Mọi hàm `extern "C"`: bọc `catch_unwind`, null/UTF-8 check, `// SAFETY:`, khớp 1:1 `include/zgo_ffi.h`.
- `scanner.html`: đạt 100% invariant `crates/zgo-ui/src/lib.rs` (29 tokens Light/Dark + Liquid Glass, 0 URL/CDN/emoji/tên bên thứ ba/`window.confirm`).
- `PrivacyMode::LocalOnly` bắt buộc fail-closed trong lõi Rust; tuyệt đối không đọc OAuth token của CLI/trình duyệt bên thứ ba và cấm `--yolo`/`--dangerously-skip-permissions`.
- Không ghi đè `/Applications/zGo.app` khi thử nghiệm (chỉ build vào `dist/`); mọi bản phát hành phải qua `python3 scripts/release_scan.py`.

## Review Focus

1. Kéo-thả file PDF `> 50 MB` vào cửa sổ → đi qua native path (`CF_HDROP` / `.fileURL`), **không** qua `FileReader` base64 (T6, T7, T8).
2. `Windows.Data.Pdf` **không** đọc được text layer — kiểm chứng dùng `pdf_oxide` (hoặc `oxidize-pdf`) cho digital PDF trên Windows, `Data_Pdf` chỉ để rasterize (T2, T6).
3. `PrivacyMode::LocalOnly` đang bật mà người dùng cố chạy AI Cloud hoặc CLI không cục bộ → lõi Rust chặn cứng trước khi phát request (T3, T4, T9).
4. PDF có chữ ký số (`/Sig` / `/ByteRange`) → hiện cảnh báo và **không** cho ghi đè file gốc (T2, T8).
5. `ocr_image_png` trên `capture.html` Windows không được đổi `WindowMode` làm xóa trắng canvas đang mở (T6, T8).
6. Tên file PDF chứa ký tự đặc biệt/quote/`;` khi chạy CLI Agent → không bị command injection do truyền `argv` trực tiếp và cô lập trong thư mục stage (T4).

---

## Tổng quan tiến độ

| Task | Giai đoạn | Nội dung | Phụ thuộc | Trạng thái |
| :--- | :--- | :--- | :--- | :--- |
| T0 | Phase 1 | Khởi tạo `crates/zgo-ocr` (audit 0 C deps) + `scanner_hotkey` | — | Hoàn thành |
| T1 | Phase 1 | Lõi CamScanner thuần Rust (`perspective`, `jdeskew`, `filters`, `spread_split`, `quad_detect`) | T0 | Hoàn thành |
| T2 | Phase 1 | Digital PDF reader + Table heuristic + Xuất PDF/DOCX/MD/XLSX | T0 | Hoàn thành |
| T3 | Phase 1 | AI Extraction Core (Schema, `lopdf` chunker, Multimodal providers, Verifier, Checkpoint) | T0, T2 | Hoàn thành |
| T4 | Phase 1 | Read-Only CLI Agent Subprocess Bridge (`claude`, `gemini`, `codex`, `opencode`) | T3 | Hoàn thành |
| T5 | Phase 1 | Hợp đồng FFI `crates/zgo-ffi/src/ocr.rs` + `include/zgo_ffi.h` | T1–T4 | Hoàn thành |
| T6 | Phase 1 | Windows host: OCR bbox + `vi-VN` check + `Data_Pdf` + WinHTTP `180s` + `WindowMode::Scanner` + Drag-Drop | T5 | Hoàn thành |
| T7 | Phase 1 | macOS host: Fix `vi-VN` + `PDFKit`/`Vision` + `SecretStore`/`HttpTransport` + `scannerSlot` + Drag-Drop | T5 | Hoàn thành |
| T8 | Phase 1 | Giao diện `scanner.html` + liên kết `capture.html`/`compact.html`/`index.html` + UI invariant tests + Visual QA | T6, T7 | Hoàn thành |
| T9 | Phase 1 | Kiểm thử tích hợp, Cross-compile Windows (`cargo xwin`), PE audit, `release_scan.py` | T8 | Hoàn thành |
| T10 | Phase 1 | Kiểm thử thực tế trên máy thật Windows & macOS | T9 | Đạt tự động & macOS PDFKit; chờ test máy thật Windows |
| T11 | Phase 2 | Model Hub (`zai.zit.io.vn` + SHA-256) + Pack A Scanner Pro ONNX (`ort` `load-dynamic`) | T10 | Chưa làm |
| T12 | Phase 2 | Pack B Offline OCR/Layout (`oar-ocr` PP-OCRv6 + PP-DocLayoutV4; `oar-ocr-vl` `candle`; tùy chọn VietOCR) | T11 | Chưa làm |
| T13 | Phase 2 | Interactive Lens Overlay + Dịch đè tại chỗ + Pin-to-Screen + `MI-GAN` + Append-to-Template `.xlsx` | T12 | Chưa làm |
| T14 | Phase 3 | OpenRouter PKCE + Sign in with ChatGPT PKCE + ACP Client + Loopback MinerU/Docling | T13 | Chưa làm |

---

## Phase 1 — MVP (`T0–T10`)

### T0: Khởi tạo `crates/zgo-ocr` & cấu hình `scanner_hotkey`

**Files:** Modify `Cargo.toml` (workspace members), `crates/zgo-core/src/config.rs`, `crates/zgo-ui/src/lib.rs` (hotkey config mirror); Create `crates/zgo-ocr/{Cargo.toml,src/lib.rs,src/ir.rs,src/recipe.rs,src/privacy.rs}`

**Interfaces — Produces:** `DocumentIr`, `PageIr`, `BlockIr`, `LineIr`, `WordIr`, `TableCell`, `BBox`, `PageEditRecipe`, `ScanFilter`, `PrivacyMode`, `assert_transport_allowed(...)`, `AppConfig.scanner_hotkey = "alt_shift_s"`.

- [x] Khai báo phụ thuộc pure-Rust trong `crates/zgo-ocr/Cargo.toml` (`serde`, `serde_json`, `thiserror`, `sha2`, `image` với `default-features = false` + `png`/`jpeg`/`webp`, `rustfft`, `lopdf`, `pdf-writer`, `rust_xlsxwriter`, `pdf_oxide` với `default-features = false`, OOXML thuần Rust trên `flate2` `rust_backend`).
- [x] Chạy `cargo tree -p zgo-ocr --target x86_64-pc-windows-msvc` và xác nhận **0** crate `-sys` C/C++.
- [x] Cài đặt `ir.rs`, `recipe.rs`, `privacy.rs` (kèm unit test `LocalOnly` chặn mọi URL ngoài loopback và CLI agent không cục bộ).
- [x] Thêm `scanner_hotkey` (`default = "alt_shift_s"`) vào `crates/zgo-core/src/config.rs` và `find_hotkey_conflicts`.

### T1: Lõi CamScanner thuần Rust

**Files:** Create `crates/zgo-ocr/src/{perspective.rs,jdeskew.rs,filters.rs,spread_split.rs,quad_detect.rs}` + unit tests `crates/zgo-ocr/tests/scanner_tests.rs`

**Interfaces — Produces:** `detect_quad`, `estimate_skew_deg`, `detect_spread_split`, `warp_perspective_dlt`, `apply_scan_filter`, `apply_page_recipe`.

- [x] `perspective.rs`: giải homography `8×8` DLT (khử Gauss partial pivoting) + nội suy song tuyến tính trên buffer RGBA gốc.
- [x] `jdeskew.rs`: port Adaptive Radial Projection trên phổ biên độ 2D FFT (`rustfft`), trả góc nghiêng `[-45.0, 45.0]`.
- [x] `filters.rs`: 5 chế độ `Original | MagicColor | CleanDoc | AdaptiveBw (Sauvola integral image) | Grayscale` + contrast/brightness.
- [x] `spread_split.rs`: phát hiện rãnh gáy sách ở `0.35..0.65` chiều rộng (rolling average window) và tùy chọn cắt viền đen.
- [x] `quad_detect.rs`: edge/contour heuristic thuần Rust trên ảnh thu nhỏ cạnh dài `640px`, fallback tứ giác toàn khung khi tự tin thấp.
- [x] Test `recipe_runs_cleanly_on_2k_image` PASS.

### T2: Digital PDF Reader, Heuristic Table & Exporters

**Files:** Create `crates/zgo-ocr/src/{pdf_text.rs,table_heuristic.rs,export_pdf.rs,export_docx.rs,export_md.rs,export_xlsx.rs}` + tests `crates/zgo-ocr/tests/export_tests.rs`

**Interfaces — Produces:** `probe_pdf`, `extract_digital_pdf_pages`, `build_document_ir`, `export_searchable_pdf`, `export_docx`, `export_markdown`, `export_table_xlsx`.

- [x] `pdf_text.rs`: dùng `lopdf` kiểm tra chữ ký số (`/Sig` / `/ByteRange`), đếm trang; dùng `pdf_oxide` trích xuất text tiếng Việt Unicode + bbox + ảnh nhúng. Mọi trang rỗng/lỗi font đánh dấu cần OCR.
- [x] `table_heuristic.rs`: lọc `ignore_regions`, 4 chế độ ghép đoạn (*Natural/SingleLine/Code/Table*), gom dòng/cột bằng histogram khoảng trống dọc + phát hiện `colspan`.
- [x] `export_pdf.rs`: `pdf-writer` tạo Searchable PDF (ảnh gốc + chữ ẩn `3 Tr` + `/ToUnicode` CMap tiếng Việt). Chặn ghi đè nếu `has_digital_signature == true`.
- [x] `export_docx.rs` & `export_md.rs`: xuất heading, paragraph, list, table (có merge cell), figure; Markdown hỗ trợ GFM + HTML `<table>` khi có `rowspan`/`colspan`.
- [x] `export_xlsx.rs`: xuất bảng từ `DocumentIr` (`rust_xlsxwriter`).

### T3: AI Extraction Core → Excel 3 Sheet

**Files:** Create `crates/zgo-ocr/src/{schema.rs,chunker.rs,providers.rs,verify.rs,checkpoint.rs}` + tests `crates/zgo-ocr/tests/extract_tests.rs`

**Interfaces — Produces:** `preset_schemas`, `plan_schema_request`, `plan_extract_request`, `commit_extract_response`, `verify_record`, `repair_json_sap_lite`, `JobCheckpoint`, `export_extraction_xlsx_3sheet`.

- [x] `schema.rs`: 5 preset VN + compiler biên dịch prompt tiếng Việt thành Strict JSON Schema (`summary_fields` + `line_items[]`).
- [x] `chunker.rs`: gửi thẳng PDF khi `<= 25` trang và provider hỗ trợ native PDF; tách cửa sổ bằng `lopdf` khi dài hơn kèm `open_table_state` + ước tính token/chi phí.
- [x] `providers.rs`: dựng request multimodal cho Gemini, Claude, OpenAI, Local VLM OpenAI-compatible (loopback PNG). Kiểm tra `PrivacyMode` trước khi trả `HttpPlan`.
- [x] `verify.rs`: SAP-lite JSON repair, ép kiểu số tiền VN, kiểm tra `SL × ĐG = Thành tiền`, `Tiền hàng + VAT = Tổng`, MST 10/13 số, ngày `DD/MM/YYYY`, dedup dòng biên, đối chiếu `_evidence`.
- [x] `checkpoint.rs`: lưu tăng dần `checkpoint.jsonl` theo `(file_sha256, page_range, schema_hash)`; không ghi nội dung tài liệu vào `zgo.log`.
- [x] Hoàn thiện `export_extraction_xlsx_3sheet`: `Tong_Hop` (`=SUMIF`, `Chenh_Lech`, `=SUM`), `Chi_Tiet` (khi có `line_items`), `Nhat_Ky_Kiem_Tra`, Conditional Formatting (`#FEF3C7`, `#FEE2E2`).

### T4: Read-Only CLI Agent Subprocess Bridge

**Files:** Create `crates/zgo-ocr/src/cli_bridge.rs` + unit tests

**Interfaces — Produces:** `list_installed_cli_agents`, `run_cli_extract`.

- [x] Tự dò `claude`, `gemini`, `codex`, `opencode` trên `PATH` (không chạy qua shell `sh -c`/`cmd /c`).
- [x] Chặn cứng khi `PrivacyMode::LocalOnly`.
- [x] Dùng cờ read-only chính xác cho `claude`, `gemini`, `codex`, `opencode`.
- [x] Tạo thư mục tạm cô lập (`zgo_ocr_stage_<uuid>`), `timeout`, `Drop` guard xóa sạch thư mục tạm.
- [x] Unit test khẳng định tên file chứa `; rm -rf`, `$(...)`, dấu ngoặc kép đi qua `argv` an toàn, không chứa cờ `--yolo`/`--dangerously-skip-permissions`.

### T5: Hợp đồng FFI `crates/zgo-ffi`

**Files:** Create `crates/zgo-ffi/src/ocr.rs`; Modify `crates/zgo-ffi/src/lib.rs`, `crates/zgo-ffi/include/zgo_ffi.h`

- [x] Khai báo và cài đặt toàn bộ chữ ký `ZgoOcrSession` / `zgo_ocr_*` (18/18 khớp 1:1 `include/zgo_ffi.h`), `unsafe extern "C"`, bọc `catch_unwind`, null/UTF-8 check, `// SAFETY:`.
- [x] Test `ocr_ffi_round_trip_and_null_safety` PASS + kiểm tra khớp tên giữa Rust và `zgo_ffi.h`.
- [x] `cc -std=c99 -fsyntax-only -Wall -Wextra -Werror crates/zgo-ffi/include/zgo_ffi.h` → PASS.

### T6: Windows Host (`crates/zgo-windows`)

**Files:** Modify `crates/zgo-windows/{Cargo.toml,src/ocr.rs,src/capture.rs,src/translate_service.rs,src/webview.rs,src/state.rs,src/main.rs}`; Create `crates/zgo-windows/src/scanner_service.rs`

- [x] Bật features `Data_Pdf` và `Win32_UI_Shell_Common` trong `crates/zgo-windows/Cargo.toml`.
- [x] Hợp nhất code WinRT OCR giữa `ocr.rs` và `capture.rs`; trả `OcrPageRaw` kèm `BoundingRect` và kiểm tra gói `vi-VN`.
- [x] Nới `WinHttpTransport` (`translate_service.rs`): tách connect timeout, receive timeout lên `180s`, hỗ trợ `body: &[u8]`.
- [x] Dùng `SharedApp.secrets` và `TranslateProviderKind::id()` trong `scanner_service.rs`.
- [x] `webview.rs`: thêm `WindowMode::Scanner`, inline `capture_ocr_result`, `with_drag_drop_handler`, `with_custom_protocol("zgo-local")`, `IFileOpenDialog`/`IFileSaveDialog`.
- [x] Đăng ký phím tắt toàn cục `scanner_hotkey` (`alt_shift_s`).

### T7: macOS Host (`platforms/macos`)

**Files:** Modify `platforms/macos/Sources/{CaptureService.swift,TranslateService.swift,SettingsWindowController.swift,RustBridge.swift,AppDelegate.swift}`, `scripts/build-macos.sh`; Create `platforms/macos/Sources/{OcrService.swift,SecretStore.swift,HttpTransport.swift}`

- [x] Sửa lỗi thiếu `recognitionLanguages = ["vi-VN", "en-US"]` trong `CaptureService.swift`.
- [x] Tạo `OcrService.swift`: `VNRecognizeTextRequest` với `candidate.boundingBox(for:)` đảo trục `y = 1 - y - h` + `PDFKit` raster/extract, `NSLock` cho `runExtraction`, PDF→PNG cho `local_vlm`/`cli:codex`, HTTP `compileSchema` fallback offline.
- [x] Tách `SecretStore.swift` (`0600` `secrets.json`) và `HttpTransport.swift` (`URLSession` timeout `180s`).
- [x] `SettingsWindowController.swift`: thêm `scannerSlot` (`1080×700`), `DropAwareWebView`, `WKURLSchemeHandler` `zgo-local://`, `NSOpenPanel` (`allowedContentTypes`, 0 cảnh báo deprecation)/`NSSavePanel`.
- [x] `scripts/build-macos.sh`: thêm `-framework PDFKit` và đóng gói `scanner.html`. Đăng ký `scanner_hotkey` (`alt_shift_s`) và xuất trong `RustBridge.buildSnapshotJSON()`.

### T8: Giao diện `scanner.html` & Liên kết chéo

**Files:** Create `crates/zgo-ui/assets/scanner.html`; Modify `crates/zgo-ui/src/lib.rs`, `crates/zgo-ui/assets/{capture.html,compact.html,index.html}`

- [x] Xây `scanner.html` 3 cột, công tắc `Cục bộ 100%` ↔ `AI Tăng cường`, tokens *Warm Paper & Matte Ink* + *Liquid Glass*, phím tắt (`Ctrl/Cmd+O`, `Ctrl/Cmd+Enter`, `R`, `+`/`-`, `Esc`), SVG overlay đọc CSS tokens động, Chrome DevTools Visual QA (Light/Dark × Paper/Liquid, `1080×700` & `840×540`) + pass Impeccable Design Polish.
- [x] Thêm nút **`Quét & OCR →`** trên `capture.html`, nút mở nhanh trên `compact.html` (`380×444` giữ `scrollHeight 442`, 0 scroll dọc), cấu hình `scanner_hotkey` trong `index.html`.
- [x] Test `scanner_html_satisfies_invariants` PASS (0 URL/CDN/emoji/tên bên thứ ba/`window.confirm`).
- [x] `node` syntax check toàn bộ HTML bị sửa → 4/4 PASS.

### T9: Kiểm chứng Toàn phần & Build

- [x] `cargo fmt --check`
- [x] `cargo clippy --workspace --all-targets -- -D warnings`
- [x] `cargo test --workspace` & `cargo test --workspace --locked` (123/123 PASS)
- [x] `cargo xwin clippy --target x86_64-pc-windows-msvc -p zgo-windows -- -D warnings` (0 cảnh báo)
- [x] `cargo xwin clippy --target aarch64-pc-windows-msvc -p zgo-windows -- -D warnings` (0 cảnh báo)
- [x] `./scripts/build-windows.sh` & `ZGO_REQUIRE_FIXED_SIGNATURE=1 ./scripts/build-macos.sh` — `zgo-x64.exe` **37.99 MiB** (`Subsystem=2`, `vcruntime140.dll=False`), `zgo-arm64.exe` **32.00 MiB** (`Subsystem=2`, `vcruntime140.dll=False`), `dist/macos/zGo.app` **61M** (`codesign --verify --deep --strict -R=...` PASS). Ghi nhận: tăng dung lượng so với `v0.0.23` (`20 MB`/`17 MB`) do các crate pure-Rust PDF/ảnh/Excel (`pdf_oxide`, `lopdf`, `image`, `rust_xlsxwriter`, `rustfft`) — không có C `-sys` hay runtime động.
- [x] `python3 scripts/release_scan.py dist/macos/zGo.app dist/windows` → `exit=0`, `files=18`, `block=0`, `errors=0`, `warn=15`, `partial=2`.

### T10: Kiểm thử Thực tế Trên Máy Thật (ghi rõ Đạt / Hỏng / Chưa chạy)

- [x] (Tự động macOS C-ABI) Searchable PDF tiếng Việt round-trip bằng Apple `PDFKit` (`Cộng hòa Xã hội Chủ nghĩa Việt Nam | Tổng thanh toán: 14.418.000 đ` — **Đạt**), `.docx` OOXML ZIP 5 entry giữ nguyên tiếng Việt (**Đạt**), `.xlsx` ZIP (`Tong_Hop` + `Nhat_Ky_Kiem_Tra`, và `Chi_Tiet` trong `export_and_extract_tests` — **Đạt**).
- [x] (Tự động) Chrome DevTools Visual QA `scanner.html` (`1080×700`, `840×540`, Light/Dark × Paper/Liquid, 0 lỗi console, 0 tràn) và `compact.html` (`380×444`, `scrollHeight 442`, 0 tràn) — **Đạt**.
- [ ] Kéo-thả 10 PDF scan tiếng Việt (`> 20 MB`/lô) trên Windows & macOS — *chưa chạy trên máy thật*.
- [ ] Ảnh chụp nghiêng/bóng tay/trang sách đôi thực tế trên UI — *chưa chạy trên máy thật*.
- [ ] PDF đã ký số thực tế & kiểm tra thiếu gói `Language.OCR~~~vi-VN` trên Windows — *chưa chạy trên máy thật*.
- [ ] Lô 5–10 hóa đơn thật (BYOK & CLI read-only) mở bằng Excel desktop — *chưa chạy trên máy thật*.

---

## Phase 2 — Gói Offline Tải Rời & Lens Overlay (`T11–T13`)

### T11: Model Hub & Pack A — *Scanner Pro ONNX* (~28–43 MB)
- [ ] Xây trình tải/gỡ/kiểm tra SHA-256 nguyên tử (`zai.zit.io.vn` hoặc GitHub Releases) lưu vào `%LOCALAPPDATA%\zApp\ai_models\zgo-ocr\` (Win) / `~/Library/Application Support/zApp/ai_models/zgo-ocr/` (Mac).
- [ ] Tích hợp `ort` chế độ **`load-dynamic`** (`ORT_DYLIB_PATH`, tải rời `onnxruntime.dll`/`.dylib` để giữ nguyên `+crt-static` cho `zgo.exe`).
- [ ] Nối `DocAligner` (`lcnet100`, 4.8 MB, Apache-2.0), `PP-LCNet_x1_0_doc_ori` (6.8 MB, Apache-2.0), `UVDoc` (~16 MB FP16, MIT) vào trait `QuadDetector` / `OrientationDetector` / `Dewarper`.

### T12: Pack B — *OCR, Layout & Handwriting Offline* (0 Python)
- [ ] Tầng 2A (`oar-ocr` + `ort` `load-dynamic`): `PP-OCRv6` (50 ngôn ngữ gồm VN, Apache-2.0) + `PP-DocLayoutV4` (cắt tự động vùng `Figure` độ phân giải gốc cho `.docx`/`.md`) + `PP-StructureV3` / `RapidTable`.
- [ ] Tầng 2B (`oar-ocr-vl`, thuần Rust `candle`, CPU/Metal/CUDA): `PaddleOCR-VL-1.8` (0.9B), `GLM-OCR` (0.9B), `LightOnOCR-3` (0.8B/1B mạnh chữ viết tay + `bbox` grounding), `MonkeyOCRv2` (0.6B).
- [ ] Tùy chọn runner 2-stage ONNX (`encoder.onnx` + `decoder.onnx`) cho `VietOCR` fine-tune UIT-HWDB.

### T13: Interactive Lens Overlay, Dịch đè & Append-to-Template Excel
- [ ] Lớp DOM Lens Overlay khớp `1:1` trên ảnh gốc trong `scanner.html` & chế độ **Pin-to-Screen** nổi trên desktop (học `eSearch`).
- [ ] Dịch đè giữ bố cục: median RGB viền 2–3 px / Telea inpainting thuần Rust (mặc định) + tùy chọn pack `MI-GAN` (~30 MB ONNX) cho nền phức tạp; vector text chỉnh sửa tay + thanh kéo so sánh gốc/dịch (học `BallonsTranslator` / `manga-image-translator`).
- [ ] Bổ sung `umya-spreadsheet` cho chế độ **điền nối tiếp dữ liệu vào file `.xlsx` mẫu có sẵn** của người dùng.

---

## Phase 3 — Hệ sinh thái AI Mở rộng (`T14`)

### T14: OAuth PKCE, ACP Client & Local Parser Bridge
- [ ] **OpenRouter OAuth PKCE** (`127.0.0.1`, 0 đăng ký app) và **OpenAI "Sign in with ChatGPT" PKCE** (`chatgpt.tokens.use.direct`).
- [ ] **ACP Client** (`agent-client-protocol` crate) giữ warm session JSON-RPC qua stdio giảm độ trễ cold-start cho batch 50+ file.
- [ ] Cầu nối HTTP loopback (`127.0.0.1`) tới `MinerU` / `Docling` người dùng tự cài cục bộ (tài liệu học thuật, công thức LaTeX, bảng lồng phức tạp).
