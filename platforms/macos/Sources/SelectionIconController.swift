import AppKit
import ApplicationServices
import Foundation

/// Floating non-activating zGo quick-translate icon anchored cleanly outside selected text.
final class SelectionIconController {
    private final class IconButtonView: NSView {
        var isDark = false
        var isHovered = false
        var onClick: (() -> Void)?
        var onHoverChange: ((Bool) -> Void)?

        private var trackingArea: NSTrackingArea?

        override func updateTrackingAreas() {
            super.updateTrackingAreas()
            if let existing = trackingArea {
                removeTrackingArea(existing)
            }
            let area = NSTrackingArea(
                rect: bounds,
                options: [.mouseEnteredAndExited, .activeAlways, .cursorUpdate],
                owner: self,
                userInfo: nil
            )
            addTrackingArea(area)
            trackingArea = area
        }

        override func cursorUpdate(with event: NSEvent) {
            NSCursor.pointingHand.set()
        }

        override func mouseEntered(with event: NSEvent) {
            isHovered = true
            needsDisplay = true
            onHoverChange?(true)
        }

        override func mouseExited(with event: NSEvent) {
            isHovered = false
            needsDisplay = true
            onHoverChange?(false)
        }

        override func mouseUp(with event: NSEvent) {
            if bounds.contains(convert(event.locationInWindow, from: nil)) {
                onClick?()
            }
        }

        override func draw(_ dirtyRect: NSRect) {
            let bg: NSColor
            let border: NSColor
            let stroke: NSColor
            if isDark {
                bg = isHovered
                    ? NSColor(srgbRed: 0x1E / 255.0, green: 0x3E / 255.0, blue: 0x36 / 255.0, alpha: 0.98)
                    : NSColor(srgbRed: 0x17 / 255.0, green: 0x30 / 255.0, blue: 0x2A / 255.0, alpha: 0.96)
                border = isHovered
                    ? NSColor(srgbRed: 0x5E / 255.0, green: 0xC7 / 255.0, blue: 0xAE / 255.0, alpha: 0.95)
                    : NSColor(srgbRed: 0x45 / 255.0, green: 0xB5 / 255.0, blue: 0x9B / 255.0, alpha: 0.65)
                stroke = NSColor(srgbRed: 0x45 / 255.0, green: 0xB5 / 255.0, blue: 0x9B / 255.0, alpha: 1.0)
            } else {
                bg = isHovered
                    ? NSColor(srgbRed: 0x17 / 255.0, green: 0x5B / 255.0, blue: 0x4C / 255.0, alpha: 0.98)
                    : NSColor(srgbRed: 0x1B / 255.0, green: 0x6B / 255.0, blue: 0x5A / 255.0, alpha: 0.96)
                border = isHovered
                    ? NSColor(srgbRed: 0xF7 / 255.0, green: 0xF6 / 255.0, blue: 0xF3 / 255.0, alpha: 0.72)
                    : NSColor(srgbRed: 0x2D / 255.0, green: 0x82 / 255.0, blue: 0x70 / 255.0, alpha: 0.85)
                stroke = NSColor(srgbRed: 0xF7 / 255.0, green: 0xF6 / 255.0, blue: 0xF3 / 255.0, alpha: 1.0)
            }

            let rect = bounds.insetBy(dx: 0.5, dy: 0.5)
            let pill = NSBezierPath(roundedRect: rect, xRadius: 8, yRadius: 8)
            bg.setFill()
            pill.fill()
            border.setStroke()
            pill.lineWidth = 1.0
            pill.stroke()

            // Official zGo geometric folded-ribbon mark (64×64 coordinates, Y flipped for AppKit).
            let pts: [(CGFloat, CGFloat)] = [
                (42.4, 17.6), (32.0, 10.6), (16.8, 20.8), (11.8, 34.8),
                (32.0, 49.4), (52.2, 34.8), (46.6, 22.2), (32.0, 32.4),
                (32.0, 16.8), (20.2, 24.8), (28.4, 30.2),
            ]
            let scale = min(bounds.width, bounds.height) * 0.80 / 64.0
            let ox = bounds.midX
            let oy = bounds.midY
            let mark = NSBezierPath()
            for (idx, p) in pts.enumerated() {
                let pt = NSPoint(x: ox + (p.0 - 32.0) * scale, y: oy - (p.1 - 30.0) * scale)
                if idx == 0 { mark.move(to: pt) } else { mark.line(to: pt) }
            }
            mark.lineCapStyle = .round
            mark.lineJoinStyle = .round
            mark.lineWidth = max(1.75, 3.6 * scale * 0.92)
            stroke.setStroke()
            mark.stroke()
        }
    }

    private static let iconSize: CGFloat = 28.0
    private static let debounceDelay: TimeInterval = 0.11
    private static let autoHideDelay: TimeInterval = 5.0

    private var panel: NSPanel?
    private let iconView = IconButtonView(frame: NSRect(x: 0, y: 0, width: iconSize, height: iconSize))
    private let queue = DispatchQueue(label: "dev.zgo.selicon", qos: .userInteractive)
    private let generation = Protected<UInt64>(0)
    private let visibleQuartzFrame = Protected<CGRect?>(nil)
    private let cachedText = Protected<String?>(nil)
    private var autoHideWorkItem: DispatchWorkItem?
    private var currentTheme = "system"
    private var isHovered = false

    var onTranslateText: ((String) -> Void)?
    var onTranslateSelection: (() -> Void)?

    init() {
        setupPanel()
    }

    private func setupPanel() {
        let p = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: Self.iconSize, height: Self.iconSize),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: true
        )
        p.level = .floating
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.ignoresMouseEvents = false
        p.hidesOnDeactivate = false
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .transient]
        p.isMovable = false
        p.contentView = iconView

        iconView.onClick = { [weak self] in
            self?.handleIconClick()
        }
        iconView.onHoverChange = { [weak self] hovered in
            guard let self = self else { return }
            self.isHovered = hovered
            if hovered {
                self.autoHideWorkItem?.cancel()
                self.autoHideWorkItem = nil
            } else if self.visibleQuartzFrame.current != nil {
                self.scheduleAutoHide()
            }
        }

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
            isDark = NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        }
        iconView.isDark = isDark
        iconView.needsDisplay = true
    }

    /// Thread-safe hit test in Quartz global coordinates for `KeyboardTap`.
    func containsQuartzPoint(_ pt: CGPoint) -> Bool {
        guard let frame = visibleQuartzFrame.current else { return false }
        return frame.insetBy(dx: -2, dy: -2).contains(pt)
    }

    func dismiss() {
        generation.withLock { $0 += 1 }
        visibleQuartzFrame.withLock { $0 = nil }
        cachedText.withLock { $0 = nil }
        DispatchQueue.main.async { [weak self] in
            self?.autoHideWorkItem?.cancel()
            self?.autoHideWorkItem = nil
            self?.isHovered = false
            self?.iconView.isHovered = false
            self?.panel?.orderOut(nil)
        }
    }

    func scheduleCandidate(down: CGPoint, up: CGPoint, pid: pid_t, enabled: Bool, privateMode: Bool) {
        let gen: UInt64 = generation.withLock {
            $0 += 1
            return $0
        }
        guard enabled, !privateMode else {
            dismiss()
            return
        }

        queue.asyncAfter(deadline: .now() + Self.debounceDelay) { [weak self] in
            guard let self = self, self.isCurrent(gen) else { return }
            guard let frontApp = NSWorkspace.shared.frontmostApplication,
                  frontApp.bundleIdentifier != Bundle.main.bundleIdentifier,
                  pid == 0 || frontApp.processIdentifier == pid
            else {
                self.dismiss()
                return
            }

            let targetPid = frontApp.processIdentifier
            let result = self.inspectSelection(pid: targetPid, up: up)
            guard self.isCurrent(gen) else { return }
            guard let (text, selRect) = result else {
                self.dismiss()
                return
            }

            self.cachedText.withLock { $0 = text }
            DispatchQueue.main.async {
                guard self.isCurrent(gen) else { return }
                self.present(down: down, up: up, selRect: selRect)
            }
        }
    }

    private func isCurrent(_ gen: UInt64) -> Bool {
        generation.withLock { $0 == gen }
    }

    private func handleIconClick() {
        let text = cachedText.withLock { val -> String? in
            let t = val
            val = nil
            return t
        }
        dismiss()
        if let text = text, !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
            onTranslateText?(text)
        } else {
            onTranslateSelection?()
        }
    }

    /// Queries AX for active selection text & bounding rect in Quartz global coordinates.
    private func inspectSelection(pid: pid_t, up: CGPoint) -> (String?, CGRect?)? {
        guard AXIsProcessTrusted() else { return (nil, nil) }

        let appEl = AXUIElementCreateApplication(pid)
        AXUIElementSetMessagingTimeout(appEl, 0.08)

        // Skip titlebar drags when the frontmost window frame is exposed.
        var winRef: CFTypeRef?
        if AXUIElementCopyAttributeValue(appEl, kAXFocusedWindowAttribute as CFString, &winRef) == .success,
           let wRaw = winRef, CFGetTypeID(wRaw) == AXUIElementGetTypeID()
        {
            let winEl = wRaw as! AXUIElement
            AXUIElementSetMessagingTimeout(winEl, 0.08)
            var frameRef: CFTypeRef?
            var winFrame = CGRect.zero
            if AXUIElementCopyAttributeValue(winEl, "AXFrame" as CFString, &frameRef) == .success,
               let fRaw = frameRef, CFGetTypeID(fRaw) == AXValueGetTypeID(),
               AXValueGetValue(fRaw as! AXValue, .cgRect, &winFrame),
               winFrame.height > 40, up.y <= winFrame.minY + 28
            {
                return nil
            }
        }

        let sources = [AXUIElementCreateSystemWide(), appEl]
        var focusedRef: CFTypeRef?
        for src in sources where focusedRef == nil {
            AXUIElementSetMessagingTimeout(src, 0.08)
            AXUIElementCopyAttributeValue(src, kAXFocusedUIElementAttribute as CFString, &focusedRef)
        }
        guard let fRaw = focusedRef, CFGetTypeID(fRaw) == AXUIElementGetTypeID() else {
            return (nil, nil)
        }
        let el = fRaw as! AXUIElement
        AXUIElementSetMessagingTimeout(el, 0.08)

        // Never show over secure/password fields.
        var subroleRef: CFTypeRef?
        AXUIElementCopyAttributeValue(el, kAXSubroleAttribute as CFString, &subroleRef)
        if let sub = subroleRef as? String, sub == "AXSecureTextField" {
            return nil
        }

        // Check selected text if exposed by the app.
        var selRef: CFTypeRef?
        let selErr = AXUIElementCopyAttributeValue(el, kAXSelectedTextAttribute as CFString, &selRef)
        if selErr == .success, let selText = selRef as? String {
            let trimmed = selText.trimmingCharacters(in: .whitespacesAndNewlines)
            if trimmed.isEmpty {
                let bundleId = NSWorkspace.shared.frontmostApplication?.bundleIdentifier ?? ""
                let isBrowser = bundleId.contains("chrome") || bundleId.contains("safari")
                    || bundleId.contains("firefox") || bundleId.contains("arc")
                    || bundleId.contains("edge") || bundleId.contains("brave")
                    || bundleId.contains("electron")
                return isBrowser ? (nil, nil) : nil
            }
            var rangeRef: CFTypeRef?
            var selRect: CGRect?
            if AXUIElementCopyAttributeValue(el, kAXSelectedTextRangeAttribute as CFString, &rangeRef) == .success,
               let rRaw = rangeRef, CFGetTypeID(rRaw) == AXValueGetTypeID()
            {
                var boundsRef: CFTypeRef?
                if AXUIElementCopyParameterizedAttributeValue(
                    el,
                    kAXBoundsForRangeParameterizedAttribute as CFString,
                    rRaw,
                    &boundsRef
                ) == .success,
                   let bRaw = boundsRef, CFGetTypeID(bRaw) == AXValueGetTypeID()
                {
                    var rect = CGRect.zero
                    if AXValueGetValue(bRaw as! AXValue, .cgRect, &rect),
                       rect.width > 0, rect.height > 0,
                       rect.origin.x.isFinite, rect.origin.y.isFinite
                    {
                        selRect = rect
                    }
                }
            }
            return (String(selText.prefix(2048)), selRect)
        }

        return (nil, nil)
    }

    private func present(down: CGPoint, up: CGPoint, selRect: CGRect?) {
        let size = Self.iconSize
        let gap: CGFloat = 8.0
        let sideGap: CGFloat = 10.0
        let protected = selRect ?? CGRect(
            x: min(down.x, up.x),
            y: min(down.y, up.y) - 14.0,
            width: max(1.0, abs(up.x - down.x)),
            height: abs(up.y - down.y) + 28.0
        )

        let preferBelow = up.y >= down.y
        var qx = up.x + 6.0
        var qy = preferBelow ? (protected.maxY + gap) : (protected.minY - size - gap)

        let primaryMaxY = NSScreen.screens.first?.frame.maxY ?? NSScreen.main?.frame.maxY ?? 0
        let probePt = NSPoint(x: up.x, y: primaryMaxY - up.y)
        let screen = NSScreen.screens.first { $0.frame.contains(probePt) } ?? NSScreen.main

        if let vf = screen?.visibleFrame {
            // Convert visibleFrame to Quartz global coordinates for consistent anti-overlap checks.
            let qMinX = vf.minX
            let qMaxX = vf.maxX
            let qMinY = primaryMaxY - vf.maxY
            let qMaxY = primaryMaxY - vf.minY
            let margin: CGFloat = 8.0

            let belowY = protected.maxY + gap
            let aboveY = protected.minY - size - gap
            let fitsBelow = (belowY + size) <= (qMaxY - margin)
            let fitsAbove = aboveY >= (qMinY + margin)

            if preferBelow {
                if fitsBelow {
                    qy = belowY
                } else if fitsAbove {
                    qy = aboveY
                } else {
                    qx = (protected.maxX + sideGap + size <= qMaxX - margin)
                        ? (protected.maxX + sideGap)
                        : (protected.minX - size - sideGap)
                    qy = min(max(up.y, qMinY + margin), qMaxY - size - margin)
                }
            } else {
                if fitsAbove {
                    qy = aboveY
                } else if fitsBelow {
                    qy = belowY
                } else {
                    qx = (protected.maxX + sideGap + size <= qMaxX - margin)
                        ? (protected.maxX + sideGap)
                        : (protected.minX - size - sideGap)
                    qy = min(max(up.y, qMinY + margin), qMaxY - size - margin)
                }
            }

            qx = min(max(qx, qMinX + margin), qMaxX - size - margin)
            qy = min(max(qy, qMinY + margin), qMaxY - size - margin)
        }

        let qFrame = CGRect(x: qx, y: qy, width: size, height: size)
        let appKitFrame = NSRect(x: qx, y: primaryMaxY - qy - size, width: size, height: size)

        applyTheme(currentTheme)
        panel?.setFrame(appKitFrame, display: true)
        panel?.orderFrontRegardless()
        visibleQuartzFrame.withLock { $0 = qFrame }
        scheduleAutoHide()
    }

    private func scheduleAutoHide() {
        autoHideWorkItem?.cancel()
        let item = DispatchWorkItem { [weak self] in
            guard let self = self, !self.isHovered else { return }
            self.dismiss()
        }
        autoHideWorkItem = item
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.autoHideDelay, execute: item)
    }
}
