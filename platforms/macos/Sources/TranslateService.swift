import AppKit
import AVFoundation
import CoreGraphics
import Foundation
import Vision
import ZGoFFI

/// macOS translation service driving `ZgoTranslator` over native `URLSession`, `Vision` OCR,
/// `AVSpeechSynthesizer` TTS, `NSPasteboard` auto-monitor, and `0600` local API key vault.
final class TranslateService {
    private var translator: OpaquePointer?
    private let overlay = TranslateOverlayController()
    private let synthesizer = AVSpeechSynthesizer()
    private let workQueue = DispatchQueue(label: "vn.zgo.translate", qos: .userInitiated)

    private var configDict: [String: Any]
    private var secretsDict: [String: String]
    private var currentTheme: String = "system"

    private var clipboardTimer: Timer?
    private var lastChangeCount: Int = NSPasteboard.general.changeCount
    private var ignoreClipboardUntil: Date = .distantPast

    var onStateChanged: (() -> Void)?
    var onTranslateResult: (([String: Any]) -> Void)?

    private static var translateConfigURL: URL {
        ZgoConfig.configDirectoryURL.appendingPathComponent("translate.json", isDirectory: false)
    }

    private static var secretsURL: URL {
        ZgoConfig.configDirectoryURL.appendingPathComponent("secrets.json", isDirectory: false)
    }

    private static func defaultProviders() -> [[String: Any]] {
        [
            ["kind": "free_google_gtx", "enabled": true, "priority": 0, "endpoint": "", "model": ""],
            ["kind": "free_microsoft", "enabled": true, "priority": 1, "endpoint": "", "model": ""],
            ["kind": "free_google_web", "enabled": true, "priority": 2, "endpoint": "", "model": ""],
            ["kind": "ai_openai_compat", "enabled": false, "priority": 10, "endpoint": "https://api.openai.com/v1/chat/completions", "model": "gpt-4o-mini"],
            ["kind": "ai_gemini", "enabled": false, "priority": 11, "endpoint": "https://generativelanguage.googleapis.com", "model": "gemini-2.5-flash"],
            ["kind": "ai_claude", "enabled": false, "priority": 12, "endpoint": "https://api.anthropic.com/v1/messages", "model": "claude-3-5-haiku-latest"],
        ]
    }

    private static func defaultConfig() -> [String: Any] {
        [
            "enabled": true,
            "source_lang": "auto",
            "target_lang": "vi",
            "tone": "natural",
            "auto_clipboard": false,
            "show_original_in_overlay": true,
            "overlay_auto_hide_sec": 8,
            "tts_enabled": true,
            "tts_auto_speak": false,
            "context_window": 2,
            "preprocess": [
                "skip_only_punctuation": true,
                "strip_markup_tags": true,
                "dedup_repeated_chars": false,
                "dedup_repeated_phrases": false,
                "normalize_whitespace": true,
            ],
            "providers": defaultProviders(),
            "glossary": [],
            "error_fixes": [],
        ]
    }

    private static let providerLabels: [String: String] = [
        "free_google_gtx": "Dịch nhanh 1 (Miễn phí)",
        "free_microsoft": "Dịch nhanh 2 (Miễn phí)",
        "free_google_web": "Dịch nhanh 3 (Miễn phí)",
        "ai_openai_compat": "Trợ lý AI / Local (Tùy chọn)",
        "ai_gemini": "AI Đám mây A (Khóa riêng)",
        "ai_claude": "AI Đám mây B (Khóa riêng)",
    ]

    init() {
        var loadedCfg = Self.defaultConfig()
        if let data = try? Data(contentsOf: Self.translateConfigURL),
           let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] {
            for (k, v) in obj { loadedCfg[k] = v }
        }
        self.configDict = loadedCfg

        if let sdata = try? Data(contentsOf: Self.secretsURL),
           let sobj = (try? JSONSerialization.jsonObject(with: sdata)) as? [String: String] {
            self.secretsDict = sobj
        } else {
            self.secretsDict = [:]
        }

        let cfgJson = Self.jsonString(configDict)
        self.translator = cfgJson.withCString { zgo_translator_new($0) }
        if self.translator == nil {
            self.translator = zgo_translator_new(nil)
        }

        overlay.onCopy = { [weak self] text in
            self?.writeClipboardSuppressed(text)
        }
        overlay.onSpeak = { [weak self] text in
            self?.speak(text: text, lang: (self?.configDict["target_lang"] as? String) ?? "vi")
        }

        syncClipboardMonitor()
    }

    deinit {
        clipboardTimer?.invalidate()
        overlay.hide()
        if let tr = translator {
            zgo_translator_free(tr)
            translator = nil
        }
    }

    var autoClipboardEnabled: Bool {
        (configDict["auto_clipboard"] as? Bool) ?? false
    }

    func applyTheme(_ theme: String) {
        currentTheme = theme
        overlay.applyTheme(theme)
    }

    func stop() {
        clipboardTimer?.invalidate()
        clipboardTimer = nil
        overlay.hide()
        stopSpeaking()
    }

    func applyConfigPatch(_ patch: [String: Any]) {
        for (k, v) in patch {
            if k == "preprocess",
               var pre = configDict["preprocess"] as? [String: Any],
               let sub = v as? [String: Any] {
                for (pk, pv) in sub { pre[pk] = pv }
                configDict["preprocess"] = pre
            } else if k == "skip_only_punctuation" || k == "strip_markup_tags" || k == "dedup_repeated_chars" || k == "dedup_repeated_phrases" {
                var pre = (configDict["preprocess"] as? [String: Any]) ?? [:]
                pre[k] = v
                configDict["preprocess"] = pre
            } else {
                configDict[k] = v
            }
        }
        let hideSec = (configDict["overlay_auto_hide_sec"] as? Int) ?? 8
        configDict["overlay_auto_hide_sec"] = max(0, min(30, hideSec))
        saveConfig()

        let json = Self.jsonString(configDict)
        if let tr = translator {
            _ = json.withCString { zgo_translator_apply_config(tr, $0) }
        }
        syncClipboardMonitor()
        notifyStateChanged()
    }

    func setApiKey(provider: String, apiKey: String) {
        let trimmed = apiKey.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            clearApiKey(provider: provider)
            return
        }
        secretsDict[provider] = trimmed
        saveSecrets()
        notifyStateChanged()
    }

    func clearApiKey(provider: String) {
        secretsDict.removeValue(forKey: provider)
        saveSecrets()
        notifyStateChanged()
    }

    func clearHistory() {
        if let tr = translator {
            zgo_translator_clear_history(tr)
        }
        notifyStateChanged()
    }

    func speak(text: String, lang: String) {
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return }
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            self.synthesizer.stopSpeaking(at: .immediate)
            let utterance = AVSpeechUtterance(string: trimmed)
            let bcp = Self.bcp47Tag(for: lang)
            utterance.voice = AVSpeechSynthesisVoice(language: bcp)
            self.synthesizer.speak(utterance)
        }
    }

    func stopSpeaking() {
        DispatchQueue.main.async { [weak self] in
            self?.synthesizer.stopSpeaking(at: .immediate)
        }
    }

    func translateClipboard(autoMonitor: Bool = false) {
        guard let text = NSPasteboard.general.string(forType: .string),
              !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
        else {
            return
        }
        translateText(
            text: text,
            sourceLang: nil,
            targetLang: nil,
            origin: autoMonitor ? "clipboard_auto" : "clipboard",
            showOverlay: true
        )
    }

    func translateSelection() {
        ignoreClipboardUntil = Date().addingTimeInterval(0.9)
        let prev = NSPasteboard.general.string(forType: .string)
        let prevCount = NSPasteboard.general.changeCount

        let source = CGEventSource(stateID: .hidSystemState)
        let cKey: CGKeyCode = 0x08
        if let down = CGEvent(keyboardEventSource: source, virtualKey: cKey, keyDown: true),
           let up = CGEvent(keyboardEventSource: source, virtualKey: cKey, keyDown: false) {
            down.flags = .maskCommand
            up.flags = .maskCommand
            down.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
            up.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
            down.post(tap: .cghidEventTap)
            up.post(tap: .cghidEventTap)
        }

        workQueue.asyncAfter(deadline: .now() + 0.18) { [weak self] in
            guard let self = self else { return }
            let changed = NSPasteboard.general.changeCount != prevCount
            let selected = changed ? (NSPasteboard.general.string(forType: .string) ?? "") : ""
            if let old = prev, changed {
                self.writeClipboardSuppressed(old)
            }
            if !selected.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                self.translateText(text: selected, sourceLang: nil, targetLang: nil, origin: "selection", showOverlay: true)
            }
        }
    }

    func captureOcrAndTranslate() {
        workQueue.async { [weak self] in
            guard let self = self else { return }
            let tmpPath = NSTemporaryDirectory() + "zgo-ocr-\(UUID().uuidString).png"
            defer { try? FileManager.default.removeItem(atPath: tmpPath) }

            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
            proc.arguments = ["-i", "-s", "-x", tmpPath]
            do {
                try proc.run()
                proc.waitUntilExit()
            } catch {
                return
            }

            guard proc.terminationStatus == 0,
                  FileManager.default.fileExists(atPath: tmpPath),
                  let image = NSImage(contentsOfFile: tmpPath),
                  let cgImage = image.cgImage(forProposedRect: nil, context: nil, hints: nil)
            else {
                return
            }

            let req = VNRecognizeTextRequest()
            req.recognitionLevel = .accurate
            req.usesLanguageCorrection = true
            let handler = VNImageRequestHandler(cgImage: cgImage, options: [:])
            do {
                try handler.perform([req])
            } catch {
                self.showErrorOverlay("Nhận diện OCR thất bại: \(error.localizedDescription)")
                return
            }

            let lines = (req.results ?? []).compactMap { $0.topCandidates(1).first?.string }
            let recognized = lines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
            if recognized.isEmpty {
                self.showErrorOverlay("Không nhận diện được chữ trong vùng đã chọn.")
                return
            }
            self.translateText(text: recognized, sourceLang: nil, targetLang: nil, origin: "ocr", showOverlay: true)
        }
    }

    func translateText(text: String, sourceLang: String?, targetLang: String?, origin: String = "manual", showOverlay: Bool = false) {
        workQueue.async { [weak self] in
            guard let self = self, let tr = self.translator else { return }
            let started = Date()

            let reqObj: [String: Any] = [
                "text": text,
                "source_lang": sourceLang ?? (self.configDict["source_lang"] as? String) ?? "auto",
                "target_lang": targetLang ?? (self.configDict["target_lang"] as? String) ?? "vi",
                "origin": origin,
            ]
            let reqJSON = Self.jsonString(reqObj)
            let keysJSON = Self.jsonString(self.secretsDict)

            let planStr: String? = reqJSON.withCString { rPtr in
                keysJSON.withCString { kPtr in
                    self.takeCString(zgo_translator_prepare_json(tr, rPtr, kPtr))
                }
            }
            guard let planStr = planStr,
                  let planData = planStr.data(using: .utf8),
                  let plan = (try? JSONSerialization.jsonObject(with: planData)) as? [String: Any],
                  let kind = plan["kind"] as? String
            else {
                self.emitError("Không thể chuẩn bị yêu cầu dịch (kiểm tra văn bản hoặc khóa API).", showOverlay: showOverlay)
                return
            }

            if kind == "cache_hit", let out = plan["output"] as? [String: Any] {
                self.handleOutput(out, showOverlay: showOverlay)
                return
            }

            guard kind == "requests",
                  let candidates = plan["candidates"] as? [[String: Any]]
            else {
                self.emitError("Không có máy chủ dịch khả dụng.", showOverlay: showOverlay)
                return
            }

            let metaObj: [String: Any] = [
                "original_text": plan["original_text"] ?? text,
                "cleaned_text": plan["cleaned_text"] ?? text,
                "source_lang": plan["source_lang"] ?? "auto",
                "target_lang": plan["target_lang"] ?? "vi",
                "origin": plan["origin"] ?? origin,
            ]
            let metaJSON = Self.jsonString(metaObj)

            for cand in candidates {
                guard let reqSpec = cand["request"] as? [String: Any],
                      let urlStr = reqSpec["url"] as? String,
                      let url = URL(string: urlStr)
                else { continue }

                var urlReq = URLRequest(url: url)
                urlReq.httpMethod = (reqSpec["method"] as? String) ?? "GET"
                let timeoutMs = (reqSpec["timeout_ms"] as? NSNumber)?.doubleValue ?? 10000
                urlReq.timeoutInterval = max(3.0, timeoutMs / 1000.0)
                if let headers = reqSpec["headers"] as? [[String]] {
                    for pair in headers where pair.count == 2 {
                        urlReq.setValue(pair[1], forHTTPHeaderField: pair[0])
                    }
                }
                if let body = reqSpec["body"] as? String {
                    urlReq.httpBody = body.data(using: .utf8)
                }

                let sem = DispatchSemaphore(value: 0)
                var status: UInt16 = 0
                var bodyStr = ""
                let task = URLSession.shared.dataTask(with: urlReq) { data, resp, _ in
                    if let http = resp as? HTTPURLResponse {
                        status = UInt16(max(0, min(65535, http.statusCode)))
                    }
                    if let d = data {
                        bodyStr = String(data: d, encoding: .utf8) ?? ""
                    }
                    sem.signal()
                }
                task.resume()
                _ = sem.wait(timeout: .now() + urlReq.timeoutInterval + 2.0)
                if status == 0 { continue }

                let latencyMs = UInt32(max(0, Int(Date().timeIntervalSince(started) * 1000)))
                let candJSON = Self.jsonString(cand)
                let outStr: String? = metaJSON.withCString { mPtr in
                    candJSON.withCString { cPtr in
                        bodyStr.withCString { bPtr in
                            self.takeCString(zgo_translator_commit_response_json(tr, mPtr, cPtr, status, bPtr, latencyMs))
                        }
                    }
                }
                if let outStr = outStr,
                   let outData = outStr.data(using: .utf8),
                   let outObj = (try? JSONSerialization.jsonObject(with: outData)) as? [String: Any] {
                    self.handleOutput(outObj, showOverlay: showOverlay)
                    return
                }
            }

            self.emitError("Tất cả máy chủ dịch đều thất bại.", showOverlay: showOverlay)
        }
    }

    func snapshotDict() -> [String: Any] {
        let pre = (configDict["preprocess"] as? [String: Any]) ?? [:]
        let rawProviders = (configDict["providers"] as? [[String: Any]]) ?? Self.defaultProviders()
        let providers: [[String: Any]] = rawProviders.map { p in
            let id = (p["kind"] as? String) ?? ""
            let isAi = id.hasPrefix("ai_")
            return [
                "id": id,
                "label": Self.providerLabels[id] ?? id,
                "enabled": (p["enabled"] as? Bool) ?? false,
                "priority": (p["priority"] as? Int) ?? 0,
                "is_ai": isAi,
                "supports_api_key": isAi,
                "has_api_key": !(secretsDict[id] ?? "").isEmpty,
                "endpoint": (p["endpoint"] as? String) ?? "",
                "model": (p["model"] as? String) ?? "",
            ]
        }

        var history: [[String: Any]] = []
        if let tr = translator,
           let histStr = takeCString(zgo_translator_history_json(tr)),
           let hData = histStr.data(using: .utf8),
           let hArr = (try? JSONSerialization.jsonObject(with: hData)) as? [[String: Any]] {
            history = hArr
        }

        return [
            "enabled": (configDict["enabled"] as? Bool) ?? true,
            "source_lang": (configDict["source_lang"] as? String) ?? "auto",
            "target_lang": (configDict["target_lang"] as? String) ?? "vi",
            "tone": (configDict["tone"] as? String) ?? "natural",
            "auto_clipboard": autoClipboardEnabled,
            "show_original_in_overlay": (configDict["show_original_in_overlay"] as? Bool) ?? true,
            "overlay_auto_hide_sec": (configDict["overlay_auto_hide_sec"] as? Int) ?? 8,
            "tts_enabled": (configDict["tts_enabled"] as? Bool) ?? true,
            "tts_auto_speak": (configDict["tts_auto_speak"] as? Bool) ?? false,
            "skip_only_punctuation": (pre["skip_only_punctuation"] as? Bool) ?? true,
            "strip_markup_tags": (pre["strip_markup_tags"] as? Bool) ?? true,
            "dedup_repeated_chars": (pre["dedup_repeated_chars"] as? Bool) ?? false,
            "dedup_repeated_phrases": (pre["dedup_repeated_phrases"] as? Bool) ?? false,
            "providers": providers,
            "glossary": (configDict["glossary"] as? [[String: Any]]) ?? [],
            "error_fixes": (configDict["error_fixes"] as? [[String: Any]]) ?? [],
            "history": history,
        ]
    }

    // MARK: - Private helpers

    private func handleOutput(_ out: [String: Any], showOverlay: Bool) {
        let translated = (out["translated_text"] as? String) ?? ""
        let original = (out["cleaned_text"] as? String) ?? ""
        let src = (out["detected_lang"] as? String) ?? (out["source_lang"] as? String) ?? "auto"
        let tgt = (out["target_lang"] as? String) ?? "vi"
        let providerLabel = (out["provider_label"] as? String) ?? ""

        if showOverlay {
            let showOrig = (configDict["show_original_in_overlay"] as? Bool) ?? true
            let hideSec = (configDict["overlay_auto_hide_sec"] as? Int) ?? 8
            overlay.show(
                header: "\(src) -> \(tgt) · \(providerLabel)",
                original: showOrig ? original : nil,
                translated: translated,
                theme: currentTheme,
                autoHideSec: hideSec
            )
        }
        if ((configDict["tts_enabled"] as? Bool) ?? true) && ((configDict["tts_auto_speak"] as? Bool) ?? false) {
            speak(text: translated, lang: tgt)
        }
        var payload: [String: Any] = out
        payload["ok"] = true
        DispatchQueue.main.async { [weak self] in
            self?.onTranslateResult?(payload)
            self?.onStateChanged?()
        }
    }

    private func emitError(_ msg: String, showOverlay: Bool) {
        if showOverlay {
            showErrorOverlay(msg)
        }
        DispatchQueue.main.async { [weak self] in
            self?.onTranslateResult?(["ok": false, "message": msg])
        }
    }

    private func showErrorOverlay(_ msg: String) {
        overlay.show(header: "zGo — Dịch thuật", original: nil, translated: msg, theme: currentTheme, autoHideSec: 5)
    }

    private func syncClipboardMonitor() {
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            self.clipboardTimer?.invalidate()
            self.clipboardTimer = nil
            guard self.autoClipboardEnabled else { return }
            self.lastChangeCount = NSPasteboard.general.changeCount
            self.clipboardTimer = Timer.scheduledTimer(withTimeInterval: 0.45, repeats: true) { [weak self] _ in
                guard let self = self else { return }
                let count = NSPasteboard.general.changeCount
                guard count != self.lastChangeCount else { return }
                self.lastChangeCount = count
                if Date() < self.ignoreClipboardUntil { return }
                self.translateClipboard(autoMonitor: true)
            }
        }
    }

    private func writeClipboardSuppressed(_ text: String) {
        ignoreClipboardUntil = Date().addingTimeInterval(0.8)
        let pb = NSPasteboard.general
        pb.clearContents()
        _ = pb.setString(text, forType: .string)
        lastChangeCount = pb.changeCount
    }

    private func saveConfig() {
        let dir = ZgoConfig.configDirectoryURL
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        if let data = try? JSONSerialization.data(withJSONObject: configDict, options: [.prettyPrinted, .sortedKeys]) {
            try? data.write(to: Self.translateConfigURL, options: .atomic)
        }
    }

    private func saveSecrets() {
        let dir = ZgoConfig.configDirectoryURL
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        if secretsDict.isEmpty {
            try? FileManager.default.removeItem(at: Self.secretsURL)
            return
        }
        if let data = try? JSONSerialization.data(withJSONObject: secretsDict, options: [.prettyPrinted]) {
            try? data.write(to: Self.secretsURL, options: .atomic)
            try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: Self.secretsURL.path)
        }
    }

    private func notifyStateChanged() {
        DispatchQueue.main.async { [weak self] in
            self?.onStateChanged?()
        }
    }

    private func takeCString(_ ptr: UnsafeMutablePointer<CChar>?) -> String? {
        guard let ptr = ptr else { return nil }
        defer { zgo_string_free(ptr) }
        return String(cString: ptr)
    }

    private static func jsonString(_ obj: Any) -> String {
        guard let data = try? JSONSerialization.data(withJSONObject: obj),
              let str = String(data: data, encoding: .utf8)
        else { return "{}" }
        return str
    }

    private static func bcp47Tag(for code: String) -> String {
        switch code.lowercased() {
        case "vi": return "vi-VN"
        case "en": return "en-US"
        case "zh": return "zh-CN"
        case "cht": return "zh-TW"
        case "ja": return "ja-JP"
        case "ko": return "ko-KR"
        case "fr": return "fr-FR"
        case "de": return "de-DE"
        case "es": return "es-ES"
        case "ru": return "ru-RU"
        case "th": return "th-TH"
        default: return "en-US"
        }
    }
}
