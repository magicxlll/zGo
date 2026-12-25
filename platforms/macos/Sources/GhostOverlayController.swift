import AppKit
import ApplicationServices
import Foundation
import ZGoFFI

/// Borderless, non-activating floating pill anchored next to the active caret for inline ghost completion.
///
/// Prediction and caret lookup run on a private queue after typing pauses, so they never delay a
/// key. A suggestion counts as visible only once the panel shows it for the current text.
final class GhostOverlayController {
    private var panel: NSPanel?
    private let containerView = NSView()
    private let suffixLabel = NSTextField(labelWithString: "")
    private let pillContainer = NSView()
    private let pillLabel = NSTextField(labelWithString: "Tab")

    private struct Suggestion {
        let json: String
        let suffix: String

        init?(json: String?) {
            guard let json = json,
                  let suffix = jsonObject(json)?["suffix"] as? String, !suffix.isEmpty
            else { return nil }
            self.json = json
            self.suffix = suffix
        }
    }

    private struct State {
        /// Incremented by every key that changes or dismisses the suggestion.
        var generation: UInt64 = 0
        var visible: Suggestion?
        var panelShown = false
    }

    private static let typingPause: TimeInterval = 0.065

    /// Predicts the completion of a line. Called on the ghost queue.
    var predict: ((String) -> String?)?
    /// Reports whether a suggestion the user saw was accepted or typed over. Called on any thread.
    var onOutcome: ((String, Bool) -> Void)?

    private let state = Protected(State())
    private let frontmostPid = Protected<pid_t>(0)
    private let queue = DispatchQueue(label: "dev.zgo.ghost", qos: .userInitiated)

    private var currentTheme: String = "system"

    init() {
        setupPanel()
    }

    private func setupPanel() {
        let p = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 120, height: 24),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
        p.level = .statusBar
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.ignoresMouseEvents = true
        p.hidesOnDeactivate = false
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        p.isMovable = false

        containerView.wantsLayer = true
        containerView.layer?.cornerRadius = 6
        containerView.layer?.borderWidth = 1

        suffixLabel.font = NSFont.systemFont(ofSize: 12.5, weight: .regular)
        suffixLabel.lineBreakMode = .byTruncatingTail
        suffixLabel.maximumNumberOfLines = 1
        suffixLabel.isBezeled = false
        suffixLabel.isEditable = false
        suffixLabel.isSelectable = false
        suffixLabel.drawsBackground = false

        pillContainer.wantsLayer = true
        pillContainer.layer?.cornerRadius = 4
        pillContainer.layer?.borderWidth = 1

        pillLabel.font = NSFont.monospacedSystemFont(ofSize: 10.5, weight: .medium)
        pillLabel.alignment = .center
        pillLabel.isBezeled = false
        pillLabel.isEditable = false
        pillLabel.isSelectable = false
        pillLabel.drawsBackground = false

        pillContainer.addSubview(pillLabel)
        containerView.addSubview(suffixLabel)
        containerView.addSubview(pillContainer)
        p.contentView = containerView

        self.panel = p
        applyTheme(currentTheme)
    }

    func applyTheme(_ theme: String) {
        currentTheme = theme
        let isDark: Bool
        switch theme {
        case "dark":
            isDark = true
        case "light":
            isDark = false
        default:
            let match = NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua])
            isDark = (match == .darkAqua)
        }

        if isDark {
            containerView.layer?.backgroundColor = NSColor(srgbRed: 0x1A / 255.0, green: 0x1A / 255.0, blue: 0x17 / 255.0, alpha: 0.96).cgColor
            containerView.layer?.borderColor = NSColor(srgbRed: 0x2E / 255.0, green: 0x2E / 255.0, blue: 0x29 / 255.0, alpha: 1.0).cgColor
            suffixLabel.textColor = NSColor(srgbRed: 0xA3 / 255.0, green: 0xA1 / 255.0, blue: 0x98 / 255.0, alpha: 1.0)
            pillContainer.layer?.backgroundColor = NSColor(srgbRed: 0x23 / 255.0, green: 0x23 / 255.0, blue: 0x1F / 255.0, alpha: 1.0).cgColor
            pillContainer.layer?.borderColor = NSColor(srgbRed: 0x42 / 255.0, green: 0x42 / 255.0, blue: 0x3B / 255.0, alpha: 1.0).cgColor
            pillLabel.textColor = NSColor(srgbRed: 0xF2 / 255.0, green: 0xF1 / 255.0, blue: 0xEC / 255.0, alpha: 1.0)
        } else {
            containerView.layer?.backgroundColor = NSColor(srgbRed: 1.0, green: 1.0, blue: 1.0, alpha: 0.96).cgColor
            containerView.layer?.borderColor = NSColor(srgbRed: 0xE4 / 255.0, green: 0xE2 / 255.0, blue: 0xDA / 255.0, alpha: 1.0).cgColor
            suffixLabel.textColor = NSColor(srgbRed: 0x5F / 255.0, green: 0x5E / 255.0, blue: 0x58 / 255.0, alpha: 1.0)
            pillContainer.layer?.backgroundColor = NSColor(srgbRed: 0xEF / 255.0, green: 0xED / 255.0, blue: 0xE8 / 255.0, alpha: 1.0).cgColor
            pillContainer.layer?.borderColor = NSColor(srgbRed: 0xCE / 255.0, green: 0xCB / 255.0, blue: 0xC0 / 255.0, alpha: 1.0).cgColor
            pillLabel.textColor = NSColor(srgbRed: 0x16 / 255.0, green: 0x16 / 255.0, blue: 0x14 / 255.0, alpha: 1.0)
        }
    }

    // MARK: - Any thread

    /// Reacts to a change of the text before the caret. `typed` is the character that was typed
    /// unchanged, or nil when the word was rewritten.
    func lineChanged(_ line: String, typed: UnicodeScalar?) {
        let shown = invalidate()
        if let shown = shown, let typed = typed {
            if let rest = Suggestion(json: takeZgoString(zgo_ghost_shrink_json(shown.json, String(typed)))) {
                keepShowing(rest)
                return
            }
            onOutcome?(shown.json, false)
        }
        hidePanel()

        let generation = state.withLock { $0.generation }
        queue.asyncAfter(deadline: .now() + Self.typingPause) { [weak self] in
            guard let self = self, self.isCurrent(generation),
                  let suggestion = Suggestion(json: self.predict?(line)),
                  self.isCurrent(generation), let caret = self.queryFocusedCaretRect()
            else { return }
            DispatchQueue.main.async { self.present(suggestion, caret: caret, generation: generation) }
        }
    }

    func dismiss() {
        invalidate()
        hidePanel()
    }

    /// Names the application the user types into.
    func follow(pid: pid_t) {
        frontmostPid.withLock { $0 = pid }
    }

    /// Takes the suggestion the user can see, if any, and hides it.
    func takeVisible() -> String? {
        guard state.withLock({ $0.visible != nil }) else { return nil }
        let shown = invalidate()
        hidePanel()
        return shown?.json
    }

    /// Like `takeVisible`, but returns only the next word of the suggestion.
    func takeFirstWord() -> String? {
        takeVisible().flatMap { takeZgoString(zgo_ghost_first_word_json($0)) }
    }

    func accepted(_ suggestionJSON: String) {
        onOutcome?(suggestionJSON, true)
    }

    private func isCurrent(_ generation: UInt64) -> Bool {
        state.withLock { $0.generation == generation }
    }

    /// Starts a new generation and returns what was visible until now.
    @discardableResult
    private func invalidate() -> Suggestion? {
        state.withLock { state in
            let shown = state.visible
            state.generation += 1
            state.visible = nil
            return shown
        }
    }

    private func hidePanel() {
        guard state.withLock({ $0.panelShown }) else { return }
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            let hide: Bool = self.state.withLock {
                guard $0.visible == nil else { return false }
                $0.panelShown = false
                return true
            }
            if hide { self.panel?.orderOut(nil) }
        }
    }

    /// Shortens the visible suggestion in place and follows the caret.
    private func keepShowing(_ rest: Suggestion) {
        let generation: UInt64 = state.withLock {
            $0.visible = rest
            return $0.generation
        }
        // Give the application a moment to insert the character and move its caret.
        queue.asyncAfter(deadline: .now() + 0.015) { [weak self] in
            guard let self = self, self.isCurrent(generation) else { return }
            let caret = self.queryFocusedCaretRect()
            DispatchQueue.main.async {
                if let caret = caret {
                    self.present(rest, caret: caret, generation: generation)
                } else if self.isCurrent(generation) {
                    self.dismiss()
                }
            }
        }
    }

    // MARK: - Main thread

    private func present(_ suggestion: Suggestion, caret: CGRect, generation: UInt64) {
        guard isCurrent(generation) else { return }
        guard let caretFrame = appKitFrame(caret) else {
            dismiss()
            return
        }
        let trimmed = suggestion.suffix.replacingOccurrences(of: "\n", with: " ")
        let theme = currentTheme

        applyTheme(theme)
        suffixLabel.stringValue = trimmed
        pillLabel.stringValue = "Tab"

        let maxSuffixWidth: CGFloat = 220
        let suffixSize = suffixLabel.sizeThatFits(NSSize(width: maxSuffixWidth, height: 20))
        let suffixWidth = min(maxSuffixWidth, ceil(suffixSize.width))
        let pillTextSize = pillLabel.sizeThatFits(NSSize(width: 48, height: 16))
        let pillWidth = ceil(pillTextSize.width) + 10
        let pillHeight: CGFloat = 16

        let padX: CGFloat = 7
        let gap: CGFloat = 6
        let height: CGFloat = 24
        let width = padX + suffixWidth + gap + pillWidth + padX

        containerView.frame = NSRect(x: 0, y: 0, width: width, height: height)
        suffixLabel.frame = NSRect(
            x: padX,
            y: round((height - suffixSize.height) / 2),
            width: suffixWidth,
            height: ceil(suffixSize.height)
        )
        pillContainer.frame = NSRect(
            x: padX + suffixWidth + gap,
            y: round((height - pillHeight) / 2),
            width: pillWidth,
            height: pillHeight
        )
        pillLabel.frame = NSRect(
            x: 0,
            y: round((pillHeight - pillTextSize.height) / 2) - 0.5,
            width: pillWidth,
            height: ceil(pillTextSize.height)
        )

        var originX = caretFrame.maxX + 4
        var originY = caretFrame.midY - (height / 2)

        if let targetScreen = screenContaining(point: NSPoint(x: caretFrame.midX, y: caretFrame.midY)) ?? NSScreen.main {
            let visible = targetScreen.visibleFrame
            if originX + width > visible.maxX - 6 {
                originX = max(visible.minX + 6, visible.maxX - width - 6)
            }
            if originX < visible.minX + 6 {
                originX = visible.minX + 6
            }
            if originY + height > visible.maxY - 6 {
                originY = visible.maxY - height - 6
            }
            if originY < visible.minY + 6 {
                originY = visible.minY + 6
            }
        }

        panel?.setFrame(NSRect(x: originX, y: originY, width: width, height: height), display: true)
        // From here on Tab accepts the suggestion, unless the user typed on in the meantime.
        let stillCurrent: Bool = state.withLock {
            guard $0.generation == generation else { return false }
            $0.visible = suggestion
            $0.panelShown = true
            return true
        }
        if stillCurrent { panel?.orderFrontRegardless() }
    }

    // MARK: - Accessibility caret lookup

    /// Returns the caret in Quartz global coordinates.
    private func queryFocusedCaretRect() -> CGRect? {
        guard AXIsProcessTrusted() else { return nil }
        // Browsers may refuse the system-wide question and still answer when asked directly.
        let sources = [AXUIElementCreateSystemWide(), AXUIElementCreateApplication(frontmostPid.current)]
        var focusedValue: CFTypeRef?
        for source in sources where focusedValue == nil {
            AXUIElementSetMessagingTimeout(source, 0.1)
            AXUIElementCopyAttributeValue(source, kAXFocusedUIElementAttribute as CFString, &focusedValue)
        }
        guard let focusedRaw = focusedValue, CFGetTypeID(focusedRaw) == AXUIElementGetTypeID() else {
            return nil
        }
        let focusedElement = focusedRaw as! AXUIElement
        AXUIElementSetMessagingTimeout(focusedElement, 0.1)

        return Self.caretRect(of: focusedElement) ?? Self.spotBelow(focusedElement)
    }

    private static func caretRect(of field: AXUIElement) -> CGRect? {
        var rangeValue: CFTypeRef?
        let rangeErr = AXUIElementCopyAttributeValue(
            field,
            kAXSelectedTextRangeAttribute as CFString,
            &rangeValue
        )
        guard rangeErr == .success, let rangeRaw = rangeValue else {
            return nil
        }

        var boundsValue: CFTypeRef?
        let boundsErr = AXUIElementCopyParameterizedAttributeValue(
            field,
            kAXBoundsForRangeParameterizedAttribute as CFString,
            rangeRaw,
            &boundsValue
        )
        guard boundsErr == .success, let boundsRaw = boundsValue else {
            return nil
        }
        guard CFGetTypeID(boundsRaw) == AXValueGetTypeID() else {
            return nil
        }

        var axRect = CGRect.zero
        let ok = AXValueGetValue(boundsRaw as! AXValue, .cgRect, &axRect)
        guard ok else { return nil }

        guard axRect.origin.x.isFinite,
              axRect.origin.y.isFinite,
              axRect.size.width.isFinite,
              axRect.size.height.isFinite,
              axRect.size.width >= 0,
              axRect.size.height > 0,
              axRect.size.height <= 120
        else {
            return nil
        }
        return axRect
    }

    /// Where the suggestion goes when an application tells the frame of a field but not the caret,
    /// as browsers do unless a screen reader is running: just below the start of the field.
    private static func spotBelow(_ field: AXUIElement) -> CGRect? {
        var role: CFTypeRef?
        AXUIElementCopyAttributeValue(field, kAXRoleAttribute as CFString, &role)
        guard let name = role as? String,
              [kAXTextFieldRole, kAXTextAreaRole, kAXComboBoxRole].contains(name)
        else { return nil }
        var value: CFTypeRef?
        var frame = CGRect.zero
        guard AXUIElementCopyAttributeValue(field, "AXFrame" as CFString, &value) == .success,
              let raw = value, CFGetTypeID(raw) == AXValueGetTypeID(),
              AXValueGetValue(raw as! AXValue, .cgRect, &frame),
              frame.width > 0, frame.height > 0, frame.maxX.isFinite, frame.maxY.isFinite
        else { return nil }
        return CGRect(x: frame.minX, y: frame.maxY + 6, width: 0, height: 16)
    }

    private func appKitFrame(_ axRect: CGRect) -> NSRect? {
        // Convert Quartz global coordinates (origin at primary screen top-left) to AppKit coordinates.
        let primaryMaxY = NSScreen.screens.first?.frame.maxY ?? NSScreen.main?.frame.maxY ?? 0
        let appKitRect = NSRect(
            x: axRect.origin.x,
            y: primaryMaxY - axRect.origin.y - axRect.size.height,
            width: max(1, axRect.size.width),
            height: axRect.size.height
        )

        let center = NSPoint(x: appKitRect.midX, y: appKitRect.midY)
        guard screenContaining(point: center) != nil else {
            return nil
        }

        return appKitRect
    }

    private func screenContaining(point: NSPoint) -> NSScreen? {
        for screen in NSScreen.screens where screen.frame.contains(point) {
            return screen
        }
        return nil
    }
}
