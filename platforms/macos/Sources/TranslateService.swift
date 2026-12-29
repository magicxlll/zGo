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
    /// The only queue that touches `translator`. Never waits for the network.
    private let workQueue = DispatchQueue(label: "vn.zgo.translate", qos: .userInitiated)
    /// Head start of a free provider before the next free one is asked as well.
    private static let hedgeDelay: TimeInterval = 0.6

    private var configDict: [String: Any]
    private var secretsDict: [String: String]
    private var currentTheme: String = "system"

    private var clipboardTimer: Timer?
    private var lastChangeCount: Int = NSPasteboard.general.changeCount
    var ignoreClipboardUntil: Date = .distantPast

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
            "selection_translate_icon": true,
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

    var hotkeys: KeyboardTap.TranslateHotkeys {
        var hotkeys = KeyboardTap.TranslateHotkeys()
        if let slug = configDict["hotkey_selection"] as? String { hotkeys.selection = slug }
        if let slug = configDict["hotkey_ocr"] as? String { hotkeys.ocr = slug }
        if let slug = configDict["hotkey_quick_panel"] as? String { hotkeys.panel = slug }
        return hotkeys
    }

    var selectionTranslateIconEnabled: Bool {
        (configDict["selection_translate_icon"] as? Bool) ?? true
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
        workQueue.async { [weak self] in
            _ = zgo_translator_apply_config(self?.translator, json)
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
        workQueue.async { [weak self] in
            zgo_translator_clear_history(self?.translator)
            self?.notifyStateChanged()
        }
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
        // Never send secrets to a translation service without being asked to.
        if autoMonitor && zgo_is_sensitive_text(text) { return }
        translateText(
            text: text,
            sourceLang: nil,
            targetLang: nil,
            origin: autoMonitor ? "clipboard_auto" : "clipboard",
            showOverlay: true
        )
    }

    /// Copies the selection of the frontmost application and translates it, then restores the
    /// clipboard text.
    func translateSelection() {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            // Held hotkey modifiers would change the copy shortcut.
            let modifiers: CGEventFlags = [.maskCommand, .maskShift, .maskAlternate, .maskControl]
            _ = Self.wait(upTo: 0.6) {
                CGEventSource.flagsState(.combinedSessionState).intersection(modifiers).isEmpty
            }
            let pasteboard = NSPasteboard.general
            let previous = pasteboard.string(forType: .string)
            let before = pasteboard.changeCount
            DispatchQueue.main.sync { self?.ignoreClipboardUntil = Date().addingTimeInterval(1.5) }
            Self.postCopyShortcut()

            guard Self.wait(upTo: 0.5, until: { pasteboard.changeCount != before }) else {
                self?.showErrorOverlay("Không có vùng chọn để dịch.")
                return
            }
            let copied = pasteboard.changeCount
            let selected = pasteboard.string(forType: .string) ?? ""
            DispatchQueue.main.async {
                guard let self = self else { return }
                if let previous = previous, pasteboard.changeCount == copied {
                    self.writeClipboardSuppressed(previous)
                }
                if selected.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                    self.showErrorOverlay("Không có vùng chọn để dịch.")
                } else {
                    self.translateText(text: selected, sourceLang: nil, targetLang: nil, origin: "selection", showOverlay: true)
                }
            }
        }
    }

    private static func wait(upTo limit: TimeInterval, until done: () -> Bool) -> Bool {
        let deadline = Date().addingTimeInterval(limit)
        while !done() {
            guard Date() < deadline else { return false }
            usleep(15_000)
        }
        return true
    }

    private static func postCopyShortcut() {
        let source = CGEventSource(stateID: .hidSystemState)
        let cKey: CGKeyCode = 0x08
        for keyDown in [true, false] {
            guard let event = CGEvent(keyboardEventSource: source, virtualKey: cKey, keyDown: keyDown) else { continue }
            event.flags = .maskCommand
            event.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
            event.post(tap: .cghidEventTap)
        }
    }

    func captureOcrAndTranslate() {
        // Waits while the user draws the region, so it must not hold `workQueue`.
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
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
            // Older systems reject languages they cannot read.
            let supported = (try? req.supportedRecognitionLanguages()) ?? []
            let wanted = ["vi-VN", "vi-VT", "en-US"].filter(supported.contains)
            if !wanted.isEmpty { req.recognitionLanguages = wanted }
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
        // Settings belong to the main thread.
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            let request = Self.jsonString([
                "text": text,
                "source_lang": sourceLang ?? (self.configDict["source_lang"] as? String) ?? "auto",
                "target_lang": targetLang ?? (self.configDict["target_lang"] as? String) ?? "vi",
                "origin": origin,
            ])
            let keys = Self.jsonString(self.secretsDict)
            self.workQueue.async { self.startTranslation(request: request, keys: keys, showOverlay: showOverlay) }
        }
    }

    /// Runs on `workQueue`.
    private func startTranslation(request: String, keys: String, showOverlay: Bool) {
        guard let planJSON = takeZgoString(zgo_translator_prepare_json(translator, request, keys)),
              let plan = jsonObject(planJSON), let kind = plan["kind"] as? String
        else {
            emitError("Không thể chuẩn bị yêu cầu dịch (kiểm tra văn bản hoặc khóa API).", showOverlay: showOverlay)
            return
        }
        if kind == "cache_hit", let out = plan["output"] as? [String: Any] {
            handleOutput(out, showOverlay: showOverlay)
            return
        }
        guard kind == "requests", let candidates = plan["candidates"] as? [[String: Any]], !candidates.isEmpty else {
            emitError("Không có máy chủ dịch khả dụng.", showOverlay: showOverlay)
            return
        }
        askNext(TranslationRun(planJSON: planJSON, candidates: candidates, showOverlay: showOverlay))
    }

    /// One translation in progress. Only touched on `workQueue`.
    private final class TranslationRun {
        let planJSON: String
        let candidates: [[String: Any]]
        let showOverlay: Bool
        let started = Date()
        var next = 0
        var running = 0
        var finished = false
        var tasks: [Int: URLSessionDataTask] = [:]

        init(planJSON: String, candidates: [[String: Any]], showOverlay: Bool) {
            self.planJSON = planJSON
            self.candidates = candidates
            self.showOverlay = showOverlay
        }

        /// Paid providers wait until every free one has failed.
        var canHedge: Bool {
            next < candidates.count && (candidates[next]["is_ai"] as? Bool) != true
        }
    }

    /// Asks the next provider, and another free one if there is no answer after a while.
    private func askNext(_ run: TranslationRun) {
        guard !run.finished else { return }
        guard run.next < run.candidates.count, run.running == 0 || run.canHedge else {
            if run.running == 0 {
                run.finished = true
                emitError("Tất cả máy chủ dịch đều thất bại.", showOverlay: run.showOverlay)
            }
            return
        }
        let index = run.next
        run.next += 1
        run.running += 1
        let requests = (run.candidates[index]["requests"] as? [[String: Any]]) ?? []
        send(requests[...], responses: [], candidate: index, run: run)

        if run.canHedge {
            workQueue.asyncAfter(deadline: .now() + Self.hedgeDelay) { [weak self] in
                // Skipped if a failure already moved on to the next provider.
                if run.next == index + 1, run.running > 0 { self?.askNext(run) }
            }
        }
    }

    /// Sends the chunks of one provider in order, then commits all responses together.
    private func send(
        _ requests: ArraySlice<[String: Any]>, responses: [[String: Any]], candidate index: Int, run: TranslationRun
    ) {
        guard !run.finished else { return }
        guard let spec = requests.first else {
            commit(responses, candidate: index, run: run)
            return
        }
        guard let request = Self.urlRequest(spec) else {
            fail(index, run)
            return
        }
        let task = URLSession.shared.dataTask(with: request) { [weak self] data, response, _ in
            guard let self = self else { return }
            self.workQueue.async {
                guard !run.finished else { return }
                guard let http = response as? HTTPURLResponse, let body = data else {
                    self.fail(index, run)
                    return
                }
                // An error answer makes the rest of the text pointless.
                guard (200..<300).contains(http.statusCode) else {
                    self.fail(index, run)
                    return
                }
                let answer: [String: Any] = ["status": http.statusCode, "body": String(decoding: body, as: UTF8.self)]
                self.send(requests.dropFirst(), responses: responses + [answer], candidate: index, run: run)
            }
        }
        run.tasks[index] = task
        task.resume()
    }

    private func fail(_ index: Int, _ run: TranslationRun) {
        zgo_translator_note_failure(translator, run.candidates[index]["provider_id"] as? String)
        run.running -= 1
        askNext(run)
    }

    private func commit(_ responses: [[String: Any]], candidate index: Int, run: TranslationRun) {
        let latencyMs = UInt32(max(0, Date().timeIntervalSince(run.started) * 1000))
        let output = zgo_translator_commit_json(
            translator, run.planJSON, UInt32(index), Self.jsonString(responses), latencyMs
        )
        // The core has already recorded the failure of an unreadable answer.
        guard let out = jsonObject(takeZgoString(output)) else {
            run.running -= 1
            askNext(run)
            return
        }
        run.finished = true
        run.tasks.values.forEach { $0.cancel() }
        handleOutput(out, showOverlay: run.showOverlay)
    }

    private static func urlRequest(_ spec: [String: Any]) -> URLRequest? {
        guard let url = (spec["url"] as? String).flatMap(URL.init(string:)) else { return nil }
        var request = URLRequest(url: url)
        request.httpMethod = (spec["method"] as? String) ?? "GET"
        let timeoutMs = (spec["timeout_ms"] as? NSNumber)?.doubleValue ?? 10000
        request.timeoutInterval = max(3.0, timeoutMs / 1000.0)
        for pair in (spec["headers"] as? [[String]]) ?? [] where pair.count == 2 {
            request.setValue(pair[1], forHTTPHeaderField: pair[0])
        }
        request.httpBody = (spec["body"] as? String)?.data(using: .utf8)
        return request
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
        if let histStr = workQueue.sync(execute: { takeZgoString(zgo_translator_history_json(translator)) }),
           let hData = histStr.data(using: .utf8),
           let hArr = (try? JSONSerialization.jsonObject(with: hData)) as? [[String: Any]] {
            history = hArr
        }

        return [
            "enabled": (configDict["enabled"] as? Bool) ?? true,
            "source_lang": (configDict["source_lang"] as? String) ?? "auto",
            "target_lang": (configDict["target_lang"] as? String) ?? "vi",
            "tone": (configDict["tone"] as? String) ?? "natural",
            "selection_translate_icon": selectionTranslateIconEnabled,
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
            "hotkey_selection": hotkeys.selection,
            "hotkey_ocr": hotkeys.ocr,
            "hotkey_quick_panel": hotkeys.panel,
        ]
    }

    // MARK: - Private helpers

    private func handleOutput(_ out: [String: Any], showOverlay: Bool) {
        DispatchQueue.main.async { [weak self] in
            self?.showOutput(out, showOverlay: showOverlay)
        }
    }

    private func showOutput(_ out: [String: Any], showOverlay: Bool) {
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
        onTranslateResult?(payload)
        onStateChanged?()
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
                if Date() < self.ignoreClipboardUntil || Self.isMarkedPrivate(.general) { return }
                self.translateClipboard(autoMonitor: true)
            }
        }
    }

    /// Returns whether the owner (typically a password manager) asked clipboard tools to look away.
    private static func isMarkedPrivate(_ pasteboard: NSPasteboard) -> Bool {
        let markers = ["ConcealedType", "TransientType", "AutoGeneratedType"]
        let types = pasteboard.types ?? []
        return markers.contains { types.contains(NSPasteboard.PasteboardType("org.nspasteboard." + $0)) }
    }

    func writeClipboardSuppressed(_ text: String) {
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
