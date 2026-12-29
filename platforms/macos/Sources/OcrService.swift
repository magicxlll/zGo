import AppKit
import Foundation
import PDFKit
import Vision
import WebKit
import ZGoFFI

/// macOS backend for `scanner.html`: wraps `ZgoOcrSession` FFI, `PDFKit` (digital text + raster),
/// Apple `Vision` structured OCR (`vi-VN`/`en-US`, top-left normalized word bboxes),
/// `zgo-local://` safe preview token serving, and AI extraction via shared `HttpTransport` + `SecretStore`.
final class OcrService: NSObject, WKURLSchemeHandler {
    private var session: OpaquePointer?
    private let queue = DispatchQueue(label: "vn.zgo.ocr", qos: .userInitiated)
    private let tokenLock = NSLock()
    private var previewTokens: [String: URL] = [:]
    private var lastIrJson: String?
    private var lastJobRecords: [String: [[String: Any]]] = [:]
    private var privacyMode: String = "local_only"

    var onEvent: (([String: Any]) -> Void)?

    private static var jobsRootURL: URL {
        let url = ZgoConfig.configDirectoryURL.appendingPathComponent("ocr_jobs", isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    private static var previewCacheURL: URL {
        let url = jobsRootURL.appendingPathComponent("previews", isDirectory: true)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        return url
    }

    override init() {
        super.init()
        let path = Self.jobsRootURL.path
        self.session = path.withCString { zgo_ocr_session_new($0) }
    }

    deinit {
        if let s = session {
            zgo_ocr_session_free(s)
        }
    }

    // MARK: - WKURLSchemeHandler (`zgo-local://preview/<token>`)

    func registerPreview(_ fileURL: URL) -> String {
        let token = "p_\(UUID().uuidString.replacingOccurrences(of: "-", with: ""))"
        tokenLock.lock()
        previewTokens[token] = fileURL
        tokenLock.unlock()
        return "zgo-local://preview/\(token)"
    }

    func webView(_ webView: WKWebView, start urlSchemeTask: WKURLSchemeTask) {
        guard let url = urlSchemeTask.request.url else {
            urlSchemeTask.didFailWithError(NSError(domain: "zGo.Local", code: 400))
            return
        }
        let token = url.lastPathComponent
        tokenLock.lock()
        let fileURL = previewTokens[token]
        tokenLock.unlock()
        guard let target = fileURL, let data = try? Data(contentsOf: target) else {
            urlSchemeTask.didFailWithError(NSError(domain: "zGo.Local", code: 404))
            return
        }
        let ext = target.pathExtension.lowercased()
        let mime = ext == "jpg" || ext == "jpeg" ? "image/jpeg" : (ext == "webp" ? "image/webp" : "image/png")
        let resp = URLResponse(url: url, mimeType: mime, expectedContentLength: data.count, textEncodingName: nil)
        urlSchemeTask.didReceive(resp)
        urlSchemeTask.didReceive(data)
        urlSchemeTask.didFinish()
    }

    func webView(_ webView: WKWebView, stop urlSchemeTask: WKURLSchemeTask) {}

    // MARK: - Helpers

    private func takeCString(_ ptr: UnsafeMutablePointer<CChar>?) -> String? {
        guard let p = ptr else { return nil }
        defer { zgo_string_free(p) }
        return String(cString: p)
    }

    private func emit(_ type: String, data: [String: Any]) {
        DispatchQueue.main.async { [weak self] in
            self?.onEvent?(["type": type, "data": data])
        }
    }

    private func parseJSONObj(_ str: String?) -> [String: Any]? {
        guard let s = str, let d = s.data(using: .utf8) else { return nil }
        return (try? JSONSerialization.jsonObject(with: d)) as? [String: Any]
    }

    private func parseJSONArr(_ str: String?) -> [Any]? {
        guard let s = str, let d = s.data(using: .utf8) else { return nil }
        return (try? JSONSerialization.jsonObject(with: d)) as? [Any]
    }

    private func jsonString(_ obj: Any) -> String {
        guard let d = try? JSONSerialization.data(withJSONObject: obj),
              let s = String(data: d, encoding: .utf8) else { return "{}" }
        return s
    }

    // MARK: - Public API

    func statusPayload() -> [String: Any] {
        let agents = parseJSONArr(takeCString(zgo_ocr_list_cli_agents_json())) ?? []
        let presets = parseJSONArr(takeCString(zgo_ocr_preset_schemas_json())) ?? []
        return [
            "privacy_mode": privacyMode,
            "vi_ocr_pack": true,
            "cli_agents": agents,
            "presets": presets,
            "platform": "macos",
        ]
    }

    func setPrivacyMode(_ mode: String) {
        let m = mode == "cloud_allowed" ? "cloud_allowed" : "local_only"
        self.privacyMode = m
        if let s = session {
            _ = m.withCString { zgo_ocr_set_privacy_mode(s, $0) }
        }
        emit("scanner_privacy", data: ["privacy_mode": m])
    }

    func saveCaptureTemp(base64: String) -> URL? {
        guard let data = Data(base64Encoded: base64.trimmingCharacters(in: .whitespacesAndNewlines)) else { return nil }
        let out = Self.previewCacheURL.appendingPathComponent("cap_\(Int(Date().timeIntervalSince1970 * 1000)).png")
        try? data.write(to: out, options: .atomic)
        return out
    }

    func ingestPaths(_ paths: [String]) {
        queue.async { [weak self] in
            guard let self = self else { return }
            var docs: [[String: Any]] = []
            for p in paths {
                let url = URL(fileURLWithPath: p)
                let ext = url.pathExtension.lowercased()
                if ext == "pdf" {
                    let probeRaw = self.takeCString(p.withCString { zgo_ocr_probe_pdf_json($0) })
                    if let wrapped = self.parseJSONObj(probeRaw),
                       let ok = wrapped["ok"] as? Bool, ok,
                       let probe = wrapped["probe"] as? [String: Any] {
                        let pageCount = (probe["page_count"] as? Int) ?? 0
                        let digPages = Set((probe["digital_pages"] as? [Int]) ?? [])
                        var pagesMeta: [[String: Any]] = []
                        let maxThumb = min(pageCount, 40)
                        for idx in 0..<maxThumb {
                            let thumb = self.renderPdfPage(url: url, pageIndex: idx, maxEdge: 240).map { self.registerPreview($0) } ?? ""
                            let prev = idx == 0 ? (self.renderPdfPage(url: url, pageIndex: idx, maxEdge: 1400).map { self.registerPreview($0) } ?? "") : ""
                            pagesMeta.append([
                                "page_index": idx,
                                "is_digital": digPages.contains(idx),
                                "thumb_url": thumb,
                                "preview_url": prev,
                                "recipe": [
                                    "rotation_deg": 0, "skew_deg": 0, "trim_dark_borders": false,
                                    "filter": "original", "contrast": 1.0, "brightness": 0.0,
                                    "ignore_regions": [], "selected": true,
                                ],
                            ])
                        }
                        let sha = (probe["sha256"] as? String) ?? ""
                        docs.append([
                            "doc_id": "doc_\(sha.prefix(12))",
                            "name": url.lastPathComponent,
                            "path": p,
                            "kind": (probe["source_kind"] as? String) ?? "scanned_pdf",
                            "page_count": pageCount,
                            "has_digital_signature": (probe["has_digital_signature"] as? Bool) ?? false,
                            "is_encrypted": (probe["is_encrypted"] as? Bool) ?? false,
                            "sha256": sha,
                            "pages": pagesMeta,
                        ])
                    }
                } else if ["png", "jpg", "jpeg", "webp", "bmp"].contains(ext) {
                    let preview = self.registerPreview(url)
                    docs.append([
                        "doc_id": "img_\(abs(p.hashValue))",
                        "name": url.lastPathComponent,
                        "path": p,
                        "kind": "image",
                        "page_count": 1,
                        "has_digital_signature": false,
                        "is_encrypted": false,
                        "sha256": "",
                        "pages": [[
                            "page_index": 0, "is_digital": false,
                            "thumb_url": preview, "preview_url": preview,
                            "recipe": [
                                "rotation_deg": 0, "skew_deg": 0, "trim_dark_borders": false,
                                "filter": "original", "contrast": 1.0, "brightness": 0.0,
                                "ignore_regions": [], "selected": true,
                            ],
                        ]],
                    ])
                }
            }
            self.emit("scanner_docs_added", data: ["docs": docs])
        }
    }

    func renderPdfPage(url: URL, pageIndex: Int, maxEdge: CGFloat) -> URL? {
        let key = "\(abs(url.path.hashValue))_p\(pageIndex)_\(Int(maxEdge)).png"
        let outURL = Self.previewCacheURL.appendingPathComponent(key)
        if FileManager.default.fileExists(atPath: outURL.path) { return outURL }
        guard let pdf = PDFDocument(url: url), let page = pdf.page(at: pageIndex) else { return nil }
        let bounds = page.bounds(for: .mediaBox)
        let scale = min(4.0, max(0.2, maxEdge / max(1.0, max(bounds.width, bounds.height))))
        let targetSize = NSSize(width: round(bounds.width * scale), height: round(bounds.height * scale))
        let img = page.thumbnail(of: targetSize, for: .mediaBox)
        guard let tiff = img.tiffRepresentation,
              let rep = NSBitmapImageRep(data: tiff),
              let png = rep.representation(using: .png, properties: [:]) else { return nil }
        try? png.write(to: outURL, options: .atomic)
        return outURL
    }

    func pagePreview(path: String, pageIndex: Int) {
        queue.async { [weak self] in
            guard let self = self else { return }
            let url = URL(fileURLWithPath: path)
            let out = url.pathExtension.lowercased() == "pdf"
                ? self.renderPdfPage(url: url, pageIndex: pageIndex, maxEdge: 1400)
                : url
            if let o = out {
                self.emit("scanner_page_preview", data: [
                    "ok": true, "path": path, "page_index": pageIndex,
                    "preview_url": self.registerPreview(o),
                ])
            } else {
                self.emit("scanner_page_preview", data: ["ok": false, "error": "Không render được trang."])
            }
        }
    }

    func applyRecipe(path: String, pageIndex: Int, recipe: [String: Any]) {
        queue.async { [weak self] in
            guard let self = self else { return }
            let url = URL(fileURLWithPath: path)
            guard let src = url.pathExtension.lowercased() == "pdf"
                ? self.renderPdfPage(url: url, pageIndex: pageIndex, maxEdge: 1600)
                : url else {
                self.emit("scanner_recipe_result", data: ["ok": false, "error": "Không mở được ảnh nguồn."])
                return
            }
            let dst = Self.previewCacheURL.appendingPathComponent("edit_\(Int(Date().timeIntervalSince1970 * 1000))_\(pageIndex).png")
            let rj = self.jsonString(recipe)
            let raw = self.takeCString(src.path.withCString { sp in
                dst.path.withCString { dp in
                    rj.withCString { rp in
                        zgo_ocr_apply_recipe_file_json(sp, dp, rp)
                    }
                }
            })
            if let obj = self.parseJSONObj(raw), (obj["ok"] as? Bool) == true {
                self.emit("scanner_recipe_result", data: [
                    "ok": true,
                    "preview_url": self.registerPreview(dst),
                    "output_path": dst.path,
                    "width": obj["width"] ?? 0,
                    "height": obj["height"] ?? 0,
                    "pages": obj["pages"] ?? 1,
                ])
            } else {
                self.emit("scanner_recipe_result", data: ["ok": false, "error": "Lỗi xử lý ảnh."])
            }
        }
    }

    private func loadRGBA(_ url: URL) -> (Data, UInt32, UInt32)? {
        guard let nsImg = NSImage(contentsOf: url),
              let cg = nsImg.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return nil }
        let w = cg.width
        let h = cg.height
        var buf = Data(count: w * h * 4)
        let ok = buf.withUnsafeMutableBytes { raw -> Bool in
            guard let ctx = CGContext(
                data: raw.baseAddress, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                space: CGColorSpaceCreateDeviceRGB(),
                bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue
            ) else { return false }
            ctx.draw(cg, in: CGRect(x: 0, y: 0, width: w, height: h))
            return true
        }
        return ok ? (buf, UInt32(w), UInt32(h)) : nil
    }

    func autoQuad(path: String, pageIndex: Int) {
        queue.async { [weak self] in
            guard let self = self else { return }
            let url = URL(fileURLWithPath: path)
            guard let src = url.pathExtension.lowercased() == "pdf"
                ? self.renderPdfPage(url: url, pageIndex: pageIndex, maxEdge: 1024) : url,
                  let (rgba, w, h) = self.loadRGBA(src) else {
                self.emit("scanner_auto_quad", data: ["ok": false, "error": "Không đọc được ảnh."])
                return
            }
            let quadRaw = rgba.withUnsafeBytes { ptr -> String? in
                guard let base = ptr.bindMemory(to: UInt8.self).baseAddress else { return nil }
                return self.takeCString(zgo_ocr_detect_quad_json(base, w, h))
            }
            let split = rgba.withUnsafeBytes { ptr -> Int32 in
                guard let base = ptr.bindMemory(to: UInt8.self).baseAddress else { return -1 }
                return zgo_ocr_detect_spread_split(base, w, h)
            }
            let quad = self.parseJSONObj(quadRaw)?["quad"] ?? [[0, 0], [1, 0], [1, 1], [0, 1]]
            var data: [String: Any] = ["ok": true, "quad": quad]
            if split >= 0 { data["split_spread_x"] = Double(split) / 1000.0 }
            self.emit("scanner_auto_quad", data: data)
        }
    }

    func autoDeskew(path: String, pageIndex: Int) {
        queue.async { [weak self] in
            guard let self = self else { return }
            let url = URL(fileURLWithPath: path)
            guard let src = url.pathExtension.lowercased() == "pdf"
                ? self.renderPdfPage(url: url, pageIndex: pageIndex, maxEdge: 1024) : url,
                  let (rgba, w, h) = self.loadRGBA(src) else {
                self.emit("scanner_auto_deskew", data: ["ok": false, "error": "Không đọc được ảnh."])
                return
            }
            let deg = rgba.withUnsafeBytes { ptr -> Float in
                guard let base = ptr.bindMemory(to: UInt8.self).baseAddress else { return 0 }
                return zgo_ocr_estimate_skew_deg(base, w, h)
            }
            self.emit("scanner_auto_deskew", data: ["ok": true, "skew_deg": deg])
        }
    }

    private func visionRecognizePage(url: URL, pageIndex: Int) -> [String: Any] {
        guard let nsImg = NSImage(contentsOf: url),
              let cg = nsImg.cgImage(forProposedRect: nil, context: nil, hints: nil) else {
            return ["page_index": pageIndex, "width_px": 0, "height_px": 0, "lines": []]
        }
        var outLines: [[String: Any]] = []
        let sem = DispatchSemaphore(value: 0)
        let req = VNRecognizeTextRequest { r, _ in
            let obs = (r.results as? [VNRecognizedTextObservation]) ?? []
            for o in obs {
                guard let cand = o.topCandidates(1).first else { continue }
                let str = cand.string
                if str.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { continue }
                let bb = o.boundingBox
                let lineBox: [String: Double] = [
                    "x": Double(bb.origin.x),
                    "y": Double(1.0 - bb.origin.y - bb.size.height),
                    "w": Double(bb.size.width),
                    "h": Double(bb.size.height),
                ]
                var words: [[String: Any]] = []
                let nsStr = str as NSString
                nsStr.enumerateSubstrings(in: NSRange(location: 0, length: nsStr.length), options: .byWords) { sub, range, _, _ in
                    guard let wtext = sub, let sRange = Range(range, in: str),
                          let wBox = try? cand.boundingBox(for: sRange) else { return }
                    let r = wBox.boundingBox
                    words.append([
                        "text": wtext,
                        "confidence": Double(cand.confidence),
                        "bbox": [
                            "x": Double(r.origin.x),
                            "y": Double(1.0 - r.origin.y - r.size.height),
                            "w": Double(r.size.width),
                            "h": Double(r.size.height),
                        ],
                    ])
                }
                outLines.append(["text": str, "bbox": lineBox, "words": words])
            }
            sem.signal()
        }
        req.recognitionLevel = .accurate
        req.usesLanguageCorrection = true
        let supported = (try? req.supportedRecognitionLanguages()) ?? []
        let picked = ["vi-VN", "vi-VT", "en-US"].filter { supported.contains($0) }
        if !picked.isEmpty { req.recognitionLanguages = picked }
        try? VNImageRequestHandler(cgImage: cg, options: [:]).perform([req])
        _ = sem.wait(timeout: .now() + 20)
        return [
            "page_index": pageIndex,
            "width_px": cg.width,
            "height_px": cg.height,
            "engine_used": "vision_text",
            "lines": outLines,
        ]
    }

    func runOcr(path: String, pages: [Int], mode: String, ignoreRegions: [[String: Any]]) {
        queue.async { [weak self] in
            guard let self = self else { return }
            let url = URL(fileURLWithPath: path)
            var rawPages: [[String: Any]] = []
            var sourceKind = "image"
            var hasSig = false
            if url.pathExtension.lowercased() == "pdf" {
                let probeRaw = self.takeCString(path.withCString { zgo_ocr_probe_pdf_json($0) })
                let probe = self.parseJSONObj(probeRaw)?["probe"] as? [String: Any]
                sourceKind = (probe?["source_kind"] as? String) ?? "scanned_pdf"
                hasSig = (probe?["has_digital_signature"] as? Bool) ?? false
                let total = (probe?["page_count"] as? Int) ?? 0
                let targets = pages.isEmpty ? Array(0..<total) : pages
                let digList = Set((probe?["digital_pages"] as? [Int]) ?? [])
                for idx in targets {
                    if digList.contains(idx),
                       let digRaw = self.takeCString(path.withCString { sp in
                           "[\(idx)]".withCString { pj in zgo_ocr_extract_digital_pdf_json(sp, pj) }
                       }),
                       let obj = self.parseJSONObj(digRaw),
                       let arr = obj["pages"] as? [[String: Any]],
                       let first = arr.first {
                        rawPages.append(first)
                    } else if let imgURL = self.renderPdfPage(url: url, pageIndex: idx, maxEdge: 1800) {
                        rawPages.append(self.visionRecognizePage(url: imgURL, pageIndex: idx))
                    }
                }
            } else {
                rawPages.append(self.visionRecognizePage(url: url, pageIndex: 0))
            }

            let pagesJSON = self.jsonString(rawPages)
            let ignoreJSON = self.jsonString(ignoreRegions)
            let irStr = self.takeCString(pagesJSON.withCString { pj in
                mode.withCString { mp in
                    ignoreJSON.withCString { ip in
                        zgo_ocr_build_doc_ir_json(pj, mp, ip)
                    }
                }
            })
            guard var irObj = self.parseJSONObj(irStr) else {
                self.emit("scanner_ocr_result", data: ["ok": false, "error": "Không tạo được cấu trúc tài liệu."])
                return
            }
            irObj["source_path"] = path
            irObj["source_kind"] = sourceKind
            irObj["has_digital_signature"] = hasSig
            let finalIr = self.jsonString(irObj)
            self.lastIrJson = finalIr

            var plainParts: [String] = []
            for p in (irObj["pages"] as? [[String: Any]]) ?? [] {
                for b in (p["blocks"] as? [[String: Any]]) ?? [] {
                    for l in (b["lines"] as? [[String: Any]]) ?? [] {
                        if let t = l["text"] as? String { plainParts.append(t) }
                    }
                }
            }
            self.emit("scanner_ocr_result", data: [
                "ok": true,
                "doc_ir": irObj,
                "plain_text": plainParts.joined(separator: "\n"),
            ])
        }
    }

    func exportDocument(format: String, outPath: String, docIrOverride: [String: Any]?) {
        queue.async { [weak self] in
            guard let self = self else { return }
            guard let irStr = docIrOverride.map({ self.jsonString($0) }) ?? self.lastIrJson else {
                self.emit("scanner_export_result", data: ["ok": false, "error": "Hãy chạy nhận diện chữ trước khi xuất."])
                return
            }
            var imgPaths: [String] = []
            if (format == "pdf" || format == "searchable_pdf"),
               let irObj = self.parseJSONObj(irStr),
               let sp = irObj["source_path"] as? String {
                let srcURL = URL(fileURLWithPath: sp)
                for p in (irObj["pages"] as? [[String: Any]]) ?? [] {
                    let pi = (p["page_index"] as? Int) ?? 0
                    if srcURL.pathExtension.lowercased() == "pdf" {
                        if let r = self.renderPdfPage(url: srcURL, pageIndex: pi, maxEdge: 1600) {
                            imgPaths.append(r.path)
                        }
                    } else {
                        imgPaths.append(sp)
                    }
                }
            }
            let optsJSON = self.jsonString(["page_image_paths": imgPaths, "jpeg_quality": 86])
            let raw = self.takeCString(irStr.withCString { irp in
                format.withCString { fp in
                    outPath.withCString { op in
                        optsJSON.withCString { optp in
                            zgo_ocr_export_json(irp, fp, op, optp)
                        }
                    }
                }
            })
            let obj = self.parseJSONObj(raw) ?? ["ok": false, "error": "Lỗi xuất tệp."]
            self.emit("scanner_export_result", data: obj)
        }
    }

    private func resolvedProviderJSON(_ providerId: String) -> (canonical: String, json: String) {
        let canonical: String
        switch providerId {
        case "cloud_fast": canonical = "ai_gemini"
        case "cloud_deep": canonical = "ai_claude"
        case "cloud_open": canonical = "ai_openai_compat"
        default: canonical = providerId
        }
        let endpoint = canonical == "local_vlm" ? "http://127.0.0.1:11434/v1/chat/completions" : ""
        let model = canonical == "ai_gemini"
            ? "gemini-2.5-flash"
            : (canonical == "ai_claude" ? "claude-sonnet-4-20250514" : (canonical == "local_vlm" ? "qwen2.5vl" : "gpt-4o-mini"))
        let provJSON = jsonString([
            "provider_id": canonical,
            "endpoint": endpoint,
            "model": model,
            "api_key": SecretStore.getKey(canonical),
            "max_tokens": 8192,
        ])
        return (canonical, provJSON)
    }

    private func unwrapProviderSchemaJSON(_ body: String) -> [String: Any]? {
        var text = body.trimmingCharacters(in: .whitespacesAndNewlines)
        if let root = parseJSONObj(text) {
            if let cands = root["candidates"] as? [[String: Any]],
               let content = cands.first?["content"] as? [String: Any],
               let parts = content["parts"] as? [[String: Any]],
               let t = parts.first?["text"] as? String {
                text = t
            } else if let content = root["content"] as? [[String: Any]],
                      let t = content.first?["text"] as? String {
                text = t
            } else if let choices = root["choices"] as? [[String: Any]],
                      let msg = choices.first?["message"] as? [String: Any],
                      let t = msg["content"] as? String {
                text = t
            }
        }
        text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        if text.hasPrefix("```") {
            if let nl = text.firstIndex(of: "\n") {
                text = String(text[text.index(after: nl)...])
            }
            if let fence = text.range(of: "```", options: .backwards) {
                text = String(text[..<fence.lowerBound])
            }
            text = text.trimmingCharacters(in: .whitespacesAndNewlines)
        }
        guard let parsed = parseJSONObj(text), parsed["summary_fields"] is [Any] else { return nil }
        return parsed
    }

    func compileSchema(prompt: String, provider: String) {
        queue.async { [weak self] in
            guard let self = self, let s = self.session else { return }
            let emitOffline = {
                let raw = self.takeCString(prompt.withCString { pp in
                    "".withCString { provp in
                        zgo_ocr_plan_schema_request_json(s, pp, provp)
                    }
                })
                if let obj = self.parseJSONObj(raw), let sch = obj["schema"] {
                    self.emit("scanner_schema_ready", data: ["ok": true, "schema": sch])
                }
            }
            if self.privacyMode != "cloud_allowed" || provider.hasPrefix("cli:") || provider == "os_native" {
                emitOffline()
                return
            }
            let (_, provJSON) = self.resolvedProviderJSON(provider)
            let raw = self.takeCString(prompt.withCString { pp in
                provJSON.withCString { provp in
                    zgo_ocr_plan_schema_request_json(s, pp, provp)
                }
            })
            guard let obj = self.parseJSONObj(raw),
                  (obj["ok"] as? Bool) == true,
                  let req = obj["request"] as? [String: Any],
                  let reqURL = req["url"] as? String,
                  let bodyStr = req["body"] as? String else {
                if let fb = self.parseJSONObj(raw)?["fallback_schema"] {
                    self.emit("scanner_schema_ready", data: ["ok": true, "schema": fb])
                } else {
                    emitOffline()
                }
                return
            }
            let rawHeaders = (req["headers"] as? [[String]]) ?? []
            let headers: [(String, String)] = rawHeaders.compactMap { $0.count == 2 ? ($0[0], $0[1]) : nil }
            let sem = DispatchSemaphore(value: 0)
            var schemaObj: [String: Any]?
            HttpTransport.send(method: "POST", url: reqURL, headers: headers, body: bodyStr.data(using: .utf8), timeoutSec: 60) { status, data, err in
                defer { sem.signal() }
                if err == nil, (200..<300).contains(status), let d = data, let text = String(data: d, encoding: .utf8) {
                    schemaObj = self.unwrapProviderSchemaJSON(text)
                }
            }
            _ = sem.wait(timeout: .now() + 65)
            if let sch = schemaObj {
                self.emit("scanner_schema_ready", data: ["ok": true, "schema": sch])
            } else {
                emitOffline()
            }
        }
    }

    func runExtraction(jobId: String, paths: [String], prompt: String, providerId: String, schema: [String: Any]) {
        queue.async { [weak self] in
            guard let self = self, let s = self.session else { return }
            let schemaJSON = self.jsonString(schema)
            if providerId.hasPrefix("cli:") {
                let agentId = String(providerId.dropFirst(4))
                var stagedPaths: [String] = []
                for p in paths {
                    let url = URL(fileURLWithPath: p)
                    if url.pathExtension.lowercased() == "pdf", agentId == "codex",
                       let pdf = PDFDocument(url: url) {
                        for idx in 0..<min(pdf.pageCount, 20) {
                            if let png = self.renderPdfPage(url: url, pageIndex: idx, maxEdge: 1600) {
                                stagedPaths.append(png.path)
                            }
                        }
                    } else {
                        stagedPaths.append(p)
                    }
                }
                let pathsJSON = self.jsonString(stagedPaths)
                let cliRaw = self.takeCString(agentId.withCString { ap in
                    pathsJSON.withCString { pp in
                        prompt.withCString { prp in
                            schemaJSON.withCString { sp in
                                zgo_ocr_run_cli_extract_json(s, ap, pp, prp, sp, 180_000)
                            }
                        }
                    }
                })
                guard let obj = self.parseJSONObj(cliRaw), (obj["ok"] as? Bool) == true,
                      let rawOut = obj["raw"] as? String else {
                    self.emit("scanner_extract_result", data: ["ok": false, "error": (self.parseJSONObj(cliRaw)?["error"] as? String) ?? "Lỗi gọi trợ lý CLI."])
                    return
                }
                let commitRaw = self.takeCString(jobId.withCString { jp in
                    "cli_batch".withCString { cp in
                        rawOut.withCString { bp in
                            schemaJSON.withCString { sp in
                                zgo_ocr_commit_extract_response_json(s, jp, cp, bp, sp, nil)
                            }
                        }
                    }
                })
                if let cobj = self.parseJSONObj(commitRaw),
                   let out = cobj["outcome"] as? [String: Any] {
                    self.emit("scanner_extract_result", data: [
                        "ok": true,
                        "result": ["job_id": jobId, "records": out["records"] ?? [], "audit_logs": []],
                    ])
                }
                return
            }

            // HTTP AI provider path (BYOK / Local VLM)
            let (canonical, provJSON) = self.resolvedProviderJSON(providerId)

            let resultsLock = NSLock()
            var allRecords: [[String: Any]] = []
            let group = DispatchGroup()
            var lastErr: String?
            for p in paths {
                let url = URL(fileURLWithPath: p)
                let isPdf = url.pathExtension.lowercased() == "pdf"
                var attachments: [[String: String]] = []
                if isPdf && canonical == "local_vlm" {
                    if let pdf = PDFDocument(url: url) {
                        for idx in 0..<min(pdf.pageCount, 20) {
                            if let pngURL = self.renderPdfPage(url: url, pageIndex: idx, maxEdge: 1400),
                               let pngData = try? Data(contentsOf: pngURL) {
                                attachments.append(["mime_type": "image/png", "data_base64": pngData.base64EncodedString()])
                            }
                        }
                    }
                } else {
                    guard let fileData = try? Data(contentsOf: url) else { continue }
                    let mime = isPdf ? "application/pdf" : (url.pathExtension.lowercased() == "jpg" || url.pathExtension.lowercased() == "jpeg" ? "image/jpeg" : (url.pathExtension.lowercased() == "webp" ? "image/webp" : "image/png"))
                    attachments.append(["mime_type": mime, "data_base64": fileData.base64EncodedString()])
                }
                if attachments.isEmpty { continue }
                let chunkJSON = self.jsonString(["attachments": attachments])
                let jobJSON = self.jsonString(["prompt": prompt, "schema": schema])
                let planRaw = self.takeCString(jobJSON.withCString { jp in
                    chunkJSON.withCString { cp in
                        provJSON.withCString { pp in
                            zgo_ocr_plan_extract_request_json(s, jp, cp, pp)
                        }
                    }
                })
                guard let planObj = self.parseJSONObj(planRaw), (planObj["ok"] as? Bool) == true,
                      let req = planObj["request"] as? [String: Any],
                      let reqURL = req["url"] as? String,
                      let bodyStr = req["body"] as? String else {
                    resultsLock.lock()
                    lastErr = (self.parseJSONObj(planRaw)?["error"] as? String) ?? "Không tạo được yêu cầu AI."
                    resultsLock.unlock()
                    continue
                }
                let rawHeaders = (req["headers"] as? [[String]]) ?? []
                let headers: [(String, String)] = rawHeaders.compactMap { $0.count == 2 ? ($0[0], $0[1]) : nil }
                group.enter()
                HttpTransport.send(method: "POST", url: reqURL, headers: headers, body: bodyStr.data(using: .utf8), timeoutSec: 180) { status, data, err in
                    defer { group.leave() }
                    guard err == nil, (200..<300).contains(status), let d = data, let text = String(data: d, encoding: .utf8) else {
                        resultsLock.lock()
                        lastErr = err?.localizedDescription ?? "Máy chủ AI trả lỗi HTTP \(status)."
                        resultsLock.unlock()
                        return
                    }
                    let commitRaw = self.takeCString(jobId.withCString { jp in
                        url.lastPathComponent.withCString { cp in
                            text.withCString { bp in
                                schemaJSON.withCString { sp in
                                    zgo_ocr_commit_extract_response_json(s, jp, cp, bp, sp, nil)
                                }
                            }
                        }
                    })
                    if let cobj = self.parseJSONObj(commitRaw),
                       let out = cobj["outcome"] as? [String: Any],
                       let recs = out["records"] as? [[String: Any]] {
                        resultsLock.lock()
                        allRecords.append(contentsOf: recs)
                        resultsLock.unlock()
                    }
                }
            }
            group.wait()
            resultsLock.lock()
            let finalRecords = allRecords
            let finalErr = lastErr
            resultsLock.unlock()
            if finalRecords.isEmpty, let errMsg = finalErr {
                self.emit("scanner_extract_result", data: ["ok": false, "error": errMsg])
            } else {
                self.lastJobRecords[jobId] = finalRecords
                self.emit("scanner_extract_result", data: [
                    "ok": true,
                    "result": ["job_id": jobId, "records": finalRecords, "audit_logs": []],
                ])
            }
        }
    }

    func exportExtractXlsx(jobId: String, schema: [String: Any], outPath: String) {
        queue.async { [weak self] in
            guard let self = self, let s = self.session else { return }
            let schemaJSON = self.jsonString(schema)
            let raw = self.takeCString(jobId.withCString { jp in
                schemaJSON.withCString { sp in
                    outPath.withCString { op in
                        zgo_ocr_export_extract_xlsx_json(s, jp, sp, op)
                    }
                }
            })
            let obj = self.parseJSONObj(raw) ?? ["ok": false, "error": "Lỗi xuất Excel."]
            self.emit("scanner_export_result", data: obj)
        }
    }
}
