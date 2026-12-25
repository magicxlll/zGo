import AppKit
import ApplicationServices
import Carbon
import CoreGraphics
import Foundation
import ZGoFFI

/// Marker attached to synthetic CGEvents emitted by zGo so the event tap passes them through.
let kZGoEventMarker: Int64 = 0x5A47_4F32

/// Maximum UTF-16 code units sent per synthetic keyboard event (avoids Chromium/AppKit truncation).
private let kMaxUTF16Chunk = 20

private let kKeyCodeBackspace: CGKeyCode = 0x33
private let kKeyCodeReturn: CGKeyCode = 0x24
private let kKeyCodeKeypadEnter: CGKeyCode = 0x4C
private let kKeyCodeSpace: CGKeyCode = 0x31
private let kKeyCodeTab: CGKeyCode = 0x30
private let kKeyCodeEscape: CGKeyCode = 0x35
private let kKeyCodeR: CGKeyCode = 0x0F
private let kKeyCodeZ: CGKeyCode = 0x06
private let kKeyCodeD: CGKeyCode = 0x02
private let kKeyCodeF: CGKeyCode = 0x03
private let kKeyCodeO: CGKeyCode = 0x1F

private let kNavigationKeyCodes: Set<CGKeyCode> = [
    0x7B, // Left arrow
    0x7C, // Right arrow
    0x7D, // Down arrow
    0x7E, // Up arrow
    0x73, // Home
    0x77, // End
    0x74, // Page Up
    0x79, // Page Down
    0x75, // Forward Delete
]

private let kFunctionKeyCodes: Set<CGKeyCode> = [
    0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64,
    0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A,
    0x40, 0x4F, 0x50, 0x5A,
]

struct ZgoMacroEntry: Codable, Equatable {
    var id: String
    var trigger: String
    var replacement: String
    var enabled: Bool

    init(id: String = "", trigger: String = "", replacement: String = "", enabled: Bool = true) {
        self.id = id
        self.trigger = trigger
        self.replacement = replacement
        self.enabled = enabled
    }

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.id = try c.decodeIfPresent(String.self, forKey: .id) ?? ""
        self.trigger = try c.decodeIfPresent(String.self, forKey: .trigger) ?? ""
        self.replacement = try c.decodeIfPresent(String.self, forKey: .replacement) ?? ""
        self.enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
    }
}

/// Mirrors `zgo_core::config::AppConfig` so `config.json` stays compatible with zGo Core.
struct ZgoConfig: Codable, Equatable {
    static let defaultOtaRepo = "magicxlll/zGo"

    static let defaultExcludedApps = [
        "mstsc.exe",
        "rustdesk.exe",
        "anydesk.exe",
        "teamviewer.exe",
        "parsec.exe",
        "valorant-win64-shipping.exe",
        "cs2.exe",
        "dota2.exe",
    ]

    static let defaultShiftLeftApps = [
        "chrome.exe",
        "msedge.exe",
        "brave.exe",
        "firefox.exe",
        "coccoc.exe",
        "browser.exe",
        "arc.exe",
    ]

    static let defaultCodeTerminalApps = [
        "windowsterminal.exe",
        "wt.exe",
        "powershell.exe",
        "pwsh.exe",
        "cmd.exe",
        "alacritty.exe",
        "wezterm-gui.exe",
        "mintty.exe",
        "code.exe",
        "cursor.exe",
        "windsurf.exe",
        "idea64.exe",
        "rustrover64.exe",
        "clion64.exe",
        "pycharm64.exe",
        "webstorm64.exe",
        "zed.exe",
        "zdr.exe",
        "com.apple.terminal",
        "com.googlecode.iterm2",
        "dev.warp.warp-stable",
        "com.microsoft.vscode",
        "com.todesktop.230313mzl4w4u92",
        "dev.zed.zed",
    ]

    var enabled: Bool = true
    var input_method: String = "telex"
    var modern_tone: Bool = true
    var restore_non_vn: Bool = true
    var w2u: Bool = true
    var brackets: Bool = false
    var short_finals: Bool = false
    var short_onsets: Bool = false
    var teencode: Bool = false
    var smart_switch: Bool = true
    var launch_at_login: Bool = false
    var toggle_hotkey: String = "ctrl_shift"
    var theme: String = "system"
    var macros: [ZgoMacroEntry] = []
    var excluded_apps: [String] = defaultExcludedApps
    var shift_left_apps: [String] = defaultShiftLeftApps
    var app_lang_memory: [String: Bool] = [:]
    var code_mode: Bool = true
    var code_terminal_apps: [String] = defaultCodeTerminalApps
    var terminal_pace_ms: Int = 2
    var ghost_enabled: Bool = true
    var auto_learn_enabled: Bool = true
    var smart_enter_enabled: Bool = true
    var accel_backspace_enabled: Bool = true
    var accel_backspace_speed: Int = 3
    var ota_auto_check: Bool = true
    var ota_repo: String = defaultOtaRepo
    var grammar_engine: String = "basic"
    var search_hotkey: String = "alt_shift_space"

    init() {}

    init(from decoder: Decoder) throws {
        let c = try decoder.container(keyedBy: CodingKeys.self)
        self.enabled = try c.decodeIfPresent(Bool.self, forKey: .enabled) ?? true
        self.input_method = try c.decodeIfPresent(String.self, forKey: .input_method) ?? "telex"
        self.modern_tone = try c.decodeIfPresent(Bool.self, forKey: .modern_tone) ?? true
        self.restore_non_vn = try c.decodeIfPresent(Bool.self, forKey: .restore_non_vn) ?? true
        self.w2u = try c.decodeIfPresent(Bool.self, forKey: .w2u) ?? true
        self.brackets = try c.decodeIfPresent(Bool.self, forKey: .brackets) ?? false
        self.short_finals = try c.decodeIfPresent(Bool.self, forKey: .short_finals) ?? false
        self.short_onsets = try c.decodeIfPresent(Bool.self, forKey: .short_onsets) ?? false
        self.teencode = try c.decodeIfPresent(Bool.self, forKey: .teencode) ?? false
        self.smart_switch = try c.decodeIfPresent(Bool.self, forKey: .smart_switch) ?? true
        self.launch_at_login = try c.decodeIfPresent(Bool.self, forKey: .launch_at_login) ?? false
        self.toggle_hotkey = try c.decodeIfPresent(String.self, forKey: .toggle_hotkey) ?? "ctrl_shift"
        self.theme = try c.decodeIfPresent(String.self, forKey: .theme) ?? "system"
        self.macros = try c.decodeIfPresent([ZgoMacroEntry].self, forKey: .macros) ?? []
        self.excluded_apps = try c.decodeIfPresent([String].self, forKey: .excluded_apps) ?? Self.defaultExcludedApps
        self.shift_left_apps = try c.decodeIfPresent([String].self, forKey: .shift_left_apps) ?? Self.defaultShiftLeftApps
        self.app_lang_memory = try c.decodeIfPresent([String: Bool].self, forKey: .app_lang_memory) ?? [:]
        self.code_mode = try c.decodeIfPresent(Bool.self, forKey: .code_mode) ?? true
        self.code_terminal_apps = try c.decodeIfPresent([String].self, forKey: .code_terminal_apps) ?? Self.defaultCodeTerminalApps
        self.terminal_pace_ms = try c.decodeIfPresent(Int.self, forKey: .terminal_pace_ms) ?? 2
        self.ghost_enabled = try c.decodeIfPresent(Bool.self, forKey: .ghost_enabled) ?? true
        self.auto_learn_enabled = try c.decodeIfPresent(Bool.self, forKey: .auto_learn_enabled) ?? true
        self.smart_enter_enabled = try c.decodeIfPresent(Bool.self, forKey: .smart_enter_enabled) ?? true
        self.accel_backspace_enabled = try c.decodeIfPresent(Bool.self, forKey: .accel_backspace_enabled) ?? true
        self.accel_backspace_speed = try c.decodeIfPresent(Int.self, forKey: .accel_backspace_speed) ?? 3
        self.ota_auto_check = try c.decodeIfPresent(Bool.self, forKey: .ota_auto_check) ?? true
        self.ota_repo = try c.decodeIfPresent(String.self, forKey: .ota_repo) ?? Self.defaultOtaRepo
        self.grammar_engine = try c.decodeIfPresent(String.self, forKey: .grammar_engine) ?? "basic"
        self.search_hotkey = try c.decodeIfPresent(String.self, forKey: .search_hotkey) ?? "alt_shift_space"
        sanitize()
    }

    mutating func sanitize() {
        terminal_pace_ms = min(max(terminal_pace_ms, 0), 15)
        accel_backspace_speed = min(max(accel_backspace_speed, 1), 5)
        if ota_repo.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            ota_repo = Self.defaultOtaRepo
        }
        let ge = grammar_engine.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        grammar_engine = (ge == "harper") ? "harper" : "basic"
        let sh = search_hotkey.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        let allowedHotkeys: Set<String> = ["alt_shift_space", "ctrl_shift_f", "ctrl_alt_space", "alt_space", "none"]
        search_hotkey = allowedHotkeys.contains(sh) ? sh : "alt_shift_space"
    }

    static var configDirectoryURL: URL {
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Application Support", isDirectory: true)
        return appSupport.appendingPathComponent("zGo", isDirectory: true)
    }

    static var configURL: URL {
        configDirectoryURL.appendingPathComponent("config.json", isDirectory: false)
    }

    static func load() -> ZgoConfig {
        let url = configURL
        guard let data = try? Data(contentsOf: url) else {
            return ZgoConfig()
        }
        return (try? JSONDecoder().decode(ZgoConfig.self, from: data)) ?? ZgoConfig()
    }

    func save() throws {
        let dir = Self.configDirectoryURL
        try FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        let encoder = JSONEncoder()
        encoder.outputFormatting = [.prettyPrinted, .sortedKeys]
        let data = try encoder.encode(self)
        try data.write(to: Self.configURL, options: .atomic)
    }

    func toJSONString() -> String {
        let encoder = JSONEncoder()
        guard let data = try? encoder.encode(self),
              let str = String(data: data, encoding: .utf8)
        else {
            return "{}"
        }
        return str
    }

    private static func normalizeAppId(_ value: String) -> String {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = trimmed.split(whereSeparator: { $0 == "/" || $0 == "\\" })
        return (parts.last.map(String.init) ?? trimmed).lowercased()
    }

    private func listContains(_ list: [String], bundleId: String, name: String) -> Bool {
        let b = Self.normalizeAppId(bundleId)
        let n = Self.normalizeAppId(name)
        return list.contains { raw in
            let entry = Self.normalizeAppId(raw)
            return !entry.isEmpty && (entry == b || entry == n)
        }
    }

    func isExcludedApp(bundleId: String, name: String) -> Bool {
        listContains(excluded_apps, bundleId: bundleId, name: name)
    }

    func appProfile(bundleId: String, name: String) -> (raw: UInt32, slug: String) {
        if listContains(code_terminal_apps, bundleId: bundleId, name: name) {
            return (ZGO_PROFILE_CODE_TERMINAL.rawValue, "code_terminal")
        }
        if listContains(shift_left_apps, bundleId: bundleId, name: name) {
            return (ZGO_PROFILE_BROWSER_OMNIBOX.rawValue, "browser_omnibox")
        }
        return (ZGO_PROFILE_NORMAL.rawValue, "normal")
    }

    mutating func applyUiPatch(_ patch: [String: Any]) -> Bool {
        guard let currentData = try? JSONEncoder().encode(self),
              var base = (try? JSONSerialization.jsonObject(with: currentData)) as? [String: Any]
        else {
            return false
        }

        for (key, value) in patch {
            switch key {
            case "vietnamese":
                base["enabled"] = value
            case "modern_tone_placement":
                base["modern_tone"] = value
            case "auto_restore_english":
                base["restore_non_vn"] = value
            case "w_to_u_horn":
                base["w2u"] = value
            case "bracket_keys":
                base["brackets"] = value
            case "rescue_hotkey", "status", "ota", "learned_words":
                continue
            default:
                base[key] = value
            }
        }

        guard let mergedData = try? JSONSerialization.data(withJSONObject: base),
              var decoded = try? JSONDecoder().decode(ZgoConfig.self, from: mergedData)
        else {
            return false
        }

        decoded.sanitize()
        self = decoded
        return true
    }
}

enum ZgoAction {
    case passThrough
    case consume
    case replace(backspaces: Int, text: String)

    static func parse(json: String) -> ZgoAction {
        guard let data = json.data(using: .utf8),
              let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let kind = obj["kind"] as? String
        else {
            return .passThrough
        }
        switch kind {
        case "consume":
            return .consume
        case "replace":
            let bs = (obj["backspaces"] as? Int) ?? (obj["backspaces"] as? NSNumber)?.intValue ?? 0
            let text = (obj["text"] as? String) ?? ""
            return .replace(backspaces: max(0, bs), text: text)
        default:
            return .passThrough
        }
    }
}

private enum BackspaceAccelAction {
    case normal
    case deleteChars(count: Int)
    case deleteWordFallback

    static func parse(json: String) -> BackspaceAccelAction {
        guard let data = json.data(using: .utf8),
              let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let kind = obj["kind"] as? String
        else {
            return .normal
        }
        switch kind {
        case "delete_chars":
            let count = (obj["count"] as? Int) ?? (obj["count"] as? NSNumber)?.intValue ?? 0
            return count > 0 ? .deleteChars(count: count) : .normal
        case "delete_word_fallback":
            return .deleteWordFallback
        default:
            return .normal
        }
    }
}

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

/// Owns the `ZgoSession` and `ZgoHabits` FFI handles, config, CGEventTap listener, ghost overlay, and OTA updater.
final class RustBridge {
    private var session: OpaquePointer?
    private var habits: OpaquePointer?
    private var searchHandle: OpaquePointer?
    private let searchLock = NSLock()
    private let searchQueue = DispatchQueue(label: "dev.zgo.search", qos: .utility)
    private var searchIndexing: Bool = false
    private var eventTap: CFMachPort?
    private var runLoopSource: CFRunLoopSource?
    private var workspaceObserver: NSObjectProtocol?
    private var pendingHabitsSave: DispatchWorkItem?

    private let ghostOverlay = GhostOverlayController()
    private let updater: ZgoUpdater
    let translateService = TranslateService()

    private(set) var config: ZgoConfig
    private(set) var listenerActive: Bool = false
    private(set) var focusedApp: String = ""
    private(set) var focusedAppName: String = ""
    private(set) var focusedAppExcluded: Bool = false
    private(set) var activeProfileRaw: UInt32 = ZGO_PROFILE_NORMAL.rawValue
    private(set) var activeProfileSlug: String = "normal"
    private(set) var rescueHotkey: String = "ctrl_shift_r"
    private(set) var lastError: String?

    /// Tracks modifier chord taps (for Ctrl+Shift / Option+Shift toggle hotkeys).
    private var pendingToggleChord: Bool = false
    private var lastFlags: CGEventFlags = []

    var onStateChanged: (() -> Void)?
    var onTranslateResult: (([String: Any]) -> Void)?
    var onSearchStatus: ((String) -> Void)?
    var onOpenTranslate: (() -> Void)?
    var onOpenSearch: (() -> Void)?

    private var appVersion: String {
        (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String) ?? "0.0.1"
    }

    init() {
        self.config = ZgoConfig.load()
        let ver = (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String) ?? "0.0.1"
        self.updater = ZgoUpdater(currentVersion: ver)

        // Prevent Electron / hung apps from stalling the global CGEventTap.
        let systemWide = AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(systemWide, 0.1)

        let cfgJson = config.toJSONString()
        self.session = cfgJson.withCString { zgo_session_new($0) }
        if self.session == nil {
            self.session = zgo_session_new(nil)
        }
        if let session = self.session {
            zgo_session_set_enabled(session, config.enabled)
        }

        self.habits = zgo_habits_new(nil)
        self.searchHandle = zgo_search_new()
        self.ghostOverlay.applyTheme(config.theme)
        self.translateService.applyTheme(config.theme)

        self.updater.onStateChanged = { [weak self] in
            self?.notifyStateChanged()
        }
        self.translateService.onStateChanged = { [weak self] in
            self?.notifyStateChanged()
        }
        self.translateService.onTranslateResult = { [weak self] payload in
            self?.onTranslateResult?(payload)
        }
    }

    deinit {
        stop()
        pendingHabitsSave?.cancel()
        if let habits = habits {
            _ = zgo_habits_save(habits)
            zgo_habits_free(habits)
            self.habits = nil
        }
        searchLock.lock()
        if let searchHandle = searchHandle {
            zgo_search_free(searchHandle)
            self.searchHandle = nil
        }
        searchLock.unlock()
        if let session = session {
            zgo_session_free(session)
            self.session = nil
        }
    }

    var isEnabled: Bool {
        guard let session = session else { return config.enabled }
        return zgo_session_is_enabled(session)
    }

    func start() {
        refreshFocusedApp(applySmartSwitch: false)
        startWorkspaceObserver()
        installEventTap()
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
        ghostOverlay.hide()
        translateService.stop()
        removeEventTap()
        if let observer = workspaceObserver {
            NSWorkspace.shared.notificationCenter.removeObserver(observer)
            workspaceObserver = nil
        }
    }

    func refreshListener() {
        ghostOverlay.hide()
        removeEventTap()
        let systemWide = AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(systemWide, 0.1)
        installEventTap()
        notifyStateChanged()
    }

    func applyOverlayTheme(_ theme: String) {
        ghostOverlay.applyTheme(theme)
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
        AXIsProcessTrusted() && CGPreflightListenEventAccess()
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
        ghostOverlay.hide()
        if let session = session {
            zgo_session_set_enabled(session, enabled)
            zgo_session_reset(session)
        }
        config.enabled = enabled
        if rememberForApp && config.smart_switch && !focusedApp.isEmpty && !focusedAppExcluded {
            config.app_lang_memory[focusedApp] = enabled
        }
        saveConfig()
        notifyStateChanged()
    }

    func toggleVietnamese() {
        setVietnameseEnabled(!isEnabled, rememberForApp: true)
    }

    func setInputMethod(_ method: String) {
        ghostOverlay.hide()
        config.input_method = method
        applyConfigToSession()
        saveConfig()
        notifyStateChanged()
    }

    @discardableResult
    func applyUiPatch(_ patch: [String: Any]) -> Bool {
        if let rescue = patch["rescue_hotkey"] as? String, !rescue.isEmpty {
            rescueHotkey = rescue
        }
        let prevEnabled = config.enabled
        let ok = config.applyUiPatch(patch)
        guard ok else {
            lastError = "Cấu hình không hợp lệ."
            notifyStateChanged()
            return false
        }
        lastError = nil
        applyConfigToSession()
        if !config.ghost_enabled {
            ghostOverlay.hide()
        }
        ghostOverlay.applyTheme(config.theme)
        if config.enabled != prevEnabled, config.smart_switch, !focusedApp.isEmpty, !focusedAppExcluded {
            config.app_lang_memory[focusedApp] = config.enabled
        }
        updateFocusedAppClassification()
        saveConfig()
        notifyStateChanged()
        return true
    }

    func resetDefaults() {
        ghostOverlay.hide()
        config = ZgoConfig()
        rescueHotkey = "ctrl_shift_r"
        lastError = nil
        applyConfigToSession()
        ghostOverlay.applyTheme(config.theme)
        updateFocusedAppClassification()
        saveConfig()
        notifyStateChanged()
    }

    func resetSession() {
        ghostOverlay.hide()
        guard let session = session else { return }
        zgo_session_reset(session)
    }

    func rescueLastWord() -> Bool {
        ghostOverlay.hide()
        guard let session = session else { return false }
        let json = takeCString(zgo_session_rescue_last_word_json(session)) ?? ""
        let action = ZgoAction.parse(json: json)
        if case let .replace(backspaces, text) = action {
            emitReplacement(backspaces: backspaces, text: text)
            return true
        }
        return false
    }

    func toggleRawComposed() -> Bool {
        ghostOverlay.hide()
        guard let session = session else { return false }
        let json = takeCString(zgo_session_toggle_raw_json(session)) ?? ""
        let action = ZgoAction.parse(json: json)
        if case let .replace(backspaces, text) = action {
            emitReplacement(backspaces: backspaces, text: text)
            return true
        }
        return false
    }

    // MARK: - Habits & OTA actions

    func addLearnedWord(_ rawWord: String) {
        let word = rawWord.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !word.isEmpty, let habits = habits else { return }
        word.withCString { zgo_habits_add_word(habits, $0) }
        _ = zgo_habits_save(habits)
        notifyStateChanged()
    }

    func removeLearnedWord(_ rawWord: String) {
        let word = rawWord.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !word.isEmpty, let habits = habits else { return }
        _ = word.withCString { zgo_habits_remove_word(habits, $0) }
        _ = zgo_habits_save(habits)
        notifyStateChanged()
    }

    func clearLearnedWords() {
        ghostOverlay.hide()
        guard let habits = habits else { return }
        zgo_habits_clear(habits)
        _ = zgo_habits_save(habits)
        notifyStateChanged()
    }

    func topLearnedWords(limit: UInt32 = 100) -> [String] {
        guard let habits = habits,
              let json = takeCString(zgo_habits_top_words_json(habits, limit)),
              let data = json.data(using: .utf8),
              let words = try? JSONDecoder().decode([String].self, from: data)
        else {
            return []
        }
        return words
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
                takeCString(zgo_check_english_grammar_json(textPtr, modePtr))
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
        return takeCString(zgo_search_status_json(searchHandle, searchIndexing)) ?? "{}"
    }

    func searchQueryJSON(query: String, mode: String, category: String, limit: Int = 80) -> String {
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
            takeCString(zgo_search_query_json(searchHandle, ptr))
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
           let resStr = patchStr.withCString({ takeCString(zgo_search_update_config_json(handle, $0)) }),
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
            config.search_hotkey = hk
            saveConfig()
            notifyStateChanged()
        }
        return (outStatus, needReindex)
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
        let cfgJSON = takeCString(zgo_search_config_json(handle)) ?? "{}"
        let startedStatus = takeCString(zgo_search_status_json(handle, true)) ?? "{}"
        searchLock.unlock()

        onSearchStatus?(startedStatus)

        searchQueue.async { [weak self] in
            guard let self = self else { return }
            let tempHandle = cfgJSON.withCString { zgo_search_new_with_config($0) }
            if let temp = tempHandle {
                if let res = self.takeCString(zgo_search_rebuild_json(temp)) {
                    _ = res
                }
            }
            var finishedStatus = "{}"
            self.searchLock.lock()
            if let dst = self.searchHandle, let src = tempHandle {
                zgo_search_swap_table(dst, src)
            }
            self.searchIndexing = false
            if let dst = self.searchHandle {
                finishedStatus = self.takeCString(zgo_search_status_json(dst, false)) ?? "{}"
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
        let cfgJson = config.toJSONString()
        let result = cfgJson.withCString { cfgPtr in
            raw.withCString { rawPtr in
                takeCString(zgo_preview_sequence(cfgPtr, rawPtr))
            }
        }
        return result ?? ""
    }

    func supportedCharsets() -> [String] {
        guard let json = takeCString(zgo_charsets_json()),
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
                        takeCString(zgo_convert_text(textPtr, fromPtr, toPtr, casePtr, stripDiacritics))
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
            "input_method": config.input_method,
            "modern_tone_placement": config.modern_tone,
            "auto_restore_english": config.restore_non_vn,
            "w_to_u_horn": config.w2u,
            "bracket_keys": config.brackets,
            "toggle_hotkey": config.toggle_hotkey,
            "rescue_hotkey": rescueHotkey,
            "short_finals": config.short_finals,
            "short_onsets": config.short_onsets,
            "teencode": config.teencode,
            "smart_switch": config.smart_switch,
            "launch_at_login": config.launch_at_login,
            "code_mode": config.code_mode,
            "code_terminal_apps": config.code_terminal_apps,
            "terminal_pace_ms": config.terminal_pace_ms,
            "ghost_enabled": config.ghost_enabled,
            "auto_learn_enabled": config.auto_learn_enabled,
            "smart_enter_enabled": config.smart_enter_enabled,
            "accel_backspace_enabled": config.accel_backspace_enabled,
            "accel_backspace_speed": config.accel_backspace_speed,
            "ota_auto_check": config.ota_auto_check,
            "learned_words": topLearnedWords(limit: 100),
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

    private func nowMs() -> UInt64 {
        UInt64(max(0, Date().timeIntervalSince1970 * 1000.0))
    }

    private func applyConfigToSession() {
        guard let session = session else { return }
        let json = config.toJSONString()
        _ = json.withCString { zgo_session_apply_config(session, $0) }
        zgo_session_set_enabled(session, config.enabled)
        zgo_session_set_profile(session, activeProfileRaw)
    }

    private func updateFocusedAppClassification() {
        focusedAppExcluded = config.isExcludedApp(bundleId: focusedApp, name: focusedAppName)
        let profile = config.appProfile(bundleId: focusedApp, name: focusedAppName)
        activeProfileRaw = profile.raw
        activeProfileSlug = profile.slug
        if let session = session {
            zgo_session_set_profile(session, profile.raw)
        }
    }

    private func scheduleHabitsSave() {
        pendingHabitsSave?.cancel()
        let item = DispatchWorkItem { [weak self] in
            guard let self = self, let habits = self.habits else { return }
            _ = zgo_habits_save(habits)
        }
        pendingHabitsSave = item
        DispatchQueue.main.asyncAfter(deadline: .now() + 2.0, execute: item)
    }

    private func saveConfig() {
        do {
            try config.save()
        } catch {
            lastError = "Không thể lưu config.json: \(error.localizedDescription)"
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

    private func startWorkspaceObserver() {
        if workspaceObserver != nil { return }
        workspaceObserver = NSWorkspace.shared.notificationCenter.addObserver(
            forName: NSWorkspace.didActivateApplicationNotification,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            guard let self = self else { return }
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
        if applySmartSwitch && config.smart_switch && !bundleId.isEmpty && !focusedAppExcluded {
            if let remembered = config.app_lang_memory[bundleId] {
                if let session = session {
                    zgo_session_set_enabled(session, remembered)
                    zgo_session_reset(session)
                }
                config.enabled = remembered
            }
        }
    }

    private func installEventTap() {
        guard eventTap == nil else { return }

        if !AXIsProcessTrusted() {
            listenerActive = false
            lastError = isMacOS27OrLater
                ? "Chưa cấp quyền Điều khiển hệ thống. Mở System Settings > Privacy & Security > System & App Protection Override để thêm zGo."
                : "Chưa cấp quyền Trợ năng (Accessibility). Mở System Settings > Privacy & Security > Accessibility để bật zGo."
            return
        }
        guard CGPreflightListenEventAccess() else {
            listenerActive = false
            lastError = "Chưa cấp quyền Giám sát Bàn phím (Input Monitoring). Mở System Settings > Privacy & Security > Input Monitoring để bật zGo."
            return
        }

        let mask: CGEventMask =
            (1 << CGEventType.keyDown.rawValue) |
            (1 << CGEventType.flagsChanged.rawValue) |
            (1 << CGEventType.leftMouseDown.rawValue) |
            (1 << CGEventType.rightMouseDown.rawValue) |
            (1 << CGEventType.otherMouseDown.rawValue)

        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        let callback: CGEventTapCallBack = { _, type, event, userInfo in
            guard let userInfo = userInfo else {
                return Unmanaged.passUnretained(event)
            }
            let bridge = Unmanaged<RustBridge>.fromOpaque(userInfo).takeUnretainedValue()
            return bridge.handleEvent(type: type, event: event)
        }

        guard let tap = CGEvent.tapCreate(
            tap: .cgSessionEventTap,
            place: .headInsertEventTap,
            options: .defaultTap,
            eventsOfInterest: mask,
            callback: callback,
            userInfo: selfPtr
        ) else {
            listenerActive = false
            lastError = "Không tạo được bộ bắt phím. Kiểm tra quyền Trợ năng (Accessibility)."
            return
        }

        let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0)
        CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes)
        CGEvent.tapEnable(tap: tap, enable: true)

        eventTap = tap
        runLoopSource = source
        listenerActive = true
        lastError = nil
    }

    private func removeEventTap() {
        if let source = runLoopSource {
            CFRunLoopRemoveSource(CFRunLoopGetMain(), source, .commonModes)
            runLoopSource = nil
        }
        if let tap = eventTap {
            CGEvent.tapEnable(tap: tap, enable: false)
            CFMachPortInvalidate(tap)
            eventTap = nil
        }
        listenerActive = false
    }

    private func handleEvent(type: CGEventType, event: CGEvent) -> Unmanaged<CGEvent>? {
        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            if let tap = eventTap {
                CGEvent.tapEnable(tap: tap, enable: true)
            }
            resetSession()
            return Unmanaged.passUnretained(event)
        }

        // Immediately ignore synthetic events injected by zGo itself.
        if event.getIntegerValueField(.eventSourceUserData) == kZGoEventMarker {
            return Unmanaged.passUnretained(event)
        }

        if type == .leftMouseDown || type == .rightMouseDown || type == .otherMouseDown {
            pendingToggleChord = false
            ghostOverlay.hide()
            processBoundary()
            return Unmanaged.passUnretained(event)
        }

        if type == .flagsChanged {
            handleFlagsChanged(event.flags)
            return Unmanaged.passUnretained(event)
        }

        guard type == .keyDown else {
            return Unmanaged.passUnretained(event)
        }

        // Any regular keyDown cancels a pending modifier-only toggle chord.
        pendingToggleChord = false

        let keyCode = CGKeyCode(event.getIntegerValueField(.keyboardEventKeycode))
        let flags = event.flags

        if matchesToggleKeyDown(keyCode: keyCode, flags: flags) {
            toggleVietnamese()
            return nil
        }

        if matchesRescueHotkey(keyCode: keyCode, flags: flags) {
            _ = rescueLastWord()
            return nil
        }

        // Translation hotkeys: Cmd+Shift+D (selection) and Cmd+Shift+O (screen OCR).
        let mods = flags.intersection([.maskControl, .maskShift, .maskAlternate, .maskCommand])
        if mods == [.maskCommand, .maskShift] {
            if keyCode == kKeyCodeD {
                translateService.translateSelection()
                return nil
            }
            if keyCode == kKeyCodeO {
                translateService.captureOcrAndTranslate()
                return nil
            }
        }

        // Configurable instant search hotkey.
        if matchesSearchHotkey(keyCode: keyCode, mods: mods) {
            DispatchQueue.main.async { [weak self] in
                self?.onOpenSearch?()
            }
            return nil
        }

        // Let Cmd/Ctrl shortcuts pass through and reset the active typing word.
        if flags.contains(.maskCommand) || flags.contains(.maskControl) {
            ghostOverlay.hide()
            processBoundary()
            return Unmanaged.passUnretained(event)
        }

        if kNavigationKeyCodes.contains(keyCode) {
            ghostOverlay.hide()
            processBoundary()
            return Unmanaged.passUnretained(event)
        }

        if kFunctionKeyCodes.contains(keyCode) {
            resetSession()
            return Unmanaged.passUnretained(event)
        }

        if focusedAppExcluded {
            ghostOverlay.hide()
            return Unmanaged.passUnretained(event)
        }

        guard let session = session else {
            return Unmanaged.passUnretained(event)
        }

        // Tab accepts an active inline ghost suggestion when one is visible.
        if keyCode == kKeyCodeTab && ghostOverlay.isVisible {
            if let suggestionJSON = ghostOverlay.consumeActiveSuggestion() {
                let actionJSON = suggestionJSON.withCString { ptr in
                    takeCString(zgo_session_accept_ghost_json(session, ptr))
                } ?? ""
                let action = ZgoAction.parse(json: actionJSON)
                if case let .replace(backspaces, text) = action {
                    emitReplacement(backspaces: backspaces, text: text)
                }
                return nil
            }
        }

        // Backspace acceleration (char -> word -> clause -> sentence).
        if keyCode == kKeyCodeBackspace {
            let isRepeat = event.getIntegerValueField(.keyboardEventAutorepeat) != 0
            if config.accel_backspace_enabled && !flags.contains(.maskAlternate) && !flags.contains(.maskShift) {
                let accelJSON = takeCString(zgo_session_backspace_accel_json(session, nowMs(), isRepeat)) ?? ""
                switch BackspaceAccelAction.parse(json: accelJSON) {
                case let .deleteChars(count):
                    emitReplacement(backspaces: count, text: "")
                    for _ in 0..<count {
                        if let ptr = zgo_session_process_key_json(session, ZGO_KEY_BACKSPACE.rawValue, 0) {
                            zgo_string_free(ptr)
                        }
                    }
                    updateGhostPrediction()
                    return nil
                case .deleteWordFallback:
                    ghostOverlay.hide()
                    emitOptionBackspace()
                    processBoundary()
                    return nil
                case .normal:
                    break
                }
            }
        }

        // Smart Enter + auto-learn capture on Return/KeypadEnter.
        if keyCode == kKeyCodeReturn || keyCode == kKeyCodeKeypadEnter {
            ghostOverlay.hide()
            let plainEnter = !flags.contains(.maskShift) && !flags.contains(.maskAlternate)
            let smartAction: ZgoAction
            if plainEnter && config.smart_enter_enabled {
                let smartJSON = takeCString(zgo_session_smart_enter_json(session)) ?? ""
                smartAction = ZgoAction.parse(json: smartJSON)
            } else {
                smartAction = .passThrough
            }

            let actionJson = takeCString(zgo_session_process_key_json(session, ZGO_KEY_ENTER.rawValue, 0)) ?? ""
            let normalAction = ZgoAction.parse(json: actionJson)

            if config.auto_learn_enabled,
               let habits = habits,
               let completedLine = takeCString(zgo_session_take_completed_line(session)),
               !completedLine.isEmpty
            {
                let ts = nowMs()
                completedLine.withCString { zgo_habits_learn(habits, $0, ts) }
                scheduleHabitsSave()
            } else if let unused = takeCString(zgo_session_take_completed_line(session)) {
                _ = unused
            }

            if case let .replace(backspaces, text) = smartAction {
                emitReplacement(backspaces: backspaces, text: text)
                return nil
            }

            switch normalAction {
            case .passThrough:
                return Unmanaged.passUnretained(event)
            case .consume:
                return nil
            case let .replace(backspaces, text):
                emitReplacement(backspaces: backspaces, text: text)
                return nil
            }
        }

        let (kind, codepoint): (UInt32, UInt32)
        switch keyCode {
        case kKeyCodeBackspace:
            (kind, codepoint) = (ZGO_KEY_BACKSPACE.rawValue, 0)
        case kKeyCodeSpace:
            (kind, codepoint) = (ZGO_KEY_SPACE.rawValue, 0)
        case kKeyCodeTab:
            ghostOverlay.hide()
            (kind, codepoint) = (ZGO_KEY_TAB.rawValue, 0)
        case kKeyCodeEscape:
            ghostOverlay.hide()
            (kind, codepoint) = (ZGO_KEY_ESCAPE.rawValue, 0)
        default:
            guard let scalar = extractSingleUnicodeScalar(from: event) else {
                ghostOverlay.hide()
                processBoundary()
                return Unmanaged.passUnretained(event)
            }
            (kind, codepoint) = (ZGO_KEY_CHAR.rawValue, scalar.value)
        }

        let actionJson = takeCString(zgo_session_process_key_json(session, kind, codepoint)) ?? ""
        let action = ZgoAction.parse(json: actionJson)

        let result: Unmanaged<CGEvent>?
        switch action {
        case .passThrough:
            result = Unmanaged.passUnretained(event)
        case .consume:
            result = nil
        case let .replace(backspaces, text):
            emitReplacement(backspaces: backspaces, text: text)
            result = nil
        }

        if kind == ZGO_KEY_ESCAPE.rawValue || kind == ZGO_KEY_TAB.rawValue {
            ghostOverlay.hide()
        } else {
            updateGhostPrediction()
        }

        return result
    }

    private func updateGhostPrediction() {
        guard config.ghost_enabled,
              !focusedAppExcluded,
              let session = session,
              let habits = habits,
              let line = takeCString(zgo_session_current_line(session)),
              !line.isEmpty
        else {
            ghostOverlay.hide()
            return
        }

        let ts = nowMs()
        let predJSON = line.withCString { linePtr in
            takeCString(zgo_habits_predict_json(habits, linePtr, ts))
        }

        guard let json = predJSON,
              let data = json.data(using: .utf8),
              let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let suffix = obj["suffix"] as? String,
              !suffix.isEmpty
        else {
            ghostOverlay.hide()
            return
        }

        ghostOverlay.show(suffix: suffix, suggestionJSON: json, theme: config.theme)
    }

    private func handleFlagsChanged(_ flags: CGEventFlags) {
        let relevant: CGEventFlags = [.maskControl, .maskShift, .maskAlternate, .maskCommand]
        let current = flags.intersection(relevant)
        let prev = lastFlags.intersection(relevant)
        lastFlags = current

        let targetChord: CGEventFlags?
        switch config.toggle_hotkey {
        case "ctrl_shift":
            targetChord = [.maskControl, .maskShift]
        case "alt_shift":
            targetChord = [.maskAlternate, .maskShift]
        default:
            targetChord = nil
        }

        guard let chord = targetChord else {
            pendingToggleChord = false
            return
        }

        if current == chord {
            pendingToggleChord = true
        } else if pendingToggleChord && current.isStrictSubset(of: chord) && prev == chord {
            pendingToggleChord = false
            toggleVietnamese()
        } else if !current.isSubset(of: chord) {
            pendingToggleChord = false
        }
    }

    private func matchesToggleKeyDown(keyCode: CGKeyCode, flags: CGEventFlags) -> Bool {
        guard config.toggle_hotkey == "alt_z" else { return false }
        let mods = flags.intersection([.maskControl, .maskShift, .maskAlternate, .maskCommand])
        return keyCode == kKeyCodeZ && mods == .maskAlternate
    }

    private func matchesRescueHotkey(keyCode: CGKeyCode, flags: CGEventFlags) -> Bool {
        let mods = flags.intersection([.maskControl, .maskShift, .maskAlternate, .maskCommand])
        switch rescueHotkey {
        case "ctrl_alt_z":
            return keyCode == kKeyCodeZ && mods == [.maskControl, .maskAlternate]
        case "shift_esc":
            return keyCode == kKeyCodeEscape && mods == .maskShift
        default: // "ctrl_shift_r"
            return keyCode == kKeyCodeR && mods == [.maskControl, .maskShift]
        }
    }

    private func matchesSearchHotkey(keyCode: CGKeyCode, mods: CGEventFlags) -> Bool {
        switch config.search_hotkey {
        case "alt_shift_space":
            return mods == [.maskAlternate, .maskShift] && keyCode == kKeyCodeSpace
        case "ctrl_shift_f":
            return mods == [.maskControl, .maskShift] && keyCode == kKeyCodeF
        case "ctrl_alt_space":
            return mods == [.maskControl, .maskAlternate] && keyCode == kKeyCodeSpace
        case "alt_space":
            return mods == [.maskAlternate] && keyCode == kKeyCodeSpace
        default:
            return false
        }
    }

    private func processBoundary() {
        guard let session = session else { return }
        if let ptr = zgo_session_process_key_json(session, ZGO_KEY_BOUNDARY.rawValue, 0) {
            zgo_string_free(ptr)
        }
    }

    private func extractSingleUnicodeScalar(from event: CGEvent) -> UnicodeScalar? {
        var chars = [UniChar](repeating: 0, count: 4)
        var actualLength: Int = 0
        event.keyboardGetUnicodeString(
            maxStringLength: chars.count,
            actualStringLength: &actualLength,
            unicodeString: &chars
        )
        guard actualLength > 0 else { return nil }
        let str = String(utf16CodeUnits: chars, count: actualLength)
        guard str.unicodeScalars.count == 1 else { return nil }
        return str.unicodeScalars.first
    }

    private func emitOptionBackspace() {
        let source = CGEventSource(stateID: .hidSystemState)
        if let down = CGEvent(keyboardEventSource: source, virtualKey: kKeyCodeBackspace, keyDown: true) {
            down.flags = .maskAlternate
            down.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
            down.post(tap: .cghidEventTap)
        }
        if let up = CGEvent(keyboardEventSource: source, virtualKey: kKeyCodeBackspace, keyDown: false) {
            up.flags = .maskAlternate
            up.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
            up.post(tap: .cghidEventTap)
        }
    }

    private func emitReplacement(backspaces: Int, text: String) {
        let source = CGEventSource(stateID: .hidSystemState)

        if backspaces > 0 {
            for _ in 0..<backspaces {
                if let down = CGEvent(keyboardEventSource: source, virtualKey: kKeyCodeBackspace, keyDown: true) {
                    down.flags = []
                    down.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
                    down.post(tap: .cghidEventTap)
                }
                if let up = CGEvent(keyboardEventSource: source, virtualKey: kKeyCodeBackspace, keyDown: false) {
                    up.flags = []
                    up.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
                    up.post(tap: .cghidEventTap)
                }
            }
        }

        guard !text.isEmpty else { return }

        // Pace backspace-to-insert gap inside terminals/IDEs to avoid reordered characters.
        if activeProfileRaw == ZGO_PROFILE_CODE_TERMINAL.rawValue && config.terminal_pace_ms > 0 {
            let clampedMs = min(max(config.terminal_pace_ms, 0), 15)
            usleep(useconds_t(clampedMs * 1000))
        }

        let utf16 = Array(text.utf16)
        var index = 0
        while index < utf16.count {
            let end = min(index + kMaxUTF16Chunk, utf16.count)
            var chunk = Array(utf16[index..<end])
            let length = chunk.count

            chunk.withUnsafeMutableBufferPointer { buf in
                guard let base = buf.baseAddress else { return }
                if let down = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: true) {
                    down.flags = []
                    down.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
                    down.keyboardSetUnicodeString(stringLength: length, unicodeString: base)
                    down.post(tap: .cghidEventTap)
                }
                if let up = CGEvent(keyboardEventSource: source, virtualKey: 0, keyDown: false) {
                    up.flags = []
                    up.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
                    up.keyboardSetUnicodeString(stringLength: length, unicodeString: base)
                    up.post(tap: .cghidEventTap)
                }
            }
            index = end
        }
    }
}
