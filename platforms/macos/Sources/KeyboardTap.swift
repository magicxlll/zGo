import ApplicationServices
import Carbon
import CoreGraphics
import Foundation
import ZGoFFI

/// Marker attached to synthetic CGEvents emitted by zGo so the event tap passes them through.
let kZGoEventMarker: Int64 = 0x5A47_4F32

/// Maximum UTF-16 code units sent per synthetic keyboard event (avoids Chromium/AppKit truncation).
private let kMaxUTF16Chunk = 20
/// Key that carries inserted text: the extra key of ISO keyboards. Key code 0 is the letter A, and while
/// a finger still rests on A, macOS takes the inserted text for a repeat of that key and drops it.
private let kInsertKeyCode: CGKeyCode = 0x0A
/// Up to this length, text is sent one character per key; longer expansions go in chunks.
private let kMaxTypedUnits = 64
/// How often a key retries a busy session (50 us apart) before it passes through unprocessed.
private let kSessionRetries = 40

private let kKeyCodeBackspace: CGKeyCode = 0x33
private let kKeyCodeReturn: CGKeyCode = 0x24
private let kKeyCodeKeypadEnter: CGKeyCode = 0x4C
private let kKeyCodeSpace: CGKeyCode = 0x31
private let kKeyCodeTab: CGKeyCode = 0x30
private let kKeyCodeEscape: CGKeyCode = 0x35
private let kKeyCodeRightArrow: CGKeyCode = 0x7C
private let kKeyCodeLeftArrow: CGKeyCode = 0x7B
private let kKeyCodeForwardDelete: CGKeyCode = 0x75
private let kKeyCodeR: CGKeyCode = 0x0F
private let kKeyCodeA: CGKeyCode = 0x00
private let kKeyCodeB: CGKeyCode = 0x0B
private let kKeyCodeZ: CGKeyCode = 0x06
private let kKeyCodeC: CGKeyCode = 0x08
private let kKeyCodeV: CGKeyCode = 0x09
private let kKeyCodeS: CGKeyCode = 0x01
private let kKeyCodeM: CGKeyCode = 0x2E
private let kKeyCodeD: CGKeyCode = 0x02
private let kKeyCodeF: CGKeyCode = 0x03
private let kKeyCodeO: CGKeyCode = 0x1F
private let kKeyCodeQ: CGKeyCode = 0x0C
private let kKeyCodeT: CGKeyCode = 0x11
private let kKeyCodeGrave: CGKeyCode = 0x32
private let kKeyCodeF6: CGKeyCode = 0x61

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

/// Digits of the numeric keypad: always digits, never VNI tones.
private let kKeypadDigitKeyCodes: Set<CGKeyCode> = [
    0x52, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5B, 0x5C,
]

private let kFunctionKeyCodes: Set<CGKeyCode> = [
    0x7A, 0x78, 0x63, 0x76, 0x60, 0x61, 0x62, 0x64,
    0x65, 0x6D, 0x67, 0x6F, 0x69, 0x6B, 0x71, 0x6A,
    0x40, 0x4F, 0x50, 0x5A,
]

private let kModifierMask: CGEventFlags = [.maskControl, .maskShift, .maskAlternate, .maskCommand]

enum ZgoAction {
    case passThrough
    case consume
    case replace(backspaces: Int, text: String)
    case replaceCursor(backspaces: Int, text: String, moveLeft: Int, moveRight: Int, forwardDeletes: Int)

    static func parse(json: String?) -> ZgoAction {
        guard let obj = jsonObject(json), let kind = obj["kind"] as? String else {
            return .passThrough
        }
        switch kind {
        case "consume":
            return .consume
        case "replace":
            let bs = (obj["backspaces"] as? NSNumber)?.intValue ?? 0
            let text = (obj["text"] as? String) ?? ""
            return .replace(backspaces: max(0, bs), text: text)
        case "replace_cursor":
            let bs = (obj["backspaces"] as? NSNumber)?.intValue ?? 0
            let text = (obj["text"] as? String) ?? ""
            let ml = (obj["move_left"] as? NSNumber)?.intValue ?? 0
            let mr = (obj["move_right"] as? NSNumber)?.intValue ?? 0
            let fd = (obj["forward_deletes"] as? NSNumber)?.intValue ?? 0
            return .replaceCursor(
                backspaces: max(0, bs),
                text: text,
                moveLeft: max(0, ml),
                moveRight: max(0, mr),
                forwardDeletes: max(0, fd)
            )
        default:
            return .passThrough
        }
    }
}

private enum BackspaceAccelAction {
    case normal
    case deleteChars(count: Int)
    case deleteWordFallback

    static func parse(json: String?) -> BackspaceAccelAction {
        guard let obj = jsonObject(json), let kind = obj["kind"] as? String else {
            return .normal
        }
        switch kind {
        case "delete_chars":
            let count = (obj["count"] as? NSNumber)?.intValue ?? 0
            return count > 0 ? .deleteChars(count: count) : .normal
        case "delete_word_fallback":
            return .deleteWordFallback
        default:
            return .normal
        }
    }
}

/// Owns the typing session and the event tap, which runs on its own thread.
///
/// The tap callback waits at most a few milliseconds: when the session stays busy, the key passes
/// through unchanged.
final class KeyboardTap {
    /// Settings the tap reads on every key, replaced as a whole.
    struct Settings {
        var toggleHotkey = "ctrl_shift"
        var toggleHotkeyCustom = ""
        var compactHotkey = "ctrl_shift_z"
        var searchHotkey = "alt_shift_space"
        var rescueHotkey = "ctrl_shift_r"
        var convertHotkey = "ctrl_shift_f6"
        var smartCaseHotkey = "ctrl_shift_a"
        var captureRegionHotkey = "alt_shift_c"
        var captureFullscreenHotkey = "alt_shift_f"
        var captureRecordHotkey = "alt_shift_r"
        var clipboardHotkey = "ctrl_shift_v"
        var clipboardStackHotkey = "ctrl_shift_b"
        var scannerHotkey = "alt_shift_s"
        var translateHotkeys = TranslateHotkeys()
        var accelBackspace = true
        var terminalPaceMs = 0
        var profile: UInt32 = ZGO_PROFILE_NORMAL.rawValue
        var excluded = false
    }

    /// Hotkey presets chosen on the translation settings page.
    struct TranslateHotkeys {
        var selection = "ctrl_shift_d"
        var ocr = "ctrl_shift_o"
        var panel = "ctrl_shift_q"
    }

    /// Work that belongs to the main thread.
    enum Command {
        case toggleVietnamese
        case openCompact
        case convertClipboard
        case cycleSmartCase(isRepeat: Bool)
        case cycleSmartCaseTyping(text: String, trailingWs: String, backspaces: Int)
        case translateSelection
        case selectionEnded(down: CGPoint, up: CGPoint)
        case dismissSelectionIcon
        case translateScreenRegion
        case openTranslate
        case openSearch
        case openCapture
        case captureRegion
        case captureFullscreen
        case captureRecordToggle
        case openClipboard
        case pasteStackNext
        case openScanner
    }

    /// Subset of the core `InputPolicy` the tap needs.
    private struct FieldPolicy: Decodable {
        var ghost = false
        var learn = false
        var smart_enter = false
    }

    private struct SessionState {
        let handle: OpaquePointer
        var policy = FieldPolicy()
    }

    /// Called on the main thread.
    var onCommand: ((Command) -> Void)?
    /// Hit test for the floating selection translate icon (Quartz global coordinates).
    var isPointInSelectionIcon: ((CGPoint) -> Bool)?
    /// Called on the tap thread with a finished line to learn from.
    var onLineCompleted: ((String) -> Void)?
    /// Called on the tap thread with `{"raw","vn"}` when the user confirmed a word override.
    var onOverrideLearned: ((String) -> Void)?

    private let session: Protected<SessionState>
    private let settings = Protected(Settings())
    private let ghost: GhostOverlayController
    private let thread = RunLoopThread(name: "dev.zgo.keyboard", qos: .userInteractive)

    private var tap: CFMachPort?
    private var source: CFRunLoopSource?

    // Only touched on the tap thread.
    private var pendingToggleChord = false
    private var lastFlags: CGEventFlags = []
    private var missedKey = false
    private var leftDownPoint: CGPoint?
    private var leftClickState: Int64 = 0
    private var maybeHasSelection = false
    private var lastCaseCycleAt: TimeInterval = 0
    private var cycleArmed = false

    init(configJSON: String, ghost: GhostOverlayController) {
        guard let handle = zgo_session_new(configJSON) ?? zgo_session_new(nil) else {
            fatalError("zGo Core could not create a typing session")
        }
        session = Protected(SessionState(handle: handle))
        self.ghost = ghost
    }

    deinit {
        uninstall()
        session.withLock { zgo_session_free($0.handle) }
    }

    // MARK: - Session control (any thread except the tap's)

    var isEnabled: Bool {
        session.withLock { zgo_session_is_enabled($0.handle) }
    }

    func updateSettings(_ change: (inout Settings) -> Void) {
        settings.withLock { change(&$0) }
    }

    func setProfile(_ profile: UInt32) {
        session.withLock { zgo_session_set_profile($0.handle, profile) }
    }

    /// Turns Vietnamese on or off, forgetting the word being typed.
    func setEnabled(_ enabled: Bool) {
        ghost.dismiss()
        session.withLock {
            zgo_session_set_enabled($0.handle, enabled)
            zgo_session_reset($0.handle)
        }
    }

    func applyConfig(_ config: ZgoConfig) {
        ghost.dismiss()
        session.withLock {
            _ = zgo_session_apply_config($0.handle, config.json)
            zgo_session_set_enabled($0.handle, config.enabled)
        }
    }

    func reset() {
        ghost.dismiss()
        session.withLock { zgo_session_reset($0.handle) }
    }

    func replaceLineSuffix(backspaces: Int, text: String) {
        session.withLock { state in
            text.withCString { ptr in
                zgo_session_replace_line_suffix(state.handle, backspaces, ptr)
            }
        }
    }

    func disarmSmartCaseCycle() {
        // Called from main/background when focus changes; tap re-syncs safely.
        session.withLock { _ in }
    }

    /// Restricts help until the newly focused field is known.
    func beginFieldProbe() {
        ghost.dismiss()
        session.withLock {
            zgo_session_set_policy_pending($0.handle)
            $0.policy = FieldPolicy()
        }
    }

    /// Applies the policy for a field, unless `isCurrent` says focus moved on.
    func applyField(hintsJSON: String, configJSON: String, isCurrent: () -> Bool) {
        session.withLock {
            guard isCurrent() else { return }
            let policy = takeZgoString(zgo_session_apply_field_json($0.handle, configJSON, hintsJSON))
            $0.policy = (policy?.data(using: .utf8)).flatMap {
                try? JSONDecoder().decode(FieldPolicy.self, from: $0)
            } ?? FieldPolicy()
        }
    }

    func rescueLastWord() -> Bool {
        rewrite { zgo_session_rescue_last_word_json($0) }
    }

    func toggleRawComposed() -> Bool {
        rewrite { zgo_session_toggle_raw_json($0) }
    }

    private func rewrite(_ body: (OpaquePointer) -> UnsafeMutablePointer<CChar>?) -> Bool {
        ghost.dismiss()
        let action = ZgoAction.parse(json: session.withLock { takeZgoString(body($0.handle)) })
        guard case let .replace(backspaces, text) = action else { return false }
        emitReplacement(backspaces: backspaces, text: text, proxy: nil)
        return true
    }

    // MARK: - Event tap lifetime (main thread)

    var isInstalled: Bool { tap != nil }

    func install() -> Bool {
        guard tap == nil else { return true }
        let mask: CGEventMask =
            (1 << CGEventType.keyDown.rawValue) |
            (1 << CGEventType.flagsChanged.rawValue) |
            (1 << CGEventType.leftMouseDown.rawValue) |
            (1 << CGEventType.leftMouseUp.rawValue) |
            (1 << CGEventType.rightMouseDown.rawValue) |
            (1 << CGEventType.otherMouseDown.rawValue)
        let callback: CGEventTapCallBack = { proxy, type, event, userInfo in
            guard let userInfo = userInfo else {
                return Unmanaged.passUnretained(event)
            }
            let owner = Unmanaged<KeyboardTap>.fromOpaque(userInfo).takeUnretainedValue()
            return owner.handleEvent(proxy: proxy, type: type, event: event)
        }
        guard let created = CGEvent.tapCreate(
            tap: .cgSessionEventTap,
            place: .headInsertEventTap,
            options: .defaultTap,
            eventsOfInterest: mask,
            callback: callback,
            userInfo: Unmanaged.passUnretained(self).toOpaque()
        ) else {
            return false
        }
        tap = created
        let createdSource = CFMachPortCreateRunLoopSource(kCFAllocatorDefault, created, 0)
        source = createdSource
        CFRunLoopAddSource(thread.runLoop, createdSource, .commonModes)
        CGEvent.tapEnable(tap: created, enable: true)
        return true
    }

    func uninstall() {
        guard let installed = tap else { return }
        CGEvent.tapEnable(tap: installed, enable: false)
        if let source = source {
            CFRunLoopRemoveSource(thread.runLoop, source, .commonModes)
        }
        CFMachPortInvalidate(installed)
        // A callback may still be running; it reads `tap`.
        thread.drain(timeout: 1)
        source = nil
        tap = nil
    }

    // MARK: - Event handling (tap thread)

    private func send(_ command: Command) {
        DispatchQueue.main.async { [weak self] in
            self?.onCommand?(command)
        }
    }

    /// Runs `body` on the session, or returns nil at once if another thread is using it.
    private func trySession<T>(_ body: (inout SessionState) -> T) -> T? {
        // Other threads hold the session for microseconds. A short bounded retry keeps the word intact
        // where giving up at once would leave it without its tone.
        for attempt in 0...kSessionRetries {
            if attempt > 0 { usleep(50) }
            let result: T? = session.withLockIfAvailable { state in
                if missedKey {
                    // The buffer no longer matches the screen.
                    missedKey = false
                    zgo_session_reset(state.handle)
                }
                return body(&state)
            }
            if let result = result { return result }
        }
        missedKey = true
        return nil
    }

    private func processKey(_ state: SessionState, _ kind: ZgoKeyKind, _ codepoint: UInt32 = 0) -> ZgoAction {
        ZgoAction.parse(json: takeZgoString(zgo_session_process_key_json(state.handle, kind.rawValue, codepoint)))
    }

    private func endWord() {
        ghost.dismiss()
        _ = trySession { processKey($0, ZGO_KEY_BOUNDARY) }
    }

    private func handleEvent(proxy: CGEventTapProxy, type: CGEventType, event: CGEvent) -> Unmanaged<CGEvent>? {
        let pass = Unmanaged.passUnretained(event)

        if type == .tapDisabledByTimeout || type == .tapDisabledByUserInput {
            if let tap = tap {
                CGEvent.tapEnable(tap: tap, enable: true)
            }
            // Keys were missed while the tap was off.
            missedKey = true
            ghost.dismiss()
            return pass
        }

        // Immediately ignore synthetic events injected by zGo itself.
        if event.getIntegerValueField(.eventSourceUserData) == kZGoEventMarker {
            return pass
        }

        if type == .leftMouseDown {
            let overIcon = isPointInSelectionIcon?(event.location) ?? false
            pendingToggleChord = false
            if !overIcon {
                send(.dismissSelectionIcon)
                leftDownPoint = event.location
                leftClickState = event.getIntegerValueField(.mouseEventClickState)
                maybeHasSelection = leftClickState >= 2
                lastCaseCycleAt = 0
                cycleArmed = false
                endWord()
            } else {
                leftDownPoint = nil
                leftClickState = 0
            }
            return pass
        }
        if type == .leftMouseUp {
            let overIcon = isPointInSelectionIcon?(event.location) ?? false
            if let down = leftDownPoint, !overIcon {
                let loc = event.location
                let dragged = hypot(loc.x - down.x, loc.y - down.y) >= 12.0
                if hypot(loc.x - down.x, loc.y - down.y) >= 5.0 {
                    maybeHasSelection = true
                }
                if dragged || leftClickState >= 2 {
                    send(.selectionEnded(down: down, up: loc))
                }
            }
            leftDownPoint = nil
            leftClickState = 0
            return pass
        }
        if type == .rightMouseDown || type == .otherMouseDown {
            send(.dismissSelectionIcon)
            pendingToggleChord = false
            leftDownPoint = nil
            leftClickState = 0
            maybeHasSelection = false
            lastCaseCycleAt = 0
            cycleArmed = false
            endWord()
            return pass
        }

        let config = settings.current
        if type == .flagsChanged {
            handleFlagsChanged(event.flags, config)
            return pass
        }
        guard type == .keyDown else { return pass }

        // Any regular keyDown cancels a pending modifier-only toggle chord and dismisses the selection icon.
        pendingToggleChord = false
        send(.dismissSelectionIcon)

        let keyCode = CGKeyCode(event.getIntegerValueField(.keyboardEventKeycode))
        let mods = event.flags.intersection(kModifierMask)

        if !config.toggleHotkeyCustom.isEmpty,
           matchesCustomHotkey(config.toggleHotkeyCustom, keyCode: keyCode, mods: mods)
        {
            send(.toggleVietnamese)
            return nil
        }
        if config.toggleHotkeyCustom.isEmpty,
           config.toggleHotkey == "alt_z", keyCode == kKeyCodeZ, mods == .maskAlternate
        {
            send(.toggleVietnamese)
            return nil
        }
        if matchesRescueHotkey(config.rescueHotkey, keyCode: keyCode, mods: mods) {
            ghost.dismiss()
            let json = trySession { takeZgoString(zgo_session_rescue_last_word_json($0.handle)) } ?? nil
            _ = perform(ZgoAction.parse(json: json), pass: pass, proxy: proxy, config)
            return nil
        }
        if matchesCompactHotkey(config.compactHotkey, keyCode: keyCode, mods: mods) {
            send(.openCompact)
            return nil
        }
        if matchesConvertHotkey(config.convertHotkey, keyCode: keyCode, mods: mods) {
            send(.convertClipboard)
            return nil
        }
        if let command = translateCommand(config.translateHotkeys, keyCode: keyCode, mods: mods) {
            send(command)
            return nil
        }
        if matchesSearchHotkey(config.searchHotkey, keyCode: keyCode, mods: mods) {
            send(.openSearch)
            return nil
        }
        if matchesExtraHotkey(config.captureRegionHotkey, keyCode: keyCode, mods: mods) {
            send(.captureRegion)
            return nil
        }
        if matchesExtraHotkey(config.captureFullscreenHotkey, keyCode: keyCode, mods: mods) {
            send(.captureFullscreen)
            return nil
        }
        if matchesExtraHotkey(config.captureRecordHotkey, keyCode: keyCode, mods: mods) {
            send(.captureRecordToggle)
            return nil
        }
        if matchesExtraHotkey(config.clipboardHotkey, keyCode: keyCode, mods: mods) {
            send(.openClipboard)
            return nil
        }
        if matchesExtraHotkey(config.clipboardStackHotkey, keyCode: keyCode, mods: mods) {
            send(.pasteStackNext)
            return nil
        }
        if matchesExtraHotkey(config.scannerHotkey, keyCode: keyCode, mods: mods) {
            send(.openScanner)
            return nil
        }

        // Password fields: the system hides these keys from other taps, and zGo stays out as well.
        if config.excluded || IsSecureEventInputEnabled() {
            ghost.dismiss()
            missedKey = true
            maybeHasSelection = false
            lastCaseCycleAt = 0
            return pass
        }

        // Smart Case cycling hotkey on active text selection or typing word/sentence.
        if config.profile != ZGO_PROFILE_CODE_TERMINAL.rawValue,
           matchesSmartCaseHotkey(config.smartCaseHotkey, keyCode: keyCode, mods: mods)
        {
            let isShiftA = config.smartCaseHotkey == "shift_a"
            if cycleArmed || hasActiveSelectionForSmartCase() {
                let wasRepeat = cycleArmed
                lastCaseCycleAt = Date().timeIntervalSinceReferenceDate
                cycleArmed = true
                ghost.dismiss()
                send(.cycleSmartCase(isRepeat: wasRepeat))
                return nil
            }
            if let line = trySession({ takeZgoString(zgo_session_current_line($0.handle)) }) ?? nil,
               let targetJSON = line.withCString({ takeZgoString(zgo_find_smart_case_target($0)) }),
               let targetObj = jsonObject(targetJSON),
               let targetText = targetObj["text"] as? String,
               let trailingWs = targetObj["trailing_ws"] as? String,
               let backspaces = (targetObj["backspaces"] as? NSNumber)?.intValue
            {
                lastCaseCycleAt = Date().timeIntervalSinceReferenceDate
                cycleArmed = true
                ghost.dismiss()
                send(.cycleSmartCaseTyping(text: targetText, trailingWs: trailingWs, backspaces: backspaces))
                return nil
            }
            if !isShiftA {
                lastCaseCycleAt = Date().timeIntervalSinceReferenceDate
                cycleArmed = true
                ghost.dismiss()
                send(.cycleSmartCase(isRepeat: false))
                return nil
            }
        }

        // Any other non-modifier keydown ends an active smart-case cycling burst.
        cycleArmed = false
        lastCaseCycleAt = 0

        // Track keyboard selection gestures (Cmd+A, Shift+Arrow/Home/End/PageUp/PageDown).
        if keyCode == kKeyCodeA, mods == .maskCommand {
            maybeHasSelection = true
        } else if mods.contains(.maskShift), kNavigationKeyCodes.contains(keyCode) {
            maybeHasSelection = true
        } else {
            maybeHasSelection = false
            lastCaseCycleAt = 0
        }

        // Option+Right accepts the next word of a visible suggestion.
        if keyCode == kKeyCodeRightArrow, mods == .maskAlternate, let word = ghost.takeFirstWord() {
            return accept(word, proxy: proxy, config) ? nil : pass
        }

        // Let Cmd/Ctrl shortcuts pass through and reset the active typing word.
        if mods.contains(.maskCommand) || mods.contains(.maskControl)
            || kNavigationKeyCodes.contains(keyCode)
            || kKeypadDigitKeyCodes.contains(keyCode)
        {
            endWord()
            return pass
        }
        if kFunctionKeyCodes.contains(keyCode) {
            ghost.dismiss()
            _ = trySession { zgo_session_reset($0.handle) }
            return pass
        }

        // Tab accepts a suggestion only while the user can see it (appending a trailing space).
        if keyCode == kKeyCodeTab, mods.isEmpty, let suggestion = ghost.takeVisible() {
            return accept(suggestion, proxy: proxy, config, appendSpace: true) ? nil : pass
        }

        switch keyCode {
        case kKeyCodeReturn, kKeyCodeKeypadEnter:
            return handleEnter(plain: mods.isEmpty, pass: pass, proxy: proxy, config)
        case kKeyCodeBackspace:
            if config.accelBackspace, mods.isEmpty,
               accelerateBackspace(isRepeat: event.getIntegerValueField(.keyboardEventAutorepeat) != 0, proxy: proxy, config)
            {
                return nil
            }
            return handleKey(ZGO_KEY_BACKSPACE, typed: nil, pass: pass, proxy: proxy, config)
        case kKeyCodeSpace:
            return handleKey(ZGO_KEY_SPACE, typed: " ", pass: pass, proxy: proxy, config)
        case kKeyCodeTab:
            return handleKey(ZGO_KEY_TAB, typed: nil, pass: pass, proxy: proxy, config)
        case kKeyCodeEscape:
            return handleKey(ZGO_KEY_ESCAPE, typed: nil, pass: pass, proxy: proxy, config)
        default:
            guard let scalar = singleScalar(of: event) else {
                endWord()
                return pass
            }
            // Remote desktop clients sometimes emit keyCode 0 carrying a control scalar.
            if scalar == " " {
                return handleKey(ZGO_KEY_SPACE, typed: " ", pass: pass, proxy: proxy, config)
            }
            if scalar == "\r" || scalar == "\n" {
                return handleEnter(plain: mods.isEmpty, pass: pass, proxy: proxy, config)
            }
            if scalar == "\t" {
                return handleKey(ZGO_KEY_TAB, typed: nil, pass: pass, proxy: proxy, config)
            }
            return handleKey(ZGO_KEY_CHAR, typed: scalar, pass: pass, proxy: proxy, config)
        }
    }

    private func perform(
        _ action: ZgoAction, pass: Unmanaged<CGEvent>, proxy: CGEventTapProxy, _ config: Settings
    ) -> Unmanaged<CGEvent>? {
        switch action {
        case .passThrough:
            return pass
        case .consume:
            return nil
        case let .replace(backspaces, text):
            emitReplacement(backspaces: backspaces, text: text, proxy: proxy, config: config)
            return nil
        case let .replaceCursor(backspaces, text, moveLeft, moveRight, forwardDeletes):
            emitReplacement(backspaces: backspaces, text: text, proxy: proxy, config: config)
            for _ in 0..<forwardDeletes {
                post(keyCode: kKeyCodeForwardDelete, flags: [], proxy: proxy)
            }
            for _ in 0..<moveLeft {
                post(keyCode: kKeyCodeLeftArrow, flags: [], proxy: proxy)
            }
            for _ in 0..<moveRight {
                post(keyCode: kKeyCodeRightArrow, flags: [], proxy: proxy)
            }
            return nil
        }
    }

    private func handleKey(
        _ kind: ZgoKeyKind, typed: UnicodeScalar?,
        pass: Unmanaged<CGEvent>, proxy: CGEventTapProxy, _ config: Settings
    ) -> Unmanaged<CGEvent>? {
        let suggests = kind != ZGO_KEY_TAB && kind != ZGO_KEY_ESCAPE
        let outcome = trySession { state -> (ZgoAction, String?, String?) in
            let action = processKey(state, kind, kind == ZGO_KEY_CHAR ? typed?.value ?? 0 : 0)
            let learned = takeZgoString(zgo_session_take_learned_override_json(state.handle))
            let line = suggests && state.policy.ghost
                ? takeZgoString(zgo_session_current_line(state.handle)) : nil
            return (action, learned, line)
        }
        guard let (action, learned, line) = outcome else {
            ghost.dismiss()
            return pass
        }
        let result = perform(action, pass: pass, proxy: proxy, config)
        if let learned = learned {
            onOverrideLearned?(learned)
        }
        if let line = line, !line.isEmpty {
            // A replacement rewrites the current word, so it says nothing about the suggestion.
            var unchanged: UnicodeScalar?
            if case .passThrough = action { unchanged = typed }
            ghost.lineChanged(line, typed: unchanged)
        } else {
            ghost.dismiss()
        }
        return result
    }

    private func handleEnter(
        plain: Bool, pass: Unmanaged<CGEvent>, proxy: CGEventTapProxy, _ config: Settings
    ) -> Unmanaged<CGEvent>? {
        ghost.dismiss()
        let outcome = trySession { state -> (ZgoAction, String?) in
            var smart = ZgoAction.passThrough
            if plain, state.policy.smart_enter {
                smart = ZgoAction.parse(json: takeZgoString(zgo_session_smart_enter_json(state.handle)))
            }
            let normal = processKey(state, ZGO_KEY_ENTER)
            let line = takeZgoString(zgo_session_take_completed_line(state.handle))
            let learnable = state.policy.learn ? line : nil
            if case .replace = smart { return (smart, learnable) }
            return (normal, learnable)
        }
        guard let (action, line) = outcome else { return pass }
        if let line = line, !line.isEmpty {
            onLineCompleted?(line)
        }
        return perform(action, pass: pass, proxy: proxy, config)
    }

    /// Deletes a longer stretch while Backspace is held, returning whether the key was handled.
    private func accelerateBackspace(isRepeat: Bool, proxy: CGEventTapProxy, _ config: Settings) -> Bool {
        let nowMs = UInt64(max(0, Date().timeIntervalSince1970 * 1000))
        let action = trySession { state -> BackspaceAccelAction in
            let action = BackspaceAccelAction.parse(
                json: takeZgoString(zgo_session_backspace_accel_json(state.handle, nowMs, isRepeat))
            )
            switch action {
            case let .deleteChars(count):
                for _ in 0..<count { _ = processKey(state, ZGO_KEY_BACKSPACE) }
            case .deleteWordFallback:
                _ = processKey(state, ZGO_KEY_BOUNDARY)
            case .normal:
                break
            }
            return action
        }
        switch action {
        case let .deleteChars(count):
            ghost.dismiss()
            emitReplacement(backspaces: count, text: "", proxy: proxy, config: config)
            return true
        case .deleteWordFallback:
            ghost.dismiss()
            post(keyCode: kKeyCodeBackspace, flags: .maskAlternate, proxy: proxy)
            return true
        case .normal, nil:
            return false
        }
    }

    /// Inserts `suggestion`, returning whether the triggering key must be swallowed.
    private func accept(
        _ suggestion: String, proxy: CGEventTapProxy, _ config: Settings, appendSpace: Bool = false
    ) -> Bool {
        let appliedSuggestion: String = {
            guard appendSpace,
                  let data = suggestion.data(using: .utf8),
                  var obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
                  let repl = obj["replacement"] as? String,
                  !repl.isEmpty,
                  let last = repl.last,
                  !last.isWhitespace,
                  !"/\\([{\"'".contains(last),
                  let updated = try? {
                      obj["replacement"] = repl + " "
                      return try JSONSerialization.data(withJSONObject: obj)
                  }(),
                  let updatedStr = String(data: updated, encoding: .utf8)
            else {
                return suggestion
            }
            return updatedStr
        }()
        let outcome = trySession { state in
            (
                ZgoAction.parse(json: takeZgoString(zgo_session_accept_ghost_json(state.handle, appliedSuggestion))),
                takeZgoString(zgo_session_current_line(state.handle))
            )
        }
        guard let (action, line) = outcome, case let .replace(backspaces, text) = action else {
            return false
        }
        ghost.accepted(suggestion)
        emitReplacement(backspaces: backspaces, text: text, proxy: proxy, config: config)
        if let line = line {
            ghost.lineChanged(line, typed: nil)
        }
        return true
    }

    private func handleFlagsChanged(_ flags: CGEventFlags, _ config: Settings) {
        if !config.toggleHotkeyCustom.isEmpty {
            pendingToggleChord = false
            return
        }
        let current = flags.intersection(kModifierMask)
        let previous = lastFlags
        lastFlags = current

        let chord: CGEventFlags
        switch config.toggleHotkey {
        case "ctrl_shift":
            chord = [.maskControl, .maskShift]
        case "alt_shift":
            chord = [.maskAlternate, .maskShift]
        default:
            pendingToggleChord = false
            return
        }

        if current == chord {
            pendingToggleChord = true
        } else if pendingToggleChord && current.isStrictSubset(of: chord) && previous == chord {
            pendingToggleChord = false
            send(.toggleVietnamese)
        } else if !current.isSubset(of: chord) {
            pendingToggleChord = false
        }
    }

    private static let keyTokenToCode: [String: CGKeyCode] = [
        "a": 0x00, "s": 0x01, "d": 0x02, "f": 0x03, "h": 0x04, "g": 0x05, "z": 0x06, "x": 0x07,
        "c": 0x08, "v": 0x09, "b": 0x0B, "q": 0x0C, "w": 0x0D, "e": 0x0E, "r": 0x0F, "y": 0x10,
        "t": 0x11, "1": 0x12, "2": 0x13, "3": 0x14, "4": 0x15, "6": 0x16, "5": 0x17, "equal": 0x18,
        "9": 0x19, "7": 0x1A, "minus": 0x1B, "8": 0x1C, "0": 0x1D, "rbracket": 0x1E, "o": 0x1F,
        "u": 0x20, "lbracket": 0x21, "i": 0x22, "p": 0x23, "enter": 0x24, "return": 0x24,
        "l": 0x25, "j": 0x26, "quote": 0x27, "k": 0x28, "semicolon": 0x29, "backslash": 0x2A,
        "comma": 0x2B, "slash": 0x2C, "n": 0x2D, "m": 0x2E, "period": 0x2F, "tab": 0x30,
        "space": 0x31, "backtick": 0x32, "grave": 0x32, "backspace": 0x33, "esc": 0x35,
        "escape": 0x35, "f1": 0x7A, "f2": 0x78, "f3": 0x63, "f4": 0x76, "f5": 0x60, "f6": 0x61,
        "f7": 0x62, "f8": 0x64, "f9": 0x65, "f10": 0x6D, "f11": 0x67, "f12": 0x6F,
        "home": 0x73, "pageup": 0x74, "delete": 0x75, "end": 0x77, "pagedown": 0x79,
        "left": 0x7B, "right": 0x7C, "down": 0x7D, "up": 0x7E,
    ]

    /// Matches any valid recorded hotkey slug (e.g. `ctrl_shift_k`, `alt_shift_f8`, `shift_a`).
    private func matchesCustomHotkey(_ hotkey: String, keyCode: CGKeyCode, mods: CGEventFlags) -> Bool {
        let lower = hotkey.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
        if lower.isEmpty || lower == "none" || lower == "ctrl_shift" || lower == "alt_shift" {
            return false
        }
        var required: CGEventFlags = []
        var targetKey: CGKeyCode?
        for rawPart in lower.split(separator: "_") {
            let part = String(rawPart)
            switch part {
            case "ctrl", "control": required.insert(.maskControl)
            case "shift": required.insert(.maskShift)
            case "alt", "option", "opt": required.insert(.maskAlternate)
            default:
                guard targetKey == nil, let code = Self.keyTokenToCode[part] else { return false }
                targetKey = code
            }
        }
        guard !required.isEmpty, let code = targetKey else { return false }
        return keyCode == code && mods == required
    }

    private func matchesRescueHotkey(_ hotkey: String, keyCode: CGKeyCode, mods: CGEventFlags) -> Bool {
        matchesCustomHotkey(hotkey, keyCode: keyCode, mods: mods)
    }

    private func matchesCompactHotkey(_ hotkey: String, keyCode: CGKeyCode, mods: CGEventFlags) -> Bool {
        matchesCustomHotkey(hotkey, keyCode: keyCode, mods: mods)
    }

    private func matchesConvertHotkey(_ hotkey: String, keyCode: CGKeyCode, mods: CGEventFlags) -> Bool {
        matchesCustomHotkey(hotkey, keyCode: keyCode, mods: mods)
    }

    private func matchesSmartCaseHotkey(_ hotkey: String, keyCode: CGKeyCode, mods: CGEventFlags) -> Bool {
        if hotkey == "ctrl_shift_a", keyCode == kKeyCodeA, mods == [.maskCommand, .maskShift] {
            return true
        }
        return matchesCustomHotkey(hotkey, keyCode: keyCode, mods: mods)
    }

    private func hasActiveSelectionForSmartCase() -> Bool {
        if Date().timeIntervalSinceReferenceDate - lastCaseCycleAt < 5.0 {
            return true
        }
        let systemWide = AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(systemWide, 0.035)
        var focusedRef: CFTypeRef?
        if AXUIElementCopyAttributeValue(systemWide, kAXFocusedUIElementAttribute as CFString, &focusedRef) == .success,
           let focused = focusedRef,
           CFGetTypeID(focused) == AXUIElementGetTypeID()
        {
            let el = focused as! AXUIElement
            AXUIElementSetMessagingTimeout(el, 0.035)
            var rangeRef: CFTypeRef?
            if AXUIElementCopyAttributeValue(el, kAXSelectedTextRangeAttribute as CFString, &rangeRef) == .success,
               let rangeVal = rangeRef,
               CFGetTypeID(rangeVal) == AXValueGetTypeID()
            {
                var range = CFRange(location: 0, length: 0)
                if AXValueGetValue(rangeVal as! AXValue, .cfRange, &range) {
                    return range.length > 0
                }
            }
            var textRef: CFTypeRef?
            if AXUIElementCopyAttributeValue(el, kAXSelectedTextAttribute as CFString, &textRef) == .success,
               let selected = textRef as? String
            {
                return !selected.isEmpty
            }
        }
        return maybeHasSelection
    }

    /// Cmd+Shift+D and Cmd+Shift+O always work; the other presets follow the settings page.
    private func translateCommand(_ hotkeys: TranslateHotkeys, keyCode: CGKeyCode, mods: CGEventFlags) -> Command? {
        if mods == [.maskCommand, .maskShift] {
            if keyCode == kKeyCodeD { return .translateSelection }
            if keyCode == kKeyCodeO { return .translateScreenRegion }
            return nil
        }
        if matchesLetterHotkey(hotkeys.selection, keyCode: keyCode, mods: mods) { return .translateSelection }
        if matchesLetterHotkey(hotkeys.ocr, keyCode: keyCode, mods: mods) { return .translateScreenRegion }
        if matchesLetterHotkey(hotkeys.panel, keyCode: keyCode, mods: mods) { return .openTranslate }
        return nil
    }

    private func matchesLetterHotkey(_ hotkey: String, keyCode: CGKeyCode, mods: CGEventFlags) -> Bool {
        matchesCustomHotkey(hotkey, keyCode: keyCode, mods: mods)
    }

    private func matchesSearchHotkey(_ hotkey: String, keyCode: CGKeyCode, mods: CGEventFlags) -> Bool {
        matchesCustomHotkey(hotkey, keyCode: keyCode, mods: mods)
    }

    private func matchesExtraHotkey(_ hotkey: String, keyCode: CGKeyCode, mods: CGEventFlags) -> Bool {
        matchesCustomHotkey(hotkey, keyCode: keyCode, mods: mods)
    }

    /// Pure, thread-safe ANSI keycode fallback used ONLY when remote desktop clients inject
    /// synthetic CGEvents with an empty unicode string. Never calls TIS APIs off the main thread.
    private static func ansiKeyCodeToScalar(_ keyCode: CGKeyCode, shift: Bool, caps: Bool) -> UnicodeScalar? {
        let letters: [CGKeyCode: (String, String)] = [
            0x00: ("a", "A"), 0x0B: ("b", "B"), 0x08: ("c", "C"), 0x02: ("d", "D"), 0x0E: ("e", "E"),
            0x03: ("f", "F"), 0x05: ("g", "G"), 0x04: ("h", "H"), 0x22: ("i", "I"), 0x26: ("j", "J"),
            0x28: ("k", "K"), 0x25: ("l", "L"), 0x2E: ("m", "M"), 0x2D: ("n", "N"), 0x1F: ("o", "O"),
            0x23: ("p", "P"), 0x0C: ("q", "Q"), 0x0F: ("r", "R"), 0x01: ("s", "S"), 0x11: ("t", "T"),
            0x20: ("u", "U"), 0x09: ("v", "V"), 0x0D: ("w", "W"), 0x07: ("x", "X"), 0x10: ("y", "Y"),
            0x06: ("z", "Z"),
        ]
        if let (lo, hi) = letters[keyCode] {
            return (shift != caps ? hi : lo).unicodeScalars.first
        }
        let others: [CGKeyCode: (String, String)] = [
            0x12: ("1", "!"), 0x13: ("2", "@"), 0x14: ("3", "#"), 0x15: ("4", "$"), 0x17: ("5", "%"),
            0x16: ("6", "^"), 0x1A: ("7", "&"), 0x1C: ("8", "*"), 0x19: ("9", "("), 0x1D: ("0", ")"),
            0x1B: ("-", "_"), 0x18: ("=", "+"), 0x21: ("[", "{"), 0x1E: ("]", "}"), 0x2A: ("\\", "|"),
            0x29: (";", ":"), 0x27: ("'", "\""), 0x2B: (",", "<"), 0x2F: (".", ">"), 0x2C: ("/", "?"),
            0x32: ("`", "~"),
        ]
        if let (normal, shifted) = others[keyCode] {
            return (shift ? shifted : normal).unicodeScalars.first
        }
        return nil
    }

    private func singleScalar(of event: CGEvent) -> UnicodeScalar? {
        var chars = [UniChar](repeating: 0, count: 4)
        var actualLength = 0
        event.keyboardGetUnicodeString(
            maxStringLength: chars.count,
            actualStringLength: &actualLength,
            unicodeString: &chars
        )
        if actualLength > 0 {
            let scalars = String(utf16CodeUnits: chars, count: actualLength).unicodeScalars
            if scalars.count == 1 { return scalars.first }
        }
        let mods = event.flags.intersection([.maskCommand, .maskControl, .maskAlternate])
        guard mods.isEmpty else { return nil }
        let keyCode = CGKeyCode(event.getIntegerValueField(.keyboardEventKeycode))
        return Self.ansiKeyCodeToScalar(
            keyCode,
            shift: event.flags.contains(.maskShift),
            caps: event.flags.contains(.maskAlphaShift)
        )
    }

    // MARK: - Synthetic events

    /// Posts a key press. Inside the tap callback, `proxy` places it right before the next key the
    /// user typed; posting through the system queue could land after that key and scramble letters.
    private func post(
        keyCode: CGKeyCode, flags: CGEventFlags, proxy: CGEventTapProxy?, text: [UniChar] = []
    ) {
        // A private source does not inherit the keys that are physically held down.
        let source = CGEventSource(stateID: .privateState)
        for keyDown in [true, false] {
            guard let event = CGEvent(keyboardEventSource: source, virtualKey: keyCode, keyDown: keyDown) else {
                continue
            }
            event.flags = flags
            event.setIntegerValueField(.eventSourceUserData, value: kZGoEventMarker)
            event.setIntegerValueField(.keyboardEventAutorepeat, value: 0)
            if !text.isEmpty {
                event.keyboardSetUnicodeString(stringLength: text.count, unicodeString: text)
            }
            if let proxy = proxy {
                event.tapPostEvent(proxy)
            } else {
                event.post(tap: .cgSessionEventTap)
            }
        }
    }

    private func emitReplacement(
        backspaces: Int, text: String, proxy: CGEventTapProxy?, config: Settings? = nil
    ) {
        for _ in 0..<backspaces {
            post(keyCode: kKeyCodeBackspace, flags: [], proxy: proxy)
        }
        guard !text.isEmpty else { return }

        // Pace backspace-to-insert gap inside terminals/IDEs to avoid reordered characters.
        let config = config ?? settings.current
        if backspaces > 0, config.profile == ZGO_PROFILE_CODE_TERMINAL.rawValue, config.terminalPaceMs > 0 {
            usleep(useconds_t(min(config.terminalPaceMs, 15) * 1000))
        }

        // Web-based terminals treat a key that carries several characters as input method composition
        // and guess the change from their text box, which can delete one letter too many ("sửa" became
        // "ửa"). One character per key takes the ordinary typing path everywhere.
        if text.utf16.count <= kMaxTypedUnits {
            for character in text {
                post(keyCode: kInsertKeyCode, flags: [], proxy: proxy, text: Array(String(character).utf16))
            }
            return
        }

        let units = Array(text.utf16)
        var start = 0
        while start < units.count {
            var end = min(start + kMaxUTF16Chunk, units.count)
            // Never separate the two halves of a surrogate pair.
            if end < units.count, UTF16.isLeadSurrogate(units[end - 1]) { end -= 1 }
            post(keyCode: kInsertKeyCode, flags: [], proxy: proxy, text: Array(units[start..<end]))
            start = end
        }
    }
}
