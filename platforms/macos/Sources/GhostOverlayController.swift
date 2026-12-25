import AppKit
import ApplicationServices
import Foundation

/// Borderless, non-activating floating pill anchored next to the active caret for inline ghost completion.
final class GhostOverlayController {
    private var panel: NSPanel?
    private let containerView = NSView()
    private let suffixLabel = NSTextField(labelWithString: "")
    private let pillContainer = NSView()
    private let pillLabel = NSTextField(labelWithString: "Tab")

    private(set) var isVisible: Bool = false
    private(set) var activeSuggestionJSON: String?
    private(set) var activeSuffix: String?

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

    func show(suffix: String, suggestionJSON: String, theme: String) {
        let trimmed = suffix.replacingOccurrences(of: "\n", with: " ")
        guard !trimmed.isEmpty, AXIsProcessTrusted() else {
            hide()
            return
        }

        guard let caretFrame = queryFocusedCaretRect() else {
            hide()
            return
        }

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

        activeSuggestionJSON = suggestionJSON
        activeSuffix = suffix
        isVisible = true

        panel?.setFrame(NSRect(x: originX, y: originY, width: width, height: height), display: true)
        panel?.orderFrontRegardless()
    }

    func hide() {
        guard isVisible || activeSuggestionJSON != nil else { return }
        isVisible = false
        activeSuggestionJSON = nil
        activeSuffix = nil
        panel?.orderOut(nil)
    }

    func consumeActiveSuggestion() -> String? {
        guard isVisible, let json = activeSuggestionJSON else {
            return nil
        }
        hide()
        return json
    }

    // MARK: - Accessibility caret lookup

    private func queryFocusedCaretRect() -> NSRect? {
        let systemWide = AXUIElementCreateSystemWide()
        AXUIElementSetMessagingTimeout(systemWide, 0.1)

        var focusedValue: CFTypeRef?
        let focusErr = AXUIElementCopyAttributeValue(
            systemWide,
            kAXFocusedUIElementAttribute as CFString,
            &focusedValue
        )
        guard focusErr == .success, let focusedRaw = focusedValue else {
            return nil
        }
        let focusedElement = focusedRaw as! AXUIElement
        AXUIElementSetMessagingTimeout(focusedElement, 0.1)

        var rangeValue: CFTypeRef?
        let rangeErr = AXUIElementCopyAttributeValue(
            focusedElement,
            kAXSelectedTextRangeAttribute as CFString,
            &rangeValue
        )
        guard rangeErr == .success, let rangeRaw = rangeValue else {
            return nil
        }

        var boundsValue: CFTypeRef?
        let boundsErr = AXUIElementCopyParameterizedAttributeValue(
            focusedElement,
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
