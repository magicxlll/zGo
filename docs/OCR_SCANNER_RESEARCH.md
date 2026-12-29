# Nghiên cứu & Kiến trúc tích hợp OCR, Lens Overlay, Xuất Office & Document Scanner cho zGo

> Tài liệu nghiên cứu kỹ thuật cho **zGo** (`rust+webview`, *Warm Paper & Matte Ink*, chính sách 0đ & gọn nhẹ, ưu tiên xử lý cục bộ/offline).  
> Tham chiếu trực tiếp: [`opendatalab/MinerU`](https://github.com/opendatalab/MinerU) và [`ossappscollective/OSS-DocumentScanner`](https://github.com/ossappscollective/OSS-DocumentScanner).

---

## 1. Đánh giá toàn cảnh mã nguồn mở OCR, Document Parsing & Lens Overlay (2025–2026)

### 1.1. Bảng so sánh tổng hợp

| Công cụ / Dự án | Nhóm | Ngôn ngữ / Runtime | Tiếng Việt & Bảng biểu | Giấy phép | Đánh giá cho zGo |
| :--- | :--- | :--- | :--- | :--- | :--- |
| **Apple Vision (`VNRecognizeTextRequest`)** | Native OS OCR | Swift / macOS built-in | Rất tốt (`vi-VN`, `en-US`), trả **bounding box từng dòng/từ**; chưa tự nhận cấu trúc bảng | Hệ điều hành | **0 MB**, cực nhanh trên Apple Silicon. Lõi mặc định Phase 1 trên macOS |
| **WinRT `Windows.Media.Ocr`** | Native OS OCR | Rust `windows` crate / built-in | Tốt với gói ngôn ngữ Windows (`vi`, `en`), trả `OcrLine` + `OcrWord` + `BoundingRect` | Hệ điều hành | **0 MB**, offline. Lõi mặc định Phase 1 trên Windows |
| **`GreatV/oar-ocr`** (`oar-ocr`, `oar-ocr-core`) | Rust + ONNX OCR | **Thuần Rust** + `ort` (ONNX Runtime) | Hỗ trợ **PP-OCRv3..v6**, phân tích bố cục, nhận bảng; có thể ghép recognizer tiếng Việt fine-tuned (`VietOCR`/PP-OCRv5-vi) | Apache-2.0 | **Ứng viên số 1 cho Phase 2** (0 Python/PyTorch, RAM thấp, chạy CPU/Metal/CUDA) |
| **`ocrs` + `RTen`** | Rust ML OCR | **Thuần Rust** (không cần C++ Tesseract) | Nhẹ, nhận diện văn bản Latin tốt; tiếng Việt dấu phức tạp kém hơn PP-OCRv5 | MIT/Apache-2.0 | Tốt để tham khảo pipeline phát hiện dòng thuần Rust |
| **`PaddleOCR` / `PP-StructureV3` / `RapidOCR` / `RapidTable`** | OCR & Table Engine | Python / C++ / ONNX export | Chuẩn công nghiệp >100 ngôn ngữ; `PP-StructureV3` & `RapidTable` xuất lưới bảng HTML/Excel chuẩn | Apache-2.0 | **Tận dụng model ONNX** cho `oar-ocr` ở Phase 2 |
| **`opendatalab/MinerU` (MinerU 2.5)** | Heavy Document Parser | Python + DocLayout-YOLO + VLM 1.2B | **Đứng đầu** tài liệu học thuật, công thức toán ($\LaTeX$), bảng phức tạp gộp ô, đa cột, CJK/đa ngôn ngữ | *MinerU Open Source License* (Apache-2.0 có điều kiện: <100M MAU, <$20M/tháng, yêu cầu attribution khi làm dịch vụ online) | Quá nặng để nhúng trực tiếp vào binary 17–24 MB. **Học kiến trúc *Middle JSON* + cung cấp cầu nối cục bộ tùy chọn (Phase 3)** |
| **IBM `Docling`** | Document Parser | Python (DocLayNet + TableFormer) | Chạy ổn trên **CPU laptop**, hỗ trợ PDF/DOCX/PPTX/ảnh, xuất Markdown/JSON | **MIT** | Rất hợp làm backend tùy chọn Phase 3 trên máy văn phòng không có GPU |
| **`Marker` / `Surya`** | Fast PDF → MD | Python / PyTorch | Rất nhanh trên GPU, hỗ trợ đa ngôn ngữ | GPL-3.0 (mã) + **RAIL-M** (weights có điều kiện doanh thu) | **Cẩn trọng giấy phép weights**; không ưu tiên nhúng |
| **`Hon-Lu/OverTranslate`** | Screen Overlay Translator | Windows desktop | OCR màn hình theo vùng, **dịch tại chỗ (in-place)** và overlay game/truyện | Mã nguồn mở (GitHub) | Tham khảo luồng UX chọn vùng & thay text trực tiếp trên màn hình |
| **`Umi-OCR` / `NormCap`** | Desktop Screen OCR | Python / PySide / PaddleOCR / Tesseract | Offline, chụp vùng copy text nhanh, xử lý hàng loạt | MIT / GPL-3.0 | Tham khảo UX batch OCR & lọc nhiễu |
| **`zyddnys/manga-image-translator`** | Image Inpainting & Typesetting | Python + LaMa / Paddle | Xóa text cũ + inpaint nền phức tạp + auto-fit cỡ chữ bản dịch vào khung | GPL-3.0 | Học kỹ thuật **lấy màu nền/vá nền + auto-fit cỡ chữ**; dùng bản nhẹ không cần LaMa 200 MB cho Phase 1 |
| **`ossappscollective/OSS-DocumentScanner`** | Mobile Scanner | NativeScript + **C++ OpenCV** + Tesseract | Tự bắt 4 góc giấy, kéo lưới perspective warp, bộ lọc Magic Color / Adaptive Threshold, searchable PDF | **MIT** | **Không nhúng OpenCV C++ (40–80 MB)**; chuyển thể thuật toán sang **thuần Rust + Canvas/JS** |

---

## 2. Phân tích chuyên sâu 2 repo tham chiếu

### 2.1. `opendatalab/MinerU` (Học kiến trúc *Middle JSON* & Pipeline)
MinerU tách bài toán đọc tài liệu phức tạp thành **5 tầng độc lập**:
1. **Tier Routing:** phân loại PDF điện tử (text vector), PDF scan, ảnh chụp, hay file Office (`.docx`, `.xlsx`, `.pptx`) để đi đường nhanh hay đường OCR/VLM.
2. **Layout Detection (DocLayout-YOLO):** tách các khối `title`, `text`, `header`, `footer`, `table`, `figure`, `formula`, loại bỏ chồng lấn (NMS) và đánh số thứ tự đọc (**Reading Order Reconstruction**) cho bố cục 2–3 cột.
3. **Specialized Extraction:**
   - Văn bản → OCR đa ngôn ngữ.
   - Bảng biểu → mô hình cấu trúc bảng (trả ma trận ô kèm `rowspan`/`colspan` dạng HTML `<table>` hoặc JSON).
   - Công thức → $\LaTeX$.
4. **Intermediate Representation (*Middle JSON*):** toàn bộ kết quả được chuẩn hóa vào **một cấu trúc JSON trung gian duy nhất** chứa tọa độ `bbox`, `type`, `lines/spans`, `table_cells`, `reading_order`.
5. **Multi-target Serialization:** từ *Middle JSON*, xuất đồng thời ra **Markdown**, **HTML**, **Excel**, **Word** mà không phải OCR lại.

**Bài học áp dụng trực tiếp cho zGo:**
- Thay vì mỗi định dạng xuất viết một pipeline riêng, zGo thiết kế **`DocumentIr` (Middle JSON rút gọn)** ngay trong `crates/zgo-ocr`.
- **Giấy phép:** `zGo` là `GPL-3.0-or-later`; khi chỉ gọi MinerU như công cụ **bên ngoài do người dùng tự cài đặt cục bộ** (HTTP loopback hoặc CLI subprocess), zGo giữ nguyên binary gọn nhẹ và sạch giấy phép.

### 2.2. `ossappscollective/OSS-DocumentScanner` (MIT — Chuyển thể thuần Rust)
Repo dùng OpenCV C++ (quá nặng để nhúng vào zGo 1 file portable) với 4 bước cốt lõi:
1. **Tiền xử lý & tìm cạnh:** grayscale → Gaussian blur → Canny edge → `findContours` → chọn tứ giác lồi có diện tích lớn nhất & tỉ lệ cạnh hợp lý (tự gợi ý 4 góc tờ giấy).
2. **Kéo lưới 4 góc (Manual Quad Adjustment):** người dùng kéo 4 chốt góc trên UI (có kính lúp zoom góc để canh chuẩn mép giấy).
3. **Biến đổi phối cảnh (Perspective Warp / Homography):** tính ma trận homography $3 \times 3$ từ 4 điểm nguồn $(x_i, y_i)$ về hình chữ nhật đích $(W \times H)$ (`getPerspectiveTransform` + `warpPerspective` nội suy song tuyến tính).
4. **Bộ lọc quét nâng cao (Scan Filters):**
   - *Original* (gốc đã nắn phẳng)
   - *Magic Color* (khử bóng đổ bằng chia nền làm mờ cục bộ + kéo dãn tương phản + tăng bão hòa nhẹ)
   - *Document / Whiteboard* (tăng trắng nền, làm đậm chữ)
   - *B&W Adaptive Threshold* (ngưỡng hóa cục bộ **Bradley/Sauvola** — giữ chữ đen sắc nét ngay cả khi một góc ảnh bị bóng tối)
   - *Clean Grayscale* (đen trắng mượt để in/OCR)

**Lợi thế thuần Rust cho zGo:** toàn bộ homography $8 \times 8$ (Gaussian elimination DLT), bilinear sampling, tự tìm biên giấy đơn giản và 5 bộ lọc màu trên chỉ cần ~400–600 dòng Rust dùng crate `image` (0 C/OpenCV deps, <300 KB vào binary, xử lý ảnh 2K trong <40 ms!).

---

## 3. Kiến trúc mục tiêu đề xuất cho zGo (`crates/zgo-ocr` + `capture.html`)

```mermaid
flowchart LR
    subgraph Input["Nguồn đầu vào"]
        S1["Chụp màn hình / Vùng chọn"]
        S2["Ảnh (PNG/JPG/WebP)"]
        S3["PDF (Native / Scan)"]
    end

    subgraph Pre["Chỉnh sửa kiểu CamScanner (thuần Rust)"]
        P1["Tự bắt 4 góc / Kéo lưới + Kính lúp"]
        P2["Homography Perspective Warp (8×8 DLT)"]
        P3["Bộ lọc: Gốc / Magic Color / Tài liệu / Đen trắng thích nghi / Xám"]
    end

    subgraph Engine["Lõi OCR (3 tầng)"]
        E1["Phase 1: Native OS OCR (Vision / WinRT) — 0 MB"]
        E2["Phase 2: oar-ocr + PP-OCRv5/RapidTable (ONNX tải rời)"]
        E3["Phase 3: Cầu nối MinerU / Docling cục bộ (tùy chọn)"]
    end

    IR["DocumentIr (Middle JSON học từ MinerU)\nblocks · lines · words · bbox · tables(rowspan/colspan)"]

    subgraph Output["Trải nghiệm & Xuất file"]
        O1["Lens Overlay: copy trực tiếp & dịch thay thế chữ trên ảnh gốc"]
        O2["Xuất .xlsx (rust_xlsxwriter, giữ merge cell)"]
        O3["Xuất .docx (docx-rs, giữ heading/đoạn/bảng)"]
        O4["Xuất .md (GFM / HTML table)"]
    end

    Input --> Pre --> Engine --> IR --> Output
```

### 3.1. Chế độ Google Lens trực tiếp trên ảnh (`capture.html`)
- **Giữ nguyên 100% nền ảnh chụp**, đặt một lớp DOM trong suốt khớp tọa độ `1:1` với ảnh (`position: absolute; left/top/width/height` quy đổi theo `%` từ `bbox`).
- Người dùng **bôi đen/sao chép trực tiếp** từng từ hoặc cả đoạn ngay trên ảnh.
- Khi bấm **Dịch trên ảnh**:
  1. Lấy màu nền cục bộ bằng cách tính **median RGB** trên dải viền 2–3 px quanh mỗi `bbox` (chống nhiễu chữ, xử lý tốt cả nền sáng, nền tối và nền có màu).
  2. Phủ `div` vá nền bo góc mềm đè lên đúng vùng text gốc (không làm mất bố cục ảnh, bảng, logo).
  3. Gọi `zgo-translate` dịch theo lô (batch để giữ ngữ cảnh câu) và vẽ bản dịch đè lên bằng **auto-fit font size** (tìm cỡ chữ lớn nhất vừa `bbox`, tương phản WCAG tự động chọn mực sáng/tối theo độ sáng nền).
  4. Cho phép chuyển nhanh **Bản gốc / Bản dịch / Song song** hoặc **Lưu ảnh đã dịch (PNG)**.
  - *Mở rộng Phase 2:* tùy chọn inpainting nâng cao cho nền ảnh phức tạp/gradient (LaMa ONNX nhỏ tải theo nhu cầu).

### 3.2. Xuất giữ nguyên định dạng (`.xlsx`, `.docx`, `.md`)
- **Nguồn PDF có text layer (digital PDF):** đọc trực tiếp vector text + tọa độ bằng API gốc (`PDFKit` trên macOS / `Windows.Data.Pdf` hoặc `pdfium-render` khi cần) — chính xác 100%, không cần OCR.
- **Nguồn PDF scan / ảnh chụp:**
  - *Phase 1 (0 MB):* dựng bảng heuristic thuần Rust từ tọa độ `word.bbox` (gom dòng theo tâm `y`, phát hiện cột bằng chiếu dọc X / vertical gap histogram, nhận diện ô gộp cơ bản) — hoạt động tốt với hóa đơn, bảng giá, bảng biểu rõ cột.
  - *Phase 2 (ONNX Pack):* dùng **`oar-ocr` + `RapidTable` / `PP-StructureV3` ONNX** cho bảng mất kẻ lưới, ô gộp phức tạp (`rowspan`/`colspan`), và tiếng Việt độ chính xác cao.
- **Trình xuất thuần Rust (0 phụ thuộc Python/Excel/Word):**
  - **Excel (`.xlsx`):** `rust_xlsxwriter` — hỗ trợ độ rộng cột tự động, header đậm, kẻ viền, `merge_range` cho `rowspan`/`colspan`, giữ kiểu số/ngày tháng.
  - **Word (`.docx`):** `docx-rs` — giữ cấu trúc heading, căn lề, đoạn văn, bảng biểu kèm viền & merge cell, và nhúng lại hình minh họa đã cắt.
  - **Markdown (`.md`):** bảng đơn giản xuất GFM (`| ... |`), bảng có `rowspan`/`colspan` xuất HTML `<table>` theo chuẩn MinerU.

### 3.3. Chỉnh sửa ảnh kiểu CamScanner tích hợp `capture.html`
- Thêm chế độ **Quét tài liệu** (bên cạnh 11 công cụ ghi chú hiện có trong `capture.html`):
  - Canvas hiển thị **lưới tứ giác 4 điểm kéo thả** + lưới chia 3×3 giúp canh thẳng hàng chữ + **kính lúp (loupe)** góc khi đang kéo một chốt.
  - Thanh chọn nhanh 5 bộ lọc (*Gốc*, *Magic Color*, *Tài liệu*, *Đen trắng*, *Xám*) + thanh trượt độ tương phản/sáng + xoay 90°.
  - Mọi thao tác **áp dụng trực tiếp trên ảnh độ phân giải gốc** ở phía Rust (hoặc preview nhanh bằng WebGL/Canvas và commit bằng Rust khi xuất/OCR để không bao giờ vỡ nét).

---

## 4. Lộ trình triển khai 3 giai đoạn (tối ưu dung lượng & chính sách 0đ)

| Giai đoạn | Phạm vi | Dung lượng tăng thêm | Phụ thuộc mới |
| :--- | :--- | :--- | :--- |
| **Phase 1 (Ưu tiên cao nhất)** | `crates/zgo-ocr` (`DocumentIr`, perspective warp 8×8 DLT, 5 bộ lọc quét, bảng heuristic), nâng cấp Vision/WinRT trả `bbox` từng dòng/từ, lớp **Lens Overlay** + dịch thay thế text + xuất `.md`/`.xlsx`/`.docx` ngay trong `capture.html` | **~1–2 MB** (giữ binary portable) | `image` (default-features tắt, chỉ PNG/JPG/WebP), `rust_xlsxwriter`, `docx-rs` |
| **Phase 2 (Gói mở rộng tải rời)** | Tích hợp **`oar-ocr` + `ort`** (tải model theo yêu cầu vào thư mục dữ liệu người dùng, kiểm SHA-256 như OTA): **PP-OCRv5** (+ fine-tuned tiếng Việt) & **`RapidTable` / `PP-StructureV3`** | **0 MB** trên bản cài gốc (model pack ~40–90 MB tải khi người dùng bật) | `oar-ocr` (optional Cargo feature) |
| **Phase 3 (Power User / Tài liệu học thuật)** | Cầu nối tùy chọn tới **`MinerU 2.5`** hoặc **IBM `Docling`** người dùng tự chạy cục bộ (`http://127.0.0.1:...`) để xử lý PDF khoa học, công thức $\LaTeX$, bảng lồng biểu đồ | **0 MB** | HTTP loopback client có sẵn |

---

## 5. Khuyến nghị bước triển khai đầu tiên
1. Mở rộng `ocr.rs` (Windows WinRT) và `TranslateService.swift` (macOS Vision) thêm API trả JSON `OcrDocument { width, height, blocks: [{ text, bbox, words: [...] }] }` (giữ nguyên hàm cũ trả plain text).
2. Khởi tạo `crates/zgo-ocr` thuần Rust (không đụng `zgo-core` hot path): `ir.rs`, `perspective.rs`, `filters.rs`, `table_heuristic.rs`, `export_md.rs`, `export_xlsx.rs`, `export_docx.rs`.
3. Thêm chế độ **Lens / Quét tài liệu** vào `crates/zgo-ui/assets/capture.html` theo đúng design tokens *Warm Paper & Matte Ink* (0 CDN, 0 emoji, 0 tên bên thứ ba trên bề mặt UI).
