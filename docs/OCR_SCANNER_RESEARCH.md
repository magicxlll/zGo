# Nghiên cứu & Khảo sát Mã nguồn mở: OCR, CamScanner, Lens & AI Extraction (2025–2026)

> **Lưu ý:** Đây là tài liệu **khảo sát & đối chiếu nền tảng** (đã rà soát và đính chính toàn bộ điểm sai/lỗi thời theo mã nguồn `zGo v0.0.23` và cộng đồng 2025–2026).  
> **Đặc tả triển khai chính thức:** xem [`docs/ocr-scanner-studio/SPEC.md`](ocr-scanner-studio/SPEC.md) và checklist [`docs/ocr-scanner-studio/TASKS.md`](ocr-scanner-studio/TASKS.md).

---

## 1. Các đính chính quan trọng so với bản khảo sát đầu

1. **`Windows.Data.Pdf` KHÔNG đọc được text layer:** Kiểm chứng trên `windows-0.58.0` và Microsoft Docs — API này **chỉ render PDF ra bitmap** (`RenderToStreamAsync`). Trên Windows muốn đọc vector text tiếng Việt + `bbox` mà không nhúng `pdfium` (C++), phải dùng crate thuần Rust như **`pdf_oxide`** / **`oxidize-pdf`**. (`Windows.Media.Ocr` cũng là *print-only*, không đọc chữ viết tay và phụ thuộc gói `Language.OCR~~~vi-VN`.)
2. **`VietOCR` KHÔNG thể cắm thẳng vào `oar-ocr`:** `oar-ocr` classic dùng recognizer **CTC** (`PP-OCRv3..v6` / `SVTRv2`), còn `VietOCR` là **CNN+Transformer autoregressive** (phải tách `encoder.onnx` + `decoder.onnx` kèm decode loop riêng).
3. **Xung đột CRT `/MT` vs `/MD` với `ort`:** `zgo-windows` build với `-C target-feature=+crt-static` (`/MT`), nên khi tích hợp ONNX Runtime (Phase 2) bắt buộc dùng `ort` feature **`load-dynamic`** (`ORT_DYLIB_PATH`), không link tĩnh prebuilt `/MD`.
4. **Cập nhật 2026 về `PP-OCRv6` & `oar-ocr-vl`:** `PP-OCRv6` (06/2026) gộp **50 ngôn ngữ (gồm tiếng Việt)** vào 1 model duy nhất. Đặc biệt **`oar-ocr-vl`** (thuần Rust `candle`, CPU/Metal/CUDA, **0 Python / 0 ONNX Runtime**) chạy được các VLM 0.6B–1B SOTA (**`PaddleOCR-VL-1.8`**, **`GLM-OCR`**, **`LightOnOCR-3`**, **`MonkeyOCRv2`**).
5. **macOS 26+ có `RecognizeDocumentsRequest`:** Nhận diện trực tiếp bảng, đoạn văn, danh sách ngay trong OS (0 MB). Bản `VNRecognizeTextRequest` cần macOS 14+ cho `vi-VN` (và cần sửa lỗi thiếu `recognitionLanguages` ở `CaptureService.swift:141-159`).
6. **Bất nhất Phase 1 về cắt hình minh họa:** Native OS OCR chỉ trả `bbox` chữ; Phase 1 chỉ cắt được hình từ Digital PDF / VLM `bbox` / chọn tay. Cắt hình tự động trên ảnh scan cần `PP-DocLayoutV4` ở Phase 2.
7. **Cập nhật giấy phép:** Mã nguồn `Marker`/`Surya`/`Chandra` hiện là **Apache-2.0**, nhưng **weights vẫn là Modified Open RAIL-M** (không nhúng). `Nanonets-OCR` kế thừa Qwen Research License. `DocTr`/`DocScanner` hạn chế thương mại. `Mistral OCR`, `PixPin`, `OwlOCR` là phần mềm đóng. `MuPDF` là `AGPL-3.0`.
8. **Ràng buộc thực tế của `zGo`:** `webview.rs:1443` tắt drag-and-drop trên `tao` (phải gắn `wry::with_drag_drop_handler`), Windows `WinHttpTransport` đang kẹp trần timeout `30s` (`translate_service.rs:153`), và `crates/zgo-ui/src/lib.rs` cấm URL/CDN/emoji/tên thương hiệu bên thứ ba trên UI.

---

## 2. Top Mã nguồn mở OCR & Document Parsing (2025–2026)

| Công cụ / Dự án | Stars (ước tính) | Giấy phép | Runtime / Đặc điểm | Đánh giá cho zGo |
| :--- | :--- | :--- | :--- | :--- |
| **`PaddlePaddle/PaddleOCR`** (`PP-OCRv6`, `PP-DocLayoutV4`, `PP-StructureV3`, `PaddleOCR-VL-1.8`) | ~95k | **Apache-2.0** | OmniDocBench đầu bảng (~96–97%); `PP-OCRv6` 50 ngôn ngữ gồm VN; cắt `bbox` hình/bảng chuẩn | **Lõi số 1 cho Pack B** thông qua `oar-ocr` / `oar-ocr-vl` |
| **`GreatV/oar-ocr` + `oar-ocr-vl`** | Rust SOTA | **Apache-2.0** | `ort` (`load-dynamic`) cho `PP-OCRv6` + `candle` (CPU/Metal/CUDA) cho VLM 0.6B–1B, **0 Python** | **Xương sống offline Phase 2** |
| **`zai-org/GLM-OCR` · `LightOnOCR-3` · `MonkeyOCRv2`** | 7.6k / HF / 6.7k | **MIT / Apache-2.0** | VLM siêu gọn **0.6B–1B**; `LightOnOCR-3` mạnh chữ viết tay + `bbox` grounding; chạy được trên `oar-ocr-vl` | Tải rời Pack B (rất hợp Apple Silicon Metal) |
| **`opendatalab/MinerU`** (`2.5`–`4.x`) | ~84k | MinerU Open Source License *(Apache-2.0 có điều kiện)* | Đỉnh cao tài liệu học thuật, LaTeX, bảng phức tạp, kiến trúc **Middle JSON** | Học kiến trúc `DocumentIr` + loopback bridge Phase 3 |
| **`docling-project/docling`** (`Granite-Docling`) | ~73k | **MIT / Apache-2.0** | Chạy CPU văn phòng ổn định (`TableFormer`), sạch giấy phép | Loopback bridge CPU Phase 3 |
| **`Qwen3-VL` · `Vintern-1B` · `DeepSeek-OCR`** | 24k–50k+ | **Apache-2.0 / MIT** | `Qwen3-VL` & `Vintern-1B` (fine-tune Việt) đọc toàn trang **chữ viết tay tiếng Việt** rất tốt | Chạy qua Local VLM (Ollama / LM Studio / `llama-server`) |
| **`pbcquoc/vietocr`** | ~840 | **Apache-2.0** | Fine-tune UIT-HWDB đạt CER ~3.2–5.1% trên dòng viết tay VN | Tùy chọn runner 2-stage ONNX (`encoder`+`decoder`) riêng |
| **`pdf_oxide` / `oxidize-pdf` / `hayro` / `pdf-writer`** | Thuần Rust | **MIT / Apache-2.0** | Đọc digital PDF Windows (`pdf_oxide`), render dự phòng (`hayro`), ghi Searchable PDF (`pdf-writer`) | **Bộ công cụ 100% pure-Rust Phase 1** |
| **`rust_xlsxwriter` / `docx-rs` / `umya-spreadsheet`** | Thuần Rust | **MIT / Apache-2.0** | Xuất `.xlsx` (`autofit`, `SUMIF`, CF), `.docx`, và append template `.xlsx` (Phase 2) | Xuất Office 0 Python, kiểm soát 0 C deps |
| **Apple `PDFKit` + `Vision`** | OS built-in | Hệ điều hành | **0 MB**; `PDFKit` đọc text+bbox+ảnh; macOS 26+ `RecognizeDocumentsRequest` nhận bảng gốc | Lõi mặc định Phase 1 trên macOS |
| **`Windows.Data.Pdf` + `Windows.Media.Ocr`** | OS built-in | Hệ điều hành | **0 MB**; `Data.Pdf` **chỉ rasterize**; `Media.Ocr` **print-only**, cần gói `vi-VN` | Render + OCR chữ in dự phòng Phase 1 trên Windows |
| *Tránh nhúng:* `Marker`/`Surya`/`Chandra`, `MuPDF`, `Nanonets-OCR`, `Mistral OCR`, `Tesseract` | — | RAIL-M / AGPL / Research / Closed / C++ | Vướng giấy phép weights, copyleft nặng, hoặc chất lượng yếu trên chữ viết tay VN | Chỉ tham khảo ý tưởng |

---

## 3. Chữ viết tay tiếng Việt (Chiến lược 3 tầng)

- **Tầng 1 (Phase 1 tốt nhất):** AI Cloud VLM / CLI Agent chính chủ / Local VLM (`Qwen3-VL`, `Vintern-1B`) — tận dụng ngữ cảnh câu để giữ dấu ghép chồng tầng (*ă, â, đ, ê, ô, ơ, ư* + 5 dấu thanh).
- **Tầng 2 (Phase 2 offline):** `oar-ocr-vl` (`LightOnOCR-3` 0.8B/1B hoặc `PaddleOCR-VL-1.8` 0.9B), `PP-OCRv6` fine-tune CTC tiếng Việt, hoặc runner ONNX 2-stage `VietOCR`.
- **Tầng 3 (Phase 1 0 MB fallback):** macOS `Vision` (trung bình trên chữ thảo); Windows `Windows.Media.Ocr` (print-only — cảnh báo rõ trên UI).

---

## 4. CamScanner, Page Restoration & Desktop Lens UX (2025–2026)

| Dự án | Stars (ước tính) | Giấy phép | Kỹ thuật / UX áp dụng cho zGo |
| :--- | :--- | :--- | :--- |
| **`ossappscollective/OSS-DocumentScanner`** | ~2.8k | **MIT** | Kéo 4 góc + kính lúp + khử bóng morphological + 5 bộ lọc → **port thuần Rust (`< 800 KB`)** |
| **`DocsaidLab/DocAligner`** + **`PP-LCNet_x1_0_doc_ori`** | ~140 / Paddle | **Apache-2.0** | **4.8 MB** (bắt 4 góc trên giấy trắng/bàn trắng/có ngón tay) + **6.8 MB** (tự xoay 0/90/180/270°) → **Pack A** |
| **`tanguymagne/UVDoc`** | ~270 | **MIT** | **~16 MB FP16** — nắn phẳng sách cong/nhăn giữ nguyên độ nét ảnh gốc → **Pack A** |
| **`phamquiluan/jdeskew`** + **`ScanTailor Advanced`** + **`unpaper`** | ~180 / ~1.7k / ~1.2k | **MIT / GPL** | Port thuần Rust **2D FFT deskew (`rustfft`)**, tách trang sách đôi, xóa viền đen |
| **`ocrmypdf/OCRmyPDF`** | ~35.6k | **MPL-2.0** | Chuẩn vàng **Searchable PDF** (`3 Tr` + `/ToUnicode` CMap UTF-8 VN) → tái hiện bằng `pdf-writer` |
| **`Umi-OCR` · `Stirling-PDF` · `NAPS2` · `Paperless-ngx`** | 5k–90k | **MIT / GPL** | **Ignore Area** (vẽ vùng bỏ header/footer cho cả batch), lưới thumbnail trang, bảo vệ PDF ký số |
| **`eSearch` · `TRex` · `NormCap` · `BallonsTranslator` · `manga-image-translator`** | 2k–16k | **MIT / GPL** | Pin-to-Screen Lens, Quick OCR, vector text chỉnh sửa tay, auto-fit cỡ chữ, `MI-GAN` (~30 MB) thay `LaMa` (200 MB) |

---

## 5. AI Trích xuất Dữ liệu → Excel & AI Agent Auth / ToS 2026

### 5.1. Pattern Trích xuất → Excel (`.xlsx`)
- **Học từ mã nguồn mở:** Google **`langextract`** (source grounding `_evidence`), **`ExtractThinker`** (schema contract & splitter), **`DocETL`** (map-reduce & entity resolution theo MST), **`Instructor`** (validation retry loop max 2 lần), **`BAML`** (SAP-lite JSON repair không tốn thêm lượt LLM).
- **Quy trình chuẩn trong `crates/zgo-ocr`:** 5 Template VN + Prompt tiếng Việt → Schema Compiler + Xem/Sửa cột trước khi chạy → `lopdf` chunking `8–10` trang + `carry_over_context` → Deterministic Rust Verifier (kiểm toán `SL × ĐG`, VAT, MST 10/13 số, ngày) → `rust_xlsxwriter` **3 sheet** (`Tong_Hop` có `=SUMIF`/`Chenh_Lech`, `Chi_Tiet`, `Nhat_Ky_Kiem_Tra`) + Conditional Formatting (`#FEF3C7` / `#FEE2E2`) + `autofit()`.

### 5.2. AI API Key & AI Agent Auth (Quy tắc đỏ ToS 2026)
- **CẢNH BÁO ĐỎ:** Từ đầu năm 2026, **Anthropic** chặn cứng việc ứng dụng bên thứ ba trích xuất/chuyển tiếp OAuth token gói Claude Pro/Max (`04/04/2026`) và **Google** đã khóa hàng loạt tài khoản nối trái phép OAuth của Gemini CLI / Antigravity (`02–03/2026`). **zGo TUYỆT ĐỐI KHÔNG đọc token từ `~/.claude`, `~/.gemini`, `~/.codex`, `~/.config/opencode` hay cookie trình duyệt.**
- **Các con đường 100% hợp lệ:**
  1. **Phase 1 — BYOK API Key & Local VLM:** Gemini API (native PDF tới 1.000 trang), Claude API (`document` block 100–600 trang), OpenAI (`input_file` 100 trang), Ollama / LM Studio (offline, loopback).
  2. **Phase 1 — CLI Agent Subprocess Bridge (Read-Only):** Gọi trực tiếp binary chính chủ qua `argv` trong thư mục tạm cô lập (`claude -p --json-schema --allowedTools Read`, `gemini -p --output-format json @file`, `codex exec --output-schema --sandbox read-only --image`, `opencode run --format json --file`), cấm `--yolo`.
  3. **Phase 3 — OAuth chính thức & ACP:** **OpenRouter OAuth PKCE** (`127.0.0.1`), **OpenAI "Sign in with ChatGPT" PKCE** (`chatgpt.tokens.use.direct`), và **ACP Client** (`agent-client-protocol` Rust crate) giữ warm session cho batch lớn.
