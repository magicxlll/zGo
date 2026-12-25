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

/// Mirrors `zgo_core::config::AppConfig` so `config.json` is fully compatible with Rust core.
struct ZgoConfig: Codable, Equatable {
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

    func isExcludedApp(bundleId: String, name: String) -> Bool {
        let b = Self.normalizeAppId(bundleId)
        let n = Self.normalizeAppId(name)
        return excluded_apps.contains { raw in
            let entry = Self.normalizeAppId(raw)
            return !entry.isEmpty && (entry == b || entry == n)
        }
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
            case "rescue_hotkey", "status":
                continue
            default:
                base[key] = value
            }
        }

        guard let mergedData = try? JSONSerialization.data(withJSONObject: base),
              let decoded = try? JSONDecoder().decode(ZgoConfig.self, from: mergedData)
        else {
            return false
        }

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

/// Owns the `ZgoSession` FFI handle, persistent configuration, CGEventTap hook, and SmartSwitch.
final class RustBridge {
    private var session: OpaquePointer?
    private var eventTap: CFMachPort?
    private var runLoopSource: CFRunLoopSource?
    private var workspaceObserver: NSObjectProtocol?

    private(set) var config: ZgoConfig
    private(set) var hookActive: Bool = false
    private(set) var focusedApp: String = ""
    private(set) var focusedAppName: String = ""
    private(set) var focusedAppExcluded: Bool = false
    private(set) var rescueHotkey: String = "ctrl_shift_r"
    private(set) var lastError: String?

    /// Tracks modifier chord taps (for Ctrl+Shift / Option+Shift toggle hotkeys).
    private var pendingToggleChord: Bool = false
    private var lastFlags: CGEventFlags = []

    var onStateChanged: (() -> Void)?

    init() {
        self.config = ZgoConfig.load()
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
    }

    deinit {
        stop()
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
    }

    func stop() {
        removeEventTap()
        if let observer = workspaceObserver {
            NSWorkspace.shared.notificationCenter.removeObserver(observer)
            workspaceObserver = nil
        }
    }

    func reinstallHook() {
        removeEventTap()
        let systemWide = AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(systemWide, 0.1)
        installEventTap()
        notifyStateChanged()
    }

    func promptAccessibilityPermission() {
        let options = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
        _ = AXIsProcessTrustedWithOptions(options)
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
            NSWorkspace.shared.open(url)
        }
    }

    func setVietnameseEnabled(_ enabled: Bool, rememberForApp: Bool = true) {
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
        if config.enabled != prevEnabled, config.smart_switch, !focusedApp.isEmpty, !focusedAppExcluded {
            config.app_lang_memory[focusedApp] = config.enabled
        }
        focusedAppExcluded = config.isExcludedApp(bundleId: focusedApp, name: focusedAppName)
        saveConfig()
        notifyStateChanged()
        return true
    }

    func resetDefaults() {
        config = ZgoConfig()
        rescueHotkey = "ctrl_shift_r"
        lastError = nil
        applyConfigToSession()
        focusedAppExcluded = config.isExcludedApp(bundleId: focusedApp, name: focusedAppName)
        saveConfig()
        notifyStateChanged()
    }

    func resetSession() {
        guard let session = session else { return }
        zgo_session_reset(session)
    }

    func rescueLastWord() -> Bool {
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
        guard let session = session else { return false }
        let json = takeCString(zgo_session_toggle_raw_json(session)) ?? ""
        let action = ZgoAction.parse(json: json)
        if case let .replace(backspaces, text) = action {
            emitReplacement(backspaces: backspaces, text: text)
            return true
        }
        return false
    }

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
            "macros": macros,
            "excluded_apps": config.excluded_apps,
            "shift_left_apps": config.shift_left_apps,
            "status": [
                "engine": "ngosen-bamboo",
                "version": (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String) ?? "2.0.0",
                "hook_active": hookActive,
                "focused_app": focusedApp,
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
        guard let session = session else { return }
        let json = config.toJSONString()
        _ = json.withCString { zgo_session_apply_config(session, $0) }
        zgo_session_set_enabled(session, config.enabled)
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
            self?.refreshFocusedApp(applySmartSwitch: true)
            self?.notifyStateChanged()
        }
    }

    private func refreshFocusedApp(applySmartSwitch: Bool) {
        let app = NSWorkspace.shared.frontmostApplication
        let bundleId = app?.bundleIdentifier ?? ""
        let appName = app?.localizedName ?? ""

        // Do not overwrite last external app memory when user clicks into zGo's own settings window.
        if !bundleId.isEmpty && bundleId == Bundle.main.bundleIdentifier {
            resetSession()
            return
        }

        let changed = (bundleId != focusedApp || appName != focusedAppName)
        focusedApp = bundleId
        focusedAppName = appName
        focusedAppExcluded = config.isExcludedApp(bundleId: bundleId, name: appName)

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

        guard AXIsProcessTrusted() else {
            hookActive = false
            lastError = "Chưa cấp quyền Trợ năng (Accessibility). Mở System Settings > Privacy & Security > Accessibility để bật zGo."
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
            hookActive = false
            lastError = "Không tạo được CGEventTap. Kiểm tra quyền Trợ năng (Accessibility)."
            return
        }

        let source = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, tap, 0)
        CFRunLoopAddSource(CFRunLoopGetMain(), source, .commonModes)
        CGEvent.tapEnable(tap: tap, enable: true)

        eventTap = tap
        runLoopSource = source
        hookActive = true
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
        hookActive = false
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

        // Let Cmd/Ctrl shortcuts pass through and reset the active typing word.
        if flags.contains(.maskCommand) || flags.contains(.maskControl) {
            processBoundary()
            return Unmanaged.passUnretained(event)
        }

        if kNavigationKeyCodes.contains(keyCode) {
            processBoundary()
            return Unmanaged.passUnretained(event)
        }

        if kFunctionKeyCodes.contains(keyCode) {
            resetSession()
            return Unmanaged.passUnretained(event)
        }

        if focusedAppExcluded {
            return Unmanaged.passUnretained(event)
        }

        guard let session = session else {
            return Unmanaged.passUnretained(event)
        }

        let (kind, codepoint): (UInt32, UInt32)
        switch keyCode {
        case kKeyCodeBackspace:
            (kind, codepoint) = (ZGO_KEY_BACKSPACE.rawValue, 0)
        case kKeyCodeReturn, kKeyCodeKeypadEnter:
            (kind, codepoint) = (ZGO_KEY_ENTER.rawValue, 0)
        case kKeyCodeSpace:
            (kind, codepoint) = (ZGO_KEY_SPACE.rawValue, 0)
        case kKeyCodeTab:
            (kind, codepoint) = (ZGO_KEY_TAB.rawValue, 0)
        case kKeyCodeEscape:
            (kind, codepoint) = (ZGO_KEY_ESCAPE.rawValue, 0)
        default:
            guard let scalar = extractSingleUnicodeScalar(from: event) else {
                processBoundary()
                return Unmanaged.passUnretained(event)
            }
            (kind, codepoint) = (ZGO_KEY_CHAR.rawValue, scalar.value)
        }

        let actionJson = takeCString(zgo_session_process_key_json(session, kind, codepoint)) ?? ""
        let action = ZgoAction.parse(json: actionJson)

        switch action {
        case .passThrough:
            return Unmanaged.passUnretained(event)
        case .consume:
            return nil
        case let .replace(backspaces, text):
            emitReplacement(backspaces: backspaces, text: text)
            return nil
        }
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
