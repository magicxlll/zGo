import AppKit
import ApplicationServices
import Foundation
import ZGoFFI

private func normalizeCharsetName(_ raw: String) -> String {
    switch raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() {
    case "unicode":
        return "Unicode"
    case "tcvn3", "tcvn3 (abc)", "abc":
        return "TCVN3 (ABC)"
    case "vni_windows", "vni windows", "vni":
        return "VNI Windows"
    case "unicode_comp", "unicode_compound", "unicode tổ hợp":
        return "Unicode tổ hợp"
    case "windows_1258", "windows 1258 codepage":
        return "Windows 1258 codepage"
    case "viqr":
        return "VIQR"
    case "viscii":
        return "VISCII"
    case "vps":
        return "VPS"
    case "bkhcm1", "bkhcm 1":
        return "BKHCM 1"
    case "bkhcm2", "bkhcm 2":
        return "BKHCM 2"
    case "vietware_x", "vietware x":
        return "Vietware X"
    case "vietware_full", "vietware full":
        return "Vietware Full"
    case "utf8", "utf-8":
        return "UTF-8"
    case "ncr_decimal", "ncr decimal":
        return "NCR Decimal"
    case "ncr_hex", "ncr hex":
        return "NCR Hex"
    default:
        return raw
    }
}

func nowMs() -> UInt64 {
    UInt64(max(0, Date().timeIntervalSince1970 * 1000))
}

/// Connects the settings UI to zGo Core: configuration, typing, learning, search, and updates.
///
/// Runs on the main thread. Keys are handled by `KeyboardTap`, fields by `FocusProbe`.
final class RustBridge {
    private let keyboard: KeyboardTap
    private let focusProbe = FocusProbe()
    /// The learning store; changes made while typing go through `habitsQueue`.
    private let habits: Protected<OpaquePointer?>
    private let habitsQueue = DispatchQueue(label: "dev.zgo.habits", qos: .utility)
    private let configQueue = DispatchQueue(label: "dev.zgo.config", qos: .utility)
    private var searchHandle: OpaquePointer?
    private let searchLock = NSLock()
    private let searchQueue = DispatchQueue(label: "dev.zgo.search", qos: .userInitiated)
    private let indexQueue = DispatchQueue(label: "dev.zgo.search.index", qos: .utility)
    private var latestSearch = 0
    private var searchIndexing: Bool = false
    private var workspaceObserver: NSObjectProtocol?
    /// Only touched on `habitsQueue`.
    private var pendingHabitsSave: DispatchWorkItem?

    private let ghostOverlay = GhostOverlayController()
    private let selectionIcon = SelectionIconController()
    /// What `FocusProbe` last reported, kept to re-derive the policy when settings change.
    private let fieldHints = Protected<String>("{}")
    /// Current configuration for code outside the main thread.
    private let sharedConfig: Protected<(json: String, macros: String)>
    private let updater: ZgoUpdater
    let translateService = TranslateService()
    let captureService = CaptureService()
    let clipboardService = ClipboardService()
    let ocrService = OcrService()
    private var lastExternalApp: NSRunningApplication?

    private(set) var config: ZgoConfig {
        didSet { publishConfig() }
    }
    private(set) var listenerActive: Bool = false
    private(set) var focusedApp: String = ""
    private(set) var focusedAppName: String = ""
    private(set) var focusedAppExcluded: Bool = false
    private(set) var activeProfileRaw: UInt32 = ZGO_PROFILE_NORMAL.rawValue
    private(set) var activeProfileSlug: String = "normal"
    private(set) var lastError: String?
    private let smartCaseLock = NSLock()
    private var lastCaseCycle: (original: String, current: String, trailingWs: String, mode: String, origClip: String?, hadSelection: Bool, canSmoothRepeat: Bool, axOrigin: Int?, time: Date)?
    private var clipboardRestoreGen: Int = 0

    var onStateChanged: (() -> Void)?
    var onTranslateResult: (([String: Any]) -> Void)?
    var onSearchStatus: ((String) -> Void)?
    var onOpenCompact: (() -> Void)?
    var onOpenTranslate: (() -> Void)?
    var onOpenSearch: (() -> Void)?
    var onOpenCapture: (() -> Void)?
    var onOpenClipboard: (() -> Void)?
    var onOpenScanner: (() -> Void)?
    var onCaptureOcrResult: ((String) -> Void)?
    var onCaptureReady: (([String: Any]) -> Void)?
    var onRecordingState: (([String: Any]) -> Void)?
    var onClipboardResults: ((String) -> Void)?
    var onOpenTranslateWithText: ((String) -> Void)?

    private var appVersion: String {
        (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String) ?? "0.0.1"
    }

    init() {
        let config = ZgoConfig.load()
        self.config = config
        self.sharedConfig = Protected((json: config.json, macros: "[]"))
        self.keyboard = KeyboardTap(configJSON: config.json, ghost: ghostOverlay)
        self.habits = Protected(zgo_habits_new(nil))
        let ver = (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String) ?? "0.0.1"
        self.updater = ZgoUpdater(currentVersion: ver)

        // Prevent Electron / hung apps from stalling accessibility calls.
        AXUIElementSetMessagingTimeout(AXUIElementCreateSystemWide(), 0.1)

        self.searchHandle = zgo_search_new()
        publishConfig()
        keyboard.applyConfig(config)
        ghostOverlay.applyAppearance(theme: config.theme, showBackground: config.ghost_show_background, opacity: config.ghost_opacity)
        selectionIcon.applyTheme(config.theme)
        translateService.applyTheme(config.theme)
        selectionIcon.onTranslateText = { [weak self] text in
            self?.translateService.translateText(
                text: text,
                sourceLang: nil,
                targetLang: nil,
                origin: "selection",
                showOverlay: true
            )
        }
        selectionIcon.onTranslateSelection = { [weak self] in
            self?.translateService.translateSelection()
        }
        keyboard.isPointInSelectionIcon = { [weak self] pt in
            self?.selectionIcon.containsQuartzPoint(pt) ?? false
        }
        connectTyping()

        self.updater.onStateChanged = { [weak self] in
            self?.notifyStateChanged()
        }
        self.translateService.onStateChanged = { [weak self] in
            self?.publishConfig()
            self?.notifyStateChanged()
        }
        self.translateService.onTranslateResult = { [weak self] payload in
            self?.onTranslateResult?(payload)
        }
        self.captureService.onWriteClipboardImage = { [weak self] pngData in
            guard let self = self else { return }
            self.translateService.ignoreClipboardUntil = Date().addingTimeInterval(1.5)
            self.clipboardService.suppressMonitor(seconds: 1.5)
            let pb = NSPasteboard.general
            pb.clearContents()
            pb.setData(pngData, forType: .png)
            if self.config.clipboard_history_enabled && !self.config.private_mode {
                self.clipboardService.recordImage(pngData, sourceApp: "zGo")
            }
        }
        self.captureService.onCaptureReady = { [weak self] payload in
            self?.onCaptureReady?(payload)
        }
        self.captureService.onRecordingState = { [weak self] payload in
            self?.onRecordingState?(payload)
        }
        self.captureService.onOcrText = { [weak self] text in
            self?.onCaptureOcrResult?(text)
        }
        self.clipboardService.isEnabled = { [weak self] in
            self?.config.clipboard_history_enabled ?? true
        }
        self.clipboardService.isPrivateOrExcluded = { [weak self] in
            guard let self = self else { return true }
            return self.config.private_mode || self.focusedAppExcluded
        }
        self.clipboardService.activeAppName = { [weak self] in
            self?.focusedAppName ?? ""
        }
        self.clipboardService.onResultsUpdated = { [weak self] resp in
            self?.onClipboardResults?(resp)
        }
    }

    private func connectTyping() {
        keyboard.onCommand = { [weak self] command in
            guard let self = self else { return }
            switch command {
            case .toggleVietnamese:
                self.toggleVietnamese()
            case .openCompact:
                self.onOpenCompact?()
            case .convertClipboard:
                _ = self.convertClipboard(from: "tcvn3", to: "unicode", caseMode: "keep", stripDiacritics: false)
            case let .cycleSmartCase(isRepeat):
                self.cycleSelectedTextCase(typingTarget: nil, isRepeat: isRepeat)
            case let .cycleSmartCaseTyping(text, trailingWs, backspaces):
                self.cycleSelectedTextCase(typingTarget: (text: text, trailingWs: trailingWs, backspaces: backspaces), isRepeat: false)
            case .translateSelection:
                self.translateService.translateSelection()
            case let .selectionEnded(down, up):
                let pid = NSWorkspace.shared.frontmostApplication?.processIdentifier ?? 0
                self.selectionIcon.scheduleCandidate(
                    down: down,
                    up: up,
                    pid: pid,
                    enabled: self.translateService.selectionTranslateIconEnabled,
                    privateMode: self.config.private_mode
                )
            case .dismissSelectionIcon:
                self.selectionIcon.dismiss()
            case .translateScreenRegion:
                self.translateService.captureOcrAndTranslate()
            case .openTranslate:
                self.onOpenTranslate?()
            case .openSearch:
                self.onOpenSearch?()
            case .openCapture:
                self.onOpenCapture?()
            case .captureRegion:
                self.captureService.captureRegion(autoCopy: self.config.capture_auto_copy)
            case .captureFullscreen:
                self.captureService.captureFullscreen(autoCopy: self.config.capture_auto_copy)
            case .captureRecordToggle:
                if self.captureService.isRecording {
                    self.captureService.stopRecording()
                } else {
                    self.onOpenCapture?()
                    self.captureService.startRecording(region: false, mic: false)
                }
            case .openClipboard:
                self.onOpenClipboard?()
            case .pasteStackNext:
                self.popClipboardStackAndPaste()
            case .openScanner:
                self.onOpenScanner?()
            }
        }
        keyboard.onLineCompleted = { [weak self] line in
            self?.changeHabits { zgo_habits_learn($0, line, nowMs()) }
        }
        keyboard.onOverrideLearned = { [weak self] json in
            DispatchQueue.main.async { self?.rememberOverride(json) }
        }
        ghostOverlay.predict = { [weak self] line in
            guard let self = self else { return nil }
            let macros = self.sharedConfig.current.macros
            return self.habits.withLock { handle in
                takeZgoString(zgo_habits_predict_with_macros_json(handle, line, macros, nowMs()))
            }
        }
        ghostOverlay.onOutcome = { [weak self] suggestion, accepted in
            self?.habitsQueue.async {
                self?.habits.withLock { zgo_habits_note_ghost_outcome($0, suggestion, accepted) }
            }
        }
        focusProbe.onFocusMoved = { [weak self] in
            self?.keyboard.beginFieldProbe()
        }
        focusProbe.onHints = { [weak self] hints, generation in
            guard let self = self else { return }
            self.keyboard.applyField(hintsJSON: hints, configJSON: self.sharedConfig.current.json) {
                guard self.focusProbe.isCurrent(generation) else { return false }
                self.fieldHints.withLock { $0 = hints }
                return true
            }
        }
    }

    deinit {
        stop()
        if let handle = habits.current {
            zgo_habits_free(handle)
        }
        searchLock.lock()
        if let searchHandle = searchHandle {
            zgo_search_free(searchHandle)
            self.searchHandle = nil
        }
        searchLock.unlock()
    }

    var isEnabled: Bool { keyboard.isEnabled }

    func start() {
        refreshFocusedApp(applySmartSwitch: false)
        startWorkspaceObserver()
        installEventTap()
        searchQueue.async { [weak self] in self?.loadCachedSearchIndex() }
        notifyStateChanged()

        if config.ota_auto_check {
            DispatchQueue.main.asyncAfter(deadline: .now() + 3.0) { [weak self] in
                guard let self = self, self.config.ota_auto_check else { return }
                self.checkForUpdates()
            }
        }

        DispatchQueue.main.asyncAfter(deadline: .now() + 3.5) { [weak self] in
            self?.rebuildSearchIndexAsync()
        }
    }

    func stop() {
        ghostOverlay.dismiss()
        selectionIcon.dismiss()
        translateService.stop()
        focusProbe.stop()
        removeEventTap()
        if let observer = workspaceObserver {
            NSWorkspace.shared.notificationCenter.removeObserver(observer)
            workspaceObserver = nil
        }
        // Write what is still pending before the process ends.
        habitsQueue.sync { saveHabits() }
        configQueue.sync {}
    }

    func refreshListener() {
        ghostOverlay.dismiss()
        removeEventTap()
        installEventTap()
        refreshFocusedApp(applySmartSwitch: false)
        notifyStateChanged()
    }

    func applyOverlayTheme(_ theme: String) {
        ghostOverlay.applyAppearance(theme: theme, showBackground: config.ghost_show_background, opacity: config.ghost_opacity)
        selectionIcon.applyTheme(theme)
        translateService.applyTheme(theme)
    }

    var isMacOS27OrLater: Bool {
        ProcessInfo.processInfo.operatingSystemVersion.majorVersion >= 27
    }

    var macOSVersionString: String {
        let v = ProcessInfo.processInfo.operatingSystemVersion
        return "\(v.majorVersion).\(v.minorVersion)"
    }

    var hasRequiredPermissions: Bool {
        // Match v0.0.2: on macOS, System & App Protection Override / Accessibility (global)
        // is sufficient to create CGEventTap even if Input Monitoring lags behind.
        AXIsProcessTrusted()
    }

    func permissionsStatusDict() -> [String: Any] {
        [
            "accessibility": AXIsProcessTrusted(),
            "input_monitoring": CGPreflightListenEventAccess(),
            "screen_recording": CGPreflightScreenCaptureAccess(),
            "listener_active": listenerActive,
            "macos_version": macOSVersionString,
            "is_macos_27_or_later": isMacOS27OrLater,
            "app_path": Bundle.main.bundleURL.path,
        ]
    }

    func promptAccessibilityPermission() {
        let options = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
        _ = AXIsProcessTrustedWithOptions(options)
        // On macOS 27+, Accessibility is reserved for screen readers; third-party IMEs must be
        // added under Privacy & Security > System & App Protection Override.
        let urlStr = isMacOS27OrLater
            ? "x-apple.systempreferences:com.apple.preference.security"
            : "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
        if let url = URL(string: urlStr) {
            NSWorkspace.shared.open(url)
        }
    }

    func promptInputMonitoringPermission() {
        _ = CGRequestListenEventAccess()
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ListenEvent") {
            NSWorkspace.shared.open(url)
        }
    }

    func promptScreenRecordingPermission() {
        _ = CGRequestScreenCaptureAccess()
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
            NSWorkspace.shared.open(url)
        }
    }

    func revealAppInFinder() {
        NSWorkspace.shared.activateFileViewerSelecting([Bundle.main.bundleURL])
    }

    func setVietnameseEnabled(_ enabled: Bool, rememberForApp: Bool = true) {
        keyboard.setEnabled(enabled)
        var patch: [String: Any] = ["enabled": enabled]
        if rememberForApp, let memory = appMemory(remembering: enabled) {
            patch["app_lang_memory"] = memory
        }
        updateConfig(patch)
        notifyStateChanged()
    }

    func toggleVietnamese() {
        setVietnameseEnabled(!isEnabled, rememberForApp: true)
    }

    func setInputMethod(_ method: String) {
        updateConfig(["input_method": method])
        applyConfigToSession()
        notifyStateChanged()
    }

    @discardableResult
    func applyUiPatch(_ patch: [String: Any]) -> Bool {
        guard var next = config.patchedFromUi(patch) else {
            lastError = "Cấu hình không hợp lệ."
            notifyStateChanged()
            return false
        }
        lastError = nil
        if next.enabled != config.enabled, let memory = appMemory(remembering: next.enabled) {
            next = next.patched(["app_lang_memory": memory]) ?? next
        }
        replaceConfig(next)
        notifyStateChanged()
        return true
    }

    func resetDefaults() {
        lastError = nil
        replaceConfig(.defaults())
        notifyStateChanged()
    }

    func resetSession() {
        keyboard.reset()
    }

    func rescueLastWord() -> Bool {
        keyboard.rescueLastWord()
    }

    func toggleRawComposed() -> Bool {
        keyboard.toggleRawComposed()
    }

    // MARK: - Word overrides

    private func rememberOverride(_ json: String) {
        guard let learned = jsonObject(json),
              let raw = learned["raw"] as? String, let vn = learned["vn"] as? String
        else { return }
        var overrides = config.vn_word_overrides
        overrides[raw] = vn
        // The session already uses the new word; only the stored copy changes.
        updateConfig(["vn_word_overrides": overrides])
        notifyStateChanged()
    }

    func removeOverride(_ raw: String) {
        var overrides = config.vn_word_overrides
        guard overrides.removeValue(forKey: raw) != nil else { return }
        updateConfig(["vn_word_overrides": overrides])
        applyConfigToSession()
        notifyStateChanged()
    }

    func clearOverrides() {
        updateConfig(["vn_word_overrides": [String: String]()])
        applyConfigToSession()
        notifyStateChanged()
    }

    // MARK: - Habits & OTA actions

    /// Runs `change` on the learning store and saves it after a quiet moment.
    private func changeHabits(_ change: @escaping (OpaquePointer) -> Void) {
        habitsQueue.async { [weak self] in
            guard let self = self else { return }
            self.habits.withLock { if let handle = $0 { change(handle) } }
            guard self.pendingHabitsSave == nil else { return }
            let save = DispatchWorkItem { [weak self] in self?.saveHabits() }
            self.pendingHabitsSave = save
            self.habitsQueue.asyncAfter(deadline: .now() + 5, execute: save)
        }
    }

    /// Runs on `habitsQueue`.
    private func saveHabits() {
        guard let pending = pendingHabitsSave else { return }
        pending.cancel()
        pendingHabitsSave = nil
        habits.withLock { if let handle = $0 { _ = zgo_habits_save(handle) } }
    }

    private func editLearnedWords(_ change: @escaping (OpaquePointer) -> Void) {
        changeHabits(change)
        habitsQueue.async { [weak self] in
            self?.saveHabits()
            self?.notifyStateChanged()
        }
    }

    func addLearnedWord(_ rawWord: String) {
        let word = rawWord.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !word.isEmpty else { return }
        editLearnedWords { zgo_habits_add_word($0, word) }
    }

    func removeLearnedWord(_ rawWord: String) {
        let word = rawWord.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !word.isEmpty else { return }
        editLearnedWords { _ = zgo_habits_remove_word($0, word) }
    }

    func clearLearnedWords() {
        ghostOverlay.dismiss()
        editLearnedWords { zgo_habits_clear($0) }
    }

    func topLearnedWords(limit: UInt32 = 100) -> [String] {
        let json = habits.withLock { takeZgoString(zgo_habits_top_words_json($0, limit)) }
        guard let data = json?.data(using: .utf8) else { return [] }
        return (try? JSONDecoder().decode([String].self, from: data)) ?? []
    }

    func checkForUpdates() {
        updater.checkForUpdates(repo: config.ota_repo)
    }

    func installUpdate() {
        updater.installUpdate()
    }

    // MARK: - Grammar (Basic / Harper) & Search (zgo-search)

    func checkEnglishGrammarJSON(text: String, engine: String?) -> String {
        let mode = (engine?.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()).flatMap {
            $0.isEmpty ? nil : $0
        } ?? config.grammar_engine
        return text.withCString { textPtr in
            mode.withCString { modePtr in
                takeZgoString(zgo_check_english_grammar_json(textPtr, modePtr))
            }
        } ?? "{\"issues\":[],\"corrected_text\":\"\"}"
    }

    func copyTextSuppressed(_ text: String) {
        guard !text.isEmpty else { return }
        translateService.writeClipboardSuppressed(text)
    }

    func readClipboardText() -> String {
        NSPasteboard.general.string(forType: .string) ?? ""
    }

    func currentSearchStatusJSON() -> String {
        searchLock.lock()
        defer { searchLock.unlock() }
        guard let searchHandle = searchHandle else { return "{}" }
        return takeZgoString(zgo_search_status_json(searchHandle, searchIndexing)) ?? "{}"
    }

    /// Searches off the main thread and answers on it, skipping queries that a newer one replaced.
    func search(query: String, mode: String, category: String, completion: @escaping (String) -> Void) {
        latestSearch += 1
        let ticket = latestSearch
        searchQueue.async { [weak self] in
            guard let self = self, DispatchQueue.main.sync(execute: { ticket == self.latestSearch }) else { return }
            let result = self.searchQueryJSON(query: query, mode: mode, category: category)
            DispatchQueue.main.async {
                if ticket == self.latestSearch { completion(result) }
            }
        }
    }

    private func searchQueryJSON(query: String, mode: String, category: String, limit: Int = 80) -> String {
        let reqObj: [String: Any] = [
            "query": query,
            "mode": mode,
            "category": category,
            "limit": limit,
        ]
        guard let reqData = try? JSONSerialization.data(withJSONObject: reqObj),
              let reqStr = String(data: reqData, encoding: .utf8)
        else {
            return "{\"query\":\"\",\"total\":0,\"elapsed_ms\":0,\"hits\":[]}"
        }
        searchLock.lock()
        defer { searchLock.unlock() }
        guard let searchHandle = searchHandle else {
            return "{\"query\":\"\",\"total\":0,\"elapsed_ms\":0,\"hits\":[]}"
        }
        return reqStr.withCString { ptr in
            takeZgoString(zgo_search_query_json(searchHandle, ptr))
        } ?? "{\"query\":\"\",\"total\":0,\"elapsed_ms\":0,\"hits\":[]}"
    }

    func searchRecordOpen(path: String) {
        guard !path.isEmpty else { return }
        searchQueue.async { [weak self] in
            guard let self = self else { return }
            self.searchLock.lock()
            if let handle = self.searchHandle {
                path.withCString { zgo_search_record_open(handle, $0) }
            }
            self.searchLock.unlock()
        }
    }

    func searchUpdateConfig(patch: [String: Any]) -> (statusJSON: String, needReindex: Bool) {
        guard let patchData = try? JSONSerialization.data(withJSONObject: patch),
              let patchStr = String(data: patchData, encoding: .utf8)
        else {
            return (currentSearchStatusJSON(), false)
        }
        var outStatus = "{}"
        var needReindex = false
        var newHotkey: String?

        searchLock.lock()
        if let handle = searchHandle,
           let resStr = patchStr.withCString({ takeZgoString(zgo_search_update_config_json(handle, $0)) }),
           let resData = resStr.data(using: .utf8),
           let obj = (try? JSONSerialization.jsonObject(with: resData)) as? [String: Any]
        {
            needReindex = (obj["need_reindex"] as? Bool) ?? false
            newHotkey = obj["hotkey"] as? String
            if let stObj = obj["status"],
               let stData = try? JSONSerialization.data(withJSONObject: stObj),
               let stStr = String(data: stData, encoding: .utf8)
            {
                outStatus = stStr
            }
        }
        searchLock.unlock()

        if let hk = newHotkey, !hk.isEmpty {
            updateConfig(["search_hotkey": hk])
            notifyStateChanged()
        }
        return (outStatus, needReindex)
    }

    /// Restores the previous run's index so searching works before the first rescan finishes.
    private func loadCachedSearchIndex() {
        searchLock.lock()
        let settings = searchHandle.flatMap { takeZgoString(zgo_search_config_json($0)) }
        searchLock.unlock()
        guard let settings = settings, let cached = zgo_search_new_with_config(settings) else { return }
        defer { zgo_search_free(cached) }
        guard zgo_search_load_cache(cached) else { return }
        searchLock.lock()
        zgo_search_swap_table(searchHandle, cached)
        searchLock.unlock()
    }

    func rebuildSearchIndexAsync() {
        searchLock.lock()
        if searchIndexing {
            searchLock.unlock()
            return
        }
        guard let handle = searchHandle else {
            searchLock.unlock()
            return
        }
        searchIndexing = true
        let cfgJSON = takeZgoString(zgo_search_config_json(handle)) ?? "{}"
        let startedStatus = takeZgoString(zgo_search_status_json(handle, true)) ?? "{}"
        searchLock.unlock()

        onSearchStatus?(startedStatus)

        indexQueue.async { [weak self] in
            guard let self = self else { return }
            let tempHandle = cfgJSON.withCString { zgo_search_new_with_config($0) }
            if let temp = tempHandle {
                // The snapshot lets the scan skip files that did not change.
                _ = zgo_search_load_cache(temp)
                _ = takeZgoString(zgo_search_rebuild_json(temp))
                _ = zgo_search_save_cache(temp)
            }
            var finishedStatus = "{}"
            self.searchLock.lock()
            if let dst = self.searchHandle, let src = tempHandle {
                zgo_search_swap_table(dst, src)
            }
            self.searchIndexing = false
            if let dst = self.searchHandle {
                finishedStatus = takeZgoString(zgo_search_status_json(dst, false)) ?? "{}"
            }
            self.searchLock.unlock()
            if let temp = tempHandle {
                zgo_search_free(temp)
            }
            self.onSearchStatus?(finishedStatus)
        }
    }

    // MARK: - Preview & Clipboard Conversion

    func previewSequence(raw: String) -> String {
        let cfgJson = config.json
        let result = cfgJson.withCString { cfgPtr in
            raw.withCString { rawPtr in
                takeZgoString(zgo_preview_sequence(cfgPtr, rawPtr))
            }
        }
        return result ?? ""
    }

    func supportedCharsets() -> [String] {
        guard let json = takeZgoString(zgo_charsets_json()),
              let data = json.data(using: .utf8),
              let list = try? JSONDecoder().decode([String].self, from: data)
        else {
            return ["Unicode"]
        }
        return list
    }

    func convertText(
        _ text: String,
        from: String,
        to: String,
        caseMode: String = "keep",
        stripDiacritics: Bool = false
    ) -> String? {
        let fromName = normalizeCharsetName(from)
        let toName = normalizeCharsetName(to)
        let normalizedCase = caseMode.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let caseArg = normalizedCase.isEmpty ? "keep" : normalizedCase
        return text.withCString { textPtr in
            fromName.withCString { fromPtr in
                toName.withCString { toPtr in
                    caseArg.withCString { casePtr in
                        takeZgoString(zgo_convert_text(textPtr, fromPtr, toPtr, casePtr, stripDiacritics))
                    }
                }
            }
        }
    }

    func convertClipboard(
        from: String,
        to: String,
        caseMode: String = "keep",
        stripDiacritics: Bool = false
    ) -> (ok: Bool, message: String) {
        let pasteboard = NSPasteboard.general
        guard let input = pasteboard.string(forType: .string) else {
            return (false, "Clipboard hiện không có văn bản Unicode.")
        }
        if input.isEmpty {
            return (false, "Clipboard đang trống, hãy sao chép văn bản trước.")
        }
        let fromName = normalizeCharsetName(from)
        let toName = normalizeCharsetName(to)
        guard let converted = convertText(
            input,
            from: fromName,
            to: toName,
            caseMode: caseMode,
            stripDiacritics: stripDiacritics
        ) else {
            return (false, "Chuyển mã thất bại (\(fromName) → \(toName)).")
        }
        pasteboard.clearContents()
        let written = pasteboard.setString(converted, forType: .string)
        if !written {
            return (false, "Không thể ghi văn bản đã chuyển mã vào Clipboard.")
        }
        return (true, "Đã chuyển mã \(converted.count) ký tự (\(fromName) → \(toName)) vào Clipboard.")
    }

    func buildSnapshotJSON() -> String {
        let macros: [[String: Any]] = config.macros.map { entry in
            [
                "id": entry.id,
                "trigger": entry.trigger,
                "replacement": entry.replacement,
                "enabled": entry.enabled,
            ]
        }

        let snapshot: [String: Any] = [
            "vietnamese": isEnabled,
            "theme": config.theme,
            "ui_style": config.ui_style,
            "input_method": config.input_method,
            "modern_tone_placement": config.modern_tone,
            "free_tone": config.free_tone,
            "auto_restore_english": config.restore_non_vn,
            "fix_swapped_keys": config.fix_swapped_keys,
            "w_to_u_horn": config.w2u,
            "bracket_keys": config.brackets,
            "toggle_hotkey": config.toggle_hotkey,
            "compact_hotkey": config.compact_hotkey,
            "rescue_hotkey": config.rescue_hotkey,
            "convert_hotkey": config.convert_hotkey,
            "smart_case_hotkey": config.smart_case_hotkey,
            "short_finals": config.short_finals,
            "short_onsets": config.short_onsets,
            "teencode": config.teencode,
            "smart_switch": config.smart_switch,
            "launch_at_login": config.launch_at_login,
            "code_mode": config.code_mode,
            "code_terminal_apps": config.code_terminal_apps,
            "terminal_pace_ms": config.terminal_pace_ms,
            "ghost_enabled": config.ghost_enabled,
            "ghost_in_terminal": config.ghost_in_terminal,
            "ghost_show_background": config.ghost_show_background,
            "ghost_opacity": config.ghost_opacity,
            "private_mode": config.private_mode,
            "banking_strip_accents": config.banking_strip_accents,
            "process_remote_keys": config.process_remote_keys,
            "tray_click_toggle": config.tray_click_toggle,
            "smart_brackets_enabled": config.smart_brackets_enabled,
            "auto_space_punctuation": config.auto_space_punctuation,
            "capture_auto_copy": config.capture_auto_copy,
            "capture_region_hotkey": config.capture_region_hotkey,
            "capture_fullscreen_hotkey": config.capture_fullscreen_hotkey,
            "capture_record_hotkey": config.capture_record_hotkey,
            "clipboard_history_enabled": config.clipboard_history_enabled,
            "clipboard_hotkey": config.clipboard_hotkey,
            "clipboard_stack_hotkey": config.clipboard_stack_hotkey,
            "scanner_hotkey": config.scanner_hotkey,
            "auto_learn_enabled": config.auto_learn_enabled,
            "smart_enter_enabled": config.smart_enter_enabled,
            "accel_backspace_enabled": config.accel_backspace_enabled,
            "accel_backspace_speed": config.accel_backspace_speed,
            "ota_auto_check": config.ota_auto_check,
            "learned_words": topLearnedWords(limit: 100),
            "vn_word_overrides": config.vn_word_overrides,
            "english_autocorrect": config.english_autocorrect,
            "browser_apps": config.browser_apps,
            "grammar_engine": config.grammar_engine,
            "search_hotkey": config.search_hotkey,
            "ota": updater.snapshotDict(),
            "translate": translateService.snapshotDict(),
            "macros": macros,
            "excluded_apps": config.excluded_apps,
            "shift_left_apps": config.shift_left_apps,
            "status": [
                "engine": "zGo Core",
                "version": appVersion,
                "hook_active": listenerActive,
                "focused_app": focusedApp,
                "app_profile": activeProfileSlug,
                "config_path": ZgoConfig.configURL.path,
                "platform": "macos",
            ],
        ]

        let wrapper: [String: Any] = [
            "type": "snapshot",
            "data": snapshot,
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: wrapper),
              let str = String(data: data, encoding: .utf8)
        else {
            return "{}"
        }
        return str
    }

    // MARK: - Private helpers

    private func applyConfigToSession() {
        keyboard.applyConfig(config)
        refreshFieldPolicy()
    }

    /// Re-derives the policy of the focused field after a settings change.
    private func refreshFieldPolicy() {
        keyboard.applyField(hintsJSON: fieldHints.current, configJSON: config.json) { true }
    }

    private func updateFocusedAppClassification() {
        focusedAppExcluded = config.isExcludedApp(bundleId: focusedApp, name: focusedAppName)
        let profile = config.appProfile(bundleId: focusedApp, name: focusedAppName)
        activeProfileRaw = profile.raw
        activeProfileSlug = profile.slug
        keyboard.setProfile(profile.raw)
        publishConfig()
    }

    /// Hands the settings the other threads need over to them.
    func popClipboardStackAndPaste() {
        clipboardService.mutate(op: ["op": "stack_pop"]) { [weak self] respJSON in
            guard let self = self,
                  let obj = jsonObject(respJSON),
                  let entry = obj["entry"] as? [String: Any],
                  let text = entry["text"] as? String,
                  !text.isEmpty
            else { return }
            self.clipboardService.pasteTextToPreviousApp(text, previousApp: self.lastExternalApp)
        }
    }

    func pasteClipboardItem(id: String) {
        clipboardService.mutate(op: ["op": "get", "id": id]) { [weak self] respJSON in
            guard let self = self,
                  let obj = jsonObject(respJSON),
                  let entry = obj["entry"] as? [String: Any],
                  let text = entry["text"] as? String,
                  !text.isEmpty
            else { return }
            self.clipboardService.pasteTextToPreviousApp(text, previousApp: self.lastExternalApp)
        }
    }

    func pasteClipboardMerged(ids: [String], separator: String) {
        clipboardService.mutate(op: ["op": "merge", "ids": ids, "separator": separator]) { [weak self] respJSON in
            guard let self = self,
                  let obj = jsonObject(respJSON),
                  let text = obj["text"] as? String,
                  !text.isEmpty
            else { return }
            self.clipboardService.pasteTextToPreviousApp(text, previousApp: self.lastExternalApp)
        }
    }

    func rememberLastExternalApp(_ app: NSRunningApplication?) {
        if let app = app, app.processIdentifier != ProcessInfo.processInfo.processIdentifier {
            lastExternalApp = app
        }
    }

    private func publishConfig() {
        let macros = (try? JSONEncoder().encode(config.macros)).flatMap { String(data: $0, encoding: .utf8) }
        sharedConfig.withLock { $0 = (json: config.json, macros: macros ?? "[]") }
        keyboard.updateSettings {
            $0 = KeyboardTap.Settings(
                toggleHotkey: config.toggle_hotkey,
                toggleHotkeyCustom: config.toggle_hotkey_custom,
                compactHotkey: config.compact_hotkey,
                searchHotkey: config.search_hotkey,
                rescueHotkey: config.rescue_hotkey,
                convertHotkey: config.convert_hotkey,
                smartCaseHotkey: config.smart_case_hotkey,
                captureRegionHotkey: config.capture_region_hotkey,
                captureFullscreenHotkey: config.capture_fullscreen_hotkey,
                captureRecordHotkey: config.capture_record_hotkey,
                clipboardHotkey: config.clipboard_hotkey,
                clipboardStackHotkey: config.clipboard_stack_hotkey,
                scannerHotkey: config.scanner_hotkey,
                translateHotkeys: translateService.hotkeys,
                accelBackspace: config.accel_backspace_enabled,
                terminalPaceMs: config.terminal_pace_ms,
                profile: activeProfileRaw,
                excluded: focusedAppExcluded
            )
        }
    }

    /// Applies `patch` to the stored configuration without touching the typing session.
    private func updateConfig(_ patch: [String: Any]) {
        guard let next = config.patched(patch) else {
            lastError = "Cấu hình không hợp lệ."
            return
        }
        config = next
        saveConfig()
    }

    private func replaceConfig(_ next: ZgoConfig) {
        config = next
        updateFocusedAppClassification()
        applyConfigToSession()
        ghostOverlay.applyAppearance(theme: next.theme, showBackground: next.ghost_show_background, opacity: next.ghost_opacity)
        selectionIcon.applyTheme(next.theme)
        saveConfig()
    }

    private func appMemory(remembering enabled: Bool) -> [String: Bool]? {
        guard config.smart_switch, !focusedApp.isEmpty, !focusedAppExcluded else { return nil }
        var memory = config.app_lang_memory
        memory[focusedApp] = enabled
        return memory
    }

    private func saveConfig() {
        let snapshot = config
        configQueue.async { [weak self] in
            guard !snapshot.save() else { return }
            DispatchQueue.main.async {
                self?.lastError = "Không thể lưu config.json."
                self?.notifyStateChanged()
            }
        }
    }

    private func notifyStateChanged() {
        DispatchQueue.main.async { [weak self] in
            self?.onStateChanged?()
        }
    }

    private func startWorkspaceObserver() {
        if workspaceObserver != nil { return }
        workspaceObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            guard let self = self else { return }
            self.selectionIcon.dismiss()
            self.refreshFocusedApp(applySmartSwitch: true)
            if !self.listenerActive && AXIsProcessTrusted() {
                self.installEventTap()
            }
            self.notifyStateChanged()
        }
    }

    private func refreshFocusedApp(applySmartSwitch: Bool) {
        let app = NSWorkspace.shared.frontmostApplication
        let bundleId = app?.bundleIdentifier ?? ""
        let appName = app?.localizedName ?? ""

        // Do not overwrite last external app memory when user clicks into zGo's own windows.
        if !bundleId.isEmpty && bundleId == Bundle.main.bundleIdentifier {
            focusProbe.stop()
            resetSession()
            return
        }

        let changed = (bundleId != focusedApp || appName != focusedAppName)
        focusedApp = bundleId
        focusedAppName = appName
        updateFocusedAppClassification()

        if changed {
            resetSession()
        }
        if applySmartSwitch && config.smart_switch && !bundleId.isEmpty && !focusedAppExcluded,
           let remembered = config.app_lang_memory[bundleId], remembered != isEnabled
        {
            keyboard.setEnabled(remembered)
            // Only this session follows the application; the file changes when the user toggles.
            config = config.patched(["enabled": remembered]) ?? config
        }

        if let pid = app?.processIdentifier, !focusedAppExcluded {
            focusProbe.watch(
                pid: pid,
                appId: bundleId.isEmpty ? appName : bundleId,
                wantsLocation: activeProfileRaw != ZGO_PROFILE_CODE_TERMINAL.rawValue,
                isBrowser: activeProfileRaw == ZGO_PROFILE_BROWSER_OMNIBOX.rawValue
            )
            ghostOverlay.follow(pid: pid)
        } else {
            focusProbe.stop()
        }
    }

    private func callCycleSmartCase(text: String, prevMode: String?) -> (String, String)? {
        let json: String?
        if let prevMode = prevMode, !prevMode.isEmpty {
            json = takeZgoString(zgo_cycle_smart_case(text, prevMode))
        } else {
            json = takeZgoString(zgo_cycle_smart_case(text, nil))
        }
        guard let obj = jsonObject(json),
              let converted = obj["text"] as? String,
              let mode = obj["mode"] as? String
        else {
            return nil
        }
        return (converted, mode)
    }

    private func postSyntheticKey(_ keyCode: CGKeyCode, flags: CGEventFlags, text: [UniChar] = []) {
        let source = CGEventSource(stateID: .privateState)
        for down in [true, false] {
            guard let ev = CGEvent(keyboardEventSource: source, virtualKey: keyCode, keyDown: down) else { continue }
            ev.flags = flags
            ev.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
            ev.setIntegerValueField(.keyboardEventAutorepeat, value: 0)
            if !text.isEmpty {
                ev.keyboardSetUnicodeString(stringLength: text.count, unicodeString: text)
            }
            ev.post(tap: .cghidEventTap)
        }
    }

    private func postTextByChar(_ text: String) {
        for scalar in text.unicodeScalars {
            let units = Array(String(scalar).utf16)
            postSyntheticKey(0x0A, flags: [], text: units)
        }
    }

    private func minimalCharDiff(old: String, new: String) -> (backspaces: Int, insertText: String) {
        let oldChars = Array(old)
        let newChars = Array(new)
        var common = 0
        let limit = min(oldChars.count, newChars.count)
        while common < limit && oldChars[common] == newChars[common] {
            common += 1
        }
        return (oldChars.count - common, String(newChars[common...]))
    }

    private func replaceTypingSmooth(old: String, new: String) {
        let (bs, insertText) = minimalCharDiff(old: old, new: new)
        guard bs > 0 || !insertText.isEmpty else { return }
        for _ in 0..<bs { postSyntheticKey(0x33, flags: []) }
        if !insertText.isEmpty {
            usleep(10_000)
            postTextByChar(insertText)
        }
    }

    private func bumpClipboardRestoreGen() -> Int {
        smartCaseLock.lock()
        defer { smartCaseLock.unlock() }
        clipboardRestoreGen += 1
        return clipboardRestoreGen
    }

    private func restoreClipboardIfUnchanged(orig: String?, expectedCount: Int) {
        guard let orig = orig else { return }
        let myGen = bumpClipboardRestoreGen()
        // Wait long enough for heavy apps (Excel, Sheets, browsers) to finish reading Cmd+V.
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in
            guard let self = self else { return }
            self.smartCaseLock.lock()
            let currentGen = self.clipboardRestoreGen
            self.smartCaseLock.unlock()
            guard currentGen == myGen, NSPasteboard.general.changeCount == expectedCount else { return }
            self.translateService.writeClipboardSuppressed(orig)
        }
    }

    /// Cycles smart letter case (`upper -> lower -> title -> upper`) on the active selection or
    /// typing-time word/sentence target. Keeps selection highlighted for continuous `Shift+A` cycling.
    func cycleSelectedTextCase(typingTarget: (text: String, trailingWs: String, backspaces: Int)?, isRepeat: Bool) {
        let hotkey = config.smart_case_hotkey
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard let self = self else { return }

            // Path 0: Instant silent repeat cycle inside an active burst (no highlight sweep).
            let cached: (original: String, current: String, trailingWs: String, mode: String, origClip: String?, hadSelection: Bool, canSmoothRepeat: Bool, axOrigin: Int?, time: Date)? = {
                guard isRepeat else { return nil }
                self.smartCaseLock.lock()
                defer { self.smartCaseLock.unlock() }
                if let last = self.lastCaseCycle, Date().timeIntervalSince(last.time) < 12.0 {
                    return last
                }
                return nil
            }()
            if let cached = cached,
               (!cached.hadSelection || cached.canSmoothRepeat || cached.axOrigin != nil),
               typingTarget == nil || (!cached.hadSelection && cached.current + cached.trailingWs == typingTarget!.text + typingTarget!.trailingWs),
               let (nextText, nextMode) = self.callCycleSmartCase(text: cached.current, prevMode: cached.mode)
            {
                let fullNext = nextText + cached.trailingWs
                let oldFull = cached.current + cached.trailingWs
                let oldFullLen = oldFull.count
                let nextSmooth = !nextText.contains("\n") && !nextText.contains("\r") && nextText.count <= 120
                var nextAxOrigin: Int?
                if cached.hadSelection {
                    if let axOrigin = cached.axOrigin {
                        // Silent atomic AX replacement at recorded range, leaving caret at end.
                        let sysWide = AXUIElementCreateSystemWide()
                        AXUIElementSetMessagingTimeout(sysWide, 0.08)
                        var focusedRef: CFTypeRef?
                        if AXUIElementCopyAttributeValue(sysWide, kAXFocusedUIElementAttribute as CFString, &focusedRef) == .success,
                           let focused = focusedRef,
                           CFGetTypeID(focused) == AXUIElementGetTypeID()
                        {
                            let el = focused as! AXUIElement
                            AXUIElementSetMessagingTimeout(el, 0.08)
                            var settable = DarwinBoolean(false)
                            var targetRange = CFRange(location: axOrigin, length: cached.current.utf16.count)
                            if AXUIElementIsAttributeSettable(el, kAXSelectedTextAttribute as CFString, &settable) == .success,
                               settable.boolValue,
                               let rangeVal = AXValueCreate(.cfRange, &targetRange),
                               AXUIElementSetAttributeValue(el, kAXSelectedTextRangeAttribute as CFString, rangeVal) == .success,
                               AXUIElementSetAttributeValue(el, kAXSelectedTextAttribute as CFString, nextText as CFTypeRef) == .success
                            {
                                var caretRange = CFRange(location: axOrigin + nextText.utf16.count, length: 0)
                                if let caretVal = AXValueCreate(.cfRange, &caretRange) {
                                    AXUIElementSetAttributeValue(el, kAXSelectedTextRangeAttribute as CFString, caretVal)
                                }
                                nextAxOrigin = axOrigin
                                self.smartCaseLock.lock()
                                self.lastCaseCycle = (original: cached.original, current: nextText, trailingWs: "", mode: nextMode, origClip: cached.origClip, hadSelection: true, canSmoothRepeat: nextSmooth, axOrigin: nextAxOrigin, time: Date())
                                self.smartCaseLock.unlock()
                                return
                            }
                        }
                    }

                    if cached.canSmoothRepeat {
                        self.replaceTypingSmooth(old: cached.current, new: nextText)
                    } else {
                        let pasteboard = NSPasteboard.general
                        DispatchQueue.main.sync {
                            self.translateService.ignoreClipboardUntil = Date().addingTimeInterval(1.8)
                        }
                        _ = self.bumpClipboardRestoreGen()
                        for _ in 0..<oldFullLen { self.postSyntheticKey(0x33, flags: []) }
                        usleep(14_000)
                        pasteboard.clearContents()
                        pasteboard.setString(fullNext, forType: .string)
                        let pasteCount = pasteboard.changeCount
                        self.postSyntheticKey(0x09, flags: .maskCommand) // Cmd+V
                        usleep(105_000)
                        self.restoreClipboardIfUnchanged(orig: cached.origClip, expectedCount: pasteCount)
                    }
                } else {
                    if fullNext.count <= 120 && !fullNext.contains("\n") && !fullNext.contains("\r") {
                        self.replaceTypingSmooth(old: oldFull, new: fullNext)
                    } else {
                        for _ in 0..<oldFullLen { self.postSyntheticKey(0x33, flags: []) }
                        usleep(14_000)
                        let pasteboard = NSPasteboard.general
                        DispatchQueue.main.sync {
                            self.translateService.ignoreClipboardUntil = Date().addingTimeInterval(1.8)
                        }
                        _ = self.bumpClipboardRestoreGen()
                        pasteboard.clearContents()
                        pasteboard.setString(fullNext, forType: .string)
                        let pasteCount = pasteboard.changeCount
                        self.postSyntheticKey(0x09, flags: .maskCommand)
                        usleep(105_000)
                        self.restoreClipboardIfUnchanged(orig: cached.origClip, expectedCount: pasteCount)
                    }
                    self.keyboard.replaceLineSuffix(backspaces: oldFullLen, text: fullNext)
                }
                self.smartCaseLock.lock()
                self.lastCaseCycle = (original: cached.original, current: nextText, trailingWs: cached.trailingWs, mode: nextMode, origClip: cached.origClip, hadSelection: cached.hadSelection, canSmoothRepeat: nextSmooth, axOrigin: nextAxOrigin, time: Date())
                self.smartCaseLock.unlock()
                return
            }

            // Path 1: First press of typing-time word/sentence mode.
            if let target = typingTarget {
                guard let (nextText, nextMode) = self.callCycleSmartCase(text: target.text, prevMode: nil) else {
                    return
                }
                let fullNext = nextText + target.trailingWs
                var origClip: String?
                if fullNext.count <= 120 && !fullNext.contains("\n") {
                    self.replaceTypingSmooth(old: target.text + target.trailingWs, new: fullNext)
                } else {
                    for _ in 0..<target.backspaces { self.postSyntheticKey(0x33, flags: []) }
                    usleep(14_000)
                    let pasteboard = NSPasteboard.general
                    origClip = pasteboard.string(forType: .string)
                    DispatchQueue.main.sync {
                        self.translateService.ignoreClipboardUntil = Date().addingTimeInterval(1.8)
                    }
                    _ = self.bumpClipboardRestoreGen()
                    pasteboard.clearContents()
                    pasteboard.setString(fullNext, forType: .string)
                    let pasteCount = pasteboard.changeCount
                    self.postSyntheticKey(0x09, flags: .maskCommand)
                    usleep(105_000)
                    self.restoreClipboardIfUnchanged(orig: origClip, expectedCount: pasteCount)
                }
                self.keyboard.replaceLineSuffix(backspaces: target.backspaces, text: fullNext)
                self.smartCaseLock.lock()
                self.lastCaseCycle = (original: target.text, current: nextText, trailingWs: target.trailingWs, mode: nextMode, origClip: origClip, hadSelection: false, canSmoothRepeat: false, axOrigin: nil, time: Date())
                self.smartCaseLock.unlock()
                return
            }

            // Path 2: Native AX silent read/write (collapse selection cleanly to end).
            let sysWide = AXUIElementCreateSystemWide()
            AXUIElementSetMessagingTimeout(sysWide, 0.1)
            var focusedRef: CFTypeRef?
            if AXUIElementCopyAttributeValue(sysWide, kAXFocusedUIElementAttribute as CFString, &focusedRef) == .success,
               let focused = focusedRef,
               CFGetTypeID(focused) == AXUIElementGetTypeID()
            {
                let el = focused as! AXUIElement
                AXUIElementSetMessagingTimeout(el, 0.1)
                var settable = DarwinBoolean(false)
                var textRef: CFTypeRef?
                var rangeRef: CFTypeRef?
                if AXUIElementIsAttributeSettable(el, kAXSelectedTextAttribute as CFString, &settable) == .success,
                   settable.boolValue,
                   AXUIElementCopyAttributeValue(el, kAXSelectedTextAttribute as CFString, &textRef) == .success,
                   let selected = textRef as? String,
                   !selected.isEmpty,
                   AXUIElementCopyAttributeValue(el, kAXSelectedTextRangeAttribute as CFString, &rangeRef) == .success,
                   let rv = rangeRef,
                   CFGetTypeID(rv) == AXValueGetTypeID()
                {
                    var origRange = CFRange(location: 0, length: 0)
                    if AXValueGetValue(rv as! AXValue, .cfRange, &origRange),
                       let (nextText, nextMode) = self.callCycleSmartCase(text: selected, prevMode: nil),
                       AXUIElementSetAttributeValue(el, kAXSelectedTextAttribute as CFString, nextText as CFTypeRef) == .success
                    {
                        var caretRange = CFRange(location: origRange.location + nextText.utf16.count, length: 0)
                        if let caretVal = AXValueCreate(.cfRange, &caretRange) {
                            AXUIElementSetAttributeValue(el, kAXSelectedTextRangeAttribute as CFString, caretVal)
                        }
                        let canSmooth = !nextText.contains("\n") && !nextText.contains("\r") && nextText.count <= 120
                        self.smartCaseLock.lock()
                        self.lastCaseCycle = (original: selected, current: nextText, trailingWs: "", mode: nextMode, origClip: nil, hadSelection: true, canSmoothRepeat: canSmooth, axOrigin: origRange.location, time: Date())
                        self.smartCaseLock.unlock()
                        return
                    }
                }
            }

            // Path 3: Universal Cmd+C / Cmd+V silent fallback (zero highlight sweep).
            let pasteboard = NSPasteboard.general
            let previousClip = pasteboard.string(forType: .string)
            let beforeCount = pasteboard.changeCount
            DispatchQueue.main.sync {
                self.translateService.ignoreClipboardUntil = Date().addingTimeInterval(1.5)
            }
            self.postSyntheticKey(0x08, flags: .maskCommand) // Cmd+C

            let copyDeadline = Date().addingTimeInterval(0.30)
            while pasteboard.changeCount == beforeCount && Date() < copyDeadline {
                usleep(12_000)
            }

            let copiedCount = pasteboard.changeCount
            let selected = (copiedCount != beforeCount) ? (pasteboard.string(forType: .string) ?? "") : ""
            if !selected.isEmpty {
                guard let (nextText, nextMode) = self.callCycleSmartCase(text: selected, prevMode: nil) else {
                    return
                }
                _ = self.bumpClipboardRestoreGen()
                pasteboard.clearContents()
                pasteboard.setString(nextText, forType: .string)
                let pasteCount = pasteboard.changeCount
                self.postSyntheticKey(0x09, flags: .maskCommand) // Cmd+V
                usleep(105_000)
                let canSmooth = !nextText.contains("\n") && !nextText.contains("\r") && nextText.count <= 120
                self.restoreClipboardIfUnchanged(orig: previousClip, expectedCount: pasteCount)
                self.smartCaseLock.lock()
                self.lastCaseCycle = (original: selected, current: nextText, trailingWs: "", mode: nextMode, origClip: previousClip, hadSelection: true, canSmoothRepeat: canSmooth, axOrigin: nil, time: Date())
                self.smartCaseLock.unlock()
                return
            }

            if hotkey == "shift_a" {
                self.postSyntheticKey(0x0A, flags: [], text: Array("A".utf16))
            }
        }
    }

    private func installEventTap() {
        guard !keyboard.isInstalled else { return }

        if !AXIsProcessTrusted() {
            listenerActive = false
            lastError = isMacOS27OrLater
                ? "Chưa cấp quyền Điều khiển hệ thống. Mở System Settings > Privacy & Security > System & App Protection Override để thêm zGo."
                : "Chưa cấp quyền Trợ năng (Accessibility). Mở System Settings > Privacy & Security > Accessibility để bật zGo."
            return
        }
        listenerActive = keyboard.install()
        lastError = listenerActive
            ? nil
            : "Không tạo được bộ bắt phím. Kiểm tra quyền Trợ năng (Accessibility)."
    }

    private func removeEventTap() {
        keyboard.uninstall()
        listenerActive = false
    }
}
