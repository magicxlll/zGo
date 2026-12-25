import AppKit
import Foundation

/// Floating Warm Paper & Matte Ink translation overlay panel (`nonactivatingPanel`, `.floating`).
final class TranslateOverlayController: NSObject {
    private var panel: NSPanel?
    private let container = NSView()
    private let headerLabel = NSTextField(labelWithString: "")
    private let originalLabel = NSTextField(wrappingLabelWithString: "")
    private let translatedLabel = NSTextField(wrappingLabelWithString: "")
    private let copyButton = NSButton(title: "Chép", target: nil, action: nil)
    private let speakButton = NSButton(title: "Đọc", target: nil, action: nil)
    private let pinButton = NSButton(title: "Ghim", target: nil, action: nil)
    private let closeButton = NSButton(title: "×", target: nil, action: nil)

    private var currentTheme: String = "system"
    private var currentTranslated: String = ""
    private var pinned: Bool = false
    private var autoHideWorkItem: DispatchWorkItem?

    var onCopy: ((String) -> Void)?
    var onSpeak: ((String) -> Void)?

    override init() {
        super.init()
        setupPanel()
    }

    private func setupPanel() {
        let p = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 400, height: 150),
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: false
        )
        p.level = .floating
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.hidesOnDeactivate = false
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]

        container.wantsLayer = true
        container.layer?.cornerRadius = 8
        container.layer?.borderWidth = 1
        container.translatesAutoresizingMaskIntoConstraints = false

        headerLabel.font = NSFont.systemFont(ofSize: 11, weight: .medium)
        headerLabel.lineBreakMode = .byTruncatingTail
        headerLabel.translatesAutoresizingMaskIntoConstraints = false

        originalLabel.font = NSFont.systemFont(ofSize: 12, weight: .regular)
        originalLabel.maximumNumberOfLines = 2
        originalLabel.lineBreakMode = .byTruncatingTail
        originalLabel.translatesAutoresizingMaskIntoConstraints = false

        translatedLabel.font = NSFont.systemFont(ofSize: 14, weight: .semibold)
        translatedLabel.maximumNumberOfLines = 10
        translatedLabel.lineBreakMode = .byWordWrapping
        translatedLabel.translatesAutoresizingMaskIntoConstraints = false

        for btn in [copyButton, speakButton, pinButton, closeButton] {
            btn.isBordered = false
            btn.wantsLayer = true
            btn.layer?.cornerRadius = 4
            btn.font = NSFont.systemFont(ofSize: 11, weight: .medium)
            btn.target = self
            btn.translatesAutoresizingMaskIntoConstraints = false
        }
        copyButton.action = #selector(handleCopy)
        speakButton.action = #selector(handleSpeak)
        pinButton.action = #selector(handlePin)
        closeButton.action = #selector(handleClose)

        let buttonsStack = NSStackView(views: [copyButton, speakButton, pinButton, closeButton])
        buttonsStack.orientation = .horizontal
        buttonsStack.spacing = 4
        buttonsStack.translatesAutoresizingMaskIntoConstraints = false

        let topRow = NSStackView(views: [headerLabel, buttonsStack])
        topRow.orientation = .horizontal
        topRow.alignment = .centerY
        topRow.distribution = .fill
        topRow.spacing = 8
        topRow.translatesAutoresizingMaskIntoConstraints = false

        let rootStack = NSStackView(views: [topRow, originalLabel, translatedLabel])
        rootStack.orientation = .vertical
        rootStack.alignment = .leading
        rootStack.spacing = 6
        rootStack.translatesAutoresizingMaskIntoConstraints = false

        guard let contentView = p.contentView else { return }
        contentView.addSubview(container)
        container.addSubview(rootStack)

        NSLayoutConstraint.activate([
            container.leadingAnchor.constraint(equalTo: contentView.leadingAnchor),
            container.trailingAnchor.constraint(equalTo: contentView.trailingAnchor),
            container.topAnchor.constraint(equalTo: contentView.topAnchor),
            container.bottomAnchor.constraint(equalTo: contentView.bottomAnchor),

            rootStack.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: 12),
            rootStack.trailingAnchor.constraint(equalTo: container.trailingAnchor, constant: -12),
            rootStack.topAnchor.constraint(equalTo: container.topAnchor, constant: 10),
            rootStack.bottomAnchor.constraint(equalTo: container.bottomAnchor, constant: -12),

            topRow.widthAnchor.constraint(equalTo: rootStack.widthAnchor),
            originalLabel.widthAnchor.constraint(equalTo: rootStack.widthAnchor),
            translatedLabel.widthAnchor.constraint(equalTo: rootStack.widthAnchor),

            copyButton.widthAnchor.constraint(greaterThanOrEqualToConstant: 42),
            copyButton.heightAnchor.constraint(equalToConstant: 22),
            speakButton.widthAnchor.constraint(greaterThanOrEqualToConstant: 38),
            speakButton.heightAnchor.constraint(equalToConstant: 22),
            pinButton.widthAnchor.constraint(greaterThanOrEqualToConstant: 44),
            pinButton.heightAnchor.constraint(equalToConstant: 22),
            closeButton.widthAnchor.constraint(equalToConstant: 24),
            closeButton.heightAnchor.constraint(equalToConstant: 22),
        ])

        self.panel = p
        applyTheme(currentTheme)
    }

    private func isDarkActive(_ theme: String) -> Bool {
        switch theme {
        case "dark":
            return true
        case "light":
            return false
        default:
            return NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
        }
    }

    func applyTheme(_ theme: String) {
        currentTheme = theme
        let dark = isDarkActive(theme)

        let bg = dark ? NSColor(srgbRed: 0x1A/255, green: 0x1A/255, blue: 0x17/255, alpha: 0.98)
                      : NSColor(srgbRed: 1, green: 1, blue: 1, alpha: 0.98)
        let border = dark ? NSColor(srgbRed: 0x42/255, green: 0x42/255, blue: 0x3B/255, alpha: 1)
                          : NSColor(srgbRed: 0xCE/255, green: 0xCB/255, blue: 0xC0/255, alpha: 1)
        let ink = dark ? NSColor(srgbRed: 0xF2/255, green: 0xF1/255, blue: 0xEC/255, alpha: 1)
                       : NSColor(srgbRed: 0x16/255, green: 0x16/255, blue: 0x14/255, alpha: 1)
        let muted = dark ? NSColor(srgbRed: 0xA3/255, green: 0xA1/255, blue: 0x98/255, alpha: 1)
                         : NSColor(srgbRed: 0x5F/255, green: 0x5E/255, blue: 0x58/255, alpha: 1)
        let accent = dark ? NSColor(srgbRed: 0x45/255, green: 0xB5/255, blue: 0x9B/255, alpha: 1)
                          : NSColor(srgbRed: 0x1B/255, green: 0x6B/255, blue: 0x5A/255, alpha: 1)
        let chipBg = dark ? NSColor(srgbRed: 0x23/255, green: 0x23/255, blue: 0x1F/255, alpha: 1)
                          : NSColor(srgbRed: 0xEF/255, green: 0xED/255, blue: 0xE8/255, alpha: 1)

        container.layer?.backgroundColor = bg.cgColor
        container.layer?.borderColor = border.cgColor
        headerLabel.textColor = accent
        originalLabel.textColor = muted
        translatedLabel.textColor = ink

        for btn in [copyButton, speakButton, pinButton, closeButton] {
            btn.layer?.backgroundColor = chipBg.cgColor
            let titleColor = (btn === pinButton && pinned) ? accent : muted
            btn.attributedTitle = NSAttributedString(
                string: (btn === pinButton && pinned) ? "Ghim*" : btn.title,
                attributes: [.foregroundColor: titleColor, .font: NSFont.systemFont(ofSize: 11, weight: .medium)]
            )
        }
    }

    func show(header: String, original: String?, translated: String, theme: String, autoHideSec: Int) {
        DispatchQueue.main.async { [weak self] in
            guard let self = self, let p = self.panel else { return }
            self.currentTranslated = translated
            self.headerLabel.stringValue = header
            if let orig = original, !orig.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                self.originalLabel.stringValue = orig.trimmingCharacters(in: .whitespacesAndNewlines)
                self.originalLabel.isHidden = false
            } else {
                self.originalLabel.stringValue = ""
                self.originalLabel.isHidden = true
            }
            self.translatedLabel.stringValue = translated
            self.applyTheme(theme)

            let mouse = NSEvent.mouseLocation
            let screen = NSScreen.screens.first(where: { $0.frame.contains(mouse) }) ?? NSScreen.main
            let visibleFrame = screen?.visibleFrame ?? NSRect(x: 0, y: 0, width: 1280, height: 800)

            let width: CGFloat = 400
            let lines = max(1, min(10, (translated.count / 46) + 1))
            let origExtra: CGFloat = self.originalLabel.isHidden ? 0 : 34
            let height = max(108, min(360, 74 + origExtra + CGFloat(lines) * 20))

            var x = mouse.x + 12
            var y = mouse.y - height - 16
            if x + width > visibleFrame.maxX - 8 { x = visibleFrame.maxX - width - 8 }
            if x < visibleFrame.minX + 8 { x = visibleFrame.minX + 8 }
            if y < visibleFrame.minY + 8 { y = mouse.y + 18 }
            if y + height > visibleFrame.maxY - 8 { y = visibleFrame.maxY - height - 8 }

            p.setFrame(NSRect(x: x, y: y, width: width, height: height), display: true)
            p.orderFrontRegardless()

            self.autoHideWorkItem?.cancel()
            if !self.pinned && autoHideSec > 0 {
                let item = DispatchWorkItem { [weak self] in
                    guard let self = self, !self.pinned else { return }
                    self.panel?.orderOut(nil)
                }
                self.autoHideWorkItem = item
                DispatchQueue.main.asyncAfter(deadline: .now() + .seconds(autoHideSec), execute: item)
            }
        }
    }

    func hide() {
        DispatchQueue.main.async { [weak self] in
            self?.autoHideWorkItem?.cancel()
            self?.panel?.orderOut(nil)
        }
    }

    @objc private func handleCopy() {
        guard !currentTranslated.isEmpty else { return }
        onCopy?(currentTranslated)
    }

    @objc private func handleSpeak() {
        guard !currentTranslated.isEmpty else { return }
        onSpeak?(currentTranslated)
    }

    @objc private func handlePin() {
        pinned.toggle()
        if pinned {
            autoHideWorkItem?.cancel()
        }
        applyTheme(currentTheme)
    }

    @objc private func handleClose() {
        hide()
    }
}
