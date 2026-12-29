import AppKit
import ApplicationServices
import Foundation

private struct InputMethodItem {
    let slug: String
    let label: String
}

private let kInputMethods: [InputMethodItem] = [
    InputMethodItem(slug: "telex", label: "Telex"),
    InputMethodItem(slug: "vni", label: "VNI"),
    InputMethodItem(slug: "simple_telex", label: "Simple Telex"),
    InputMethodItem(slug: "telex_w", label: "Telex W"),
    InputMethodItem(slug: "viqr", label: "VIQR"),
]

final class AppDelegate: NSObject, NSApplicationDelegate {
    private let bridge = RustBridge()
    private lazy var settingsController = SettingsWindowController(bridge: bridge)

    private var statusItem: NSStatusItem?
    private let statusMenu = NSMenu()

    private var listenerStatusItem: NSMenuItem?
    private var toggleVietnameseItem: NSMenuItem?
    private var autoClipTranslateItem: NSMenuItem?
    private var inputMethodItems: [String: NSMenuItem] = [:]
    private var accessibilityItem: NSMenuItem?

    func applicationDidFinishLaunching(_ notification: Notification) {
        let isFirstLaunch = !FileManager.default.fileExists(atPath: ZgoConfig.configURL.path)

        bridge.onStateChanged = { [weak self] in
            self?.refreshUI()
        }
        // Eagerly bind SettingsWindowController callbacks so global hotkeys (e.g. Option+Shift+Space)
        // work immediately before the menu bar is clicked.
        _ = settingsController

        setupStatusItem()
        bridge.start()
        refreshUI()

        if !bridge.hasRequiredPermissions {
            settingsController.showPermissions()
        } else if isFirstLaunch {
            settingsController.showCompact()
        }
    }

    func applicationWillTerminate(_ notification: Notification) {
        bridge.stop()
    }

    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        settingsController.showCompact()
        return true
    }

    // MARK: - Menu bar setup

    private func setupStatusItem() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        self.statusItem = item
        if let btn = item.button {
            btn.target = self
            btn.action = #selector(handleStatusBarClick(_:))
            btn.sendAction(on: [.leftMouseUp, .rightMouseUp])
        }

        let appVersion = (Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String) ?? "0.0.1"
        let header = NSMenuItem(title: "zGo v\(appVersion)", action: nil, keyEquivalent: "")
        header.isEnabled = false
        statusMenu.addItem(header)
        self.listenerStatusItem = header

        statusMenu.addItem(.separator())

        let toggleItem = NSMenuItem(
            title: "Bật Tiếng Việt",
            action: #selector(handleToggleVietnamese),
            keyEquivalent: ""
        )
        toggleItem.target = self
        statusMenu.addItem(toggleItem)
        self.toggleVietnameseItem = toggleItem

        statusMenu.addItem(.separator())

        let methodHeader = NSMenuItem(title: "Kiểu gõ", action: nil, keyEquivalent: "")
        methodHeader.isEnabled = false
        statusMenu.addItem(methodHeader)

        for method in kInputMethods {
            let mItem = NSMenuItem(
                title: method.label,
                action: #selector(handleSelectInputMethod(_:)),
                keyEquivalent: ""
            )
            mItem.target = self
            mItem.representedObject = method.slug
            statusMenu.addItem(mItem)
            inputMethodItems[method.slug] = mItem
        }

        statusMenu.addItem(.separator())

        let trPanelItem = NSMenuItem(
            title: "Bảng dịch văn bản...",
            action: #selector(handleOpenTranslate),
            keyEquivalent: ""
        )
        trPanelItem.target = self
        statusMenu.addItem(trPanelItem)

        let searchItem = NSMenuItem(
            title: "Tìm kiếm tệp & nội dung (Option+Shift+Space)...",
            action: #selector(handleOpenSearch),
            keyEquivalent: ""
        )
        searchItem.target = self
        statusMenu.addItem(searchItem)

        let capItem = NSMenuItem(
            title: "Chụp & Quay màn hình (Option+Shift+C)...",
            action: #selector(handleOpenCapture),
            keyEquivalent: ""
        )
        capItem.target = self
        statusMenu.addItem(capItem)

        let cbItem = NSMenuItem(
            title: "Siêu Clipboard (Ctrl+Shift+V)...",
            action: #selector(handleOpenClipboard),
            keyEquivalent: ""
        )
        cbItem.target = self
        statusMenu.addItem(cbItem)

        let scanItem = NSMenuItem(
            title: "Tài liệu & OCR (Option+Shift+S)...",
            action: #selector(handleOpenScanner),
            keyEquivalent: ""
        )
        scanItem.target = self
        statusMenu.addItem(scanItem)

        let trSelItem = NSMenuItem(
            title: "Dịch vùng chọn (Cmd+Shift+D)",
            action: #selector(handleTranslateSelection),
            keyEquivalent: ""
        )
        trSelItem.target = self
        statusMenu.addItem(trSelItem)

        let trOcrItem = NSMenuItem(
            title: "Dịch vùng màn hình OCR (Cmd+Shift+O)",
            action: #selector(handleTranslateOcr),
            keyEquivalent: ""
        )
        trOcrItem.target = self
        statusMenu.addItem(trOcrItem)

        let autoClipItem = NSMenuItem(
            title: "Tự động dịch Clipboard",
            action: #selector(handleToggleAutoClipTranslate),
            keyEquivalent: ""
        )
        autoClipItem.target = self
        statusMenu.addItem(autoClipItem)
        self.autoClipTranslateItem = autoClipItem

        statusMenu.addItem(.separator())

        let convertItem = NSMenuItem(
            title: "Chuyển mã Clipboard sang Unicode",
            action: #selector(handleConvertClipboard),
            keyEquivalent: ""
        )
        convertItem.target = self
        statusMenu.addItem(convertItem)

        let rescueItem = NSMenuItem(
            title: "Cứu chữ vừa gõ (Ctrl+Shift+R)",
            action: #selector(handleRescueLastWord),
            keyEquivalent: ""
        )
        rescueItem.target = self
        statusMenu.addItem(rescueItem)

        statusMenu.addItem(.separator())

        let quickPanelItem = NSMenuItem(
            title: "Thiết lập nhanh...",
            action: #selector(handleOpenCompact),
            keyEquivalent: ","
        )
        quickPanelItem.target = self
        statusMenu.addItem(quickPanelItem)

        let advancedItem = NSMenuItem(
            title: "Thiết lập chuyên sâu...",
            action: #selector(handleOpenAdvanced),
            keyEquivalent: ""
        )
        advancedItem.target = self
        statusMenu.addItem(advancedItem)

        let refreshItem = NSMenuItem(
            title: "Làm mới bộ bắt phím",
            action: #selector(handleRefreshListener),
            keyEquivalent: ""
        )
        refreshItem.target = self
        statusMenu.addItem(refreshItem)

        let accessItem = NSMenuItem(
            title: "Cấp quyền hệ thống...",
            action: #selector(handleGrantAccessibility),
            keyEquivalent: ""
        )
        accessItem.target = self
        statusMenu.addItem(accessItem)
        self.accessibilityItem = accessItem

        statusMenu.addItem(.separator())

        let quitItem = NSMenuItem(
            title: "Thoát zGo",
            action: #selector(handleQuit),
            keyEquivalent: "q"
        )
        quitItem.target = self
        statusMenu.addItem(quitItem)
    }

    private func refreshUI() {
        let vietnamese = bridge.isEnabled
        let currentMethod = bridge.config.input_method
        let methodLabel = kInputMethods.first(where: { $0.slug == currentMethod })?.label ?? currentMethod

        if let button = statusItem?.button {
            button.image = vietnamese ? MenuBarBadge.vietnamese : MenuBarBadge.english
            button.imagePosition = .imageOnly
            button.title = ""
            button.toolTip = vietnamese
                ? "zGo — Tiếng Việt (\(methodLabel))"
                : "zGo — English"
        }

        if let header = listenerStatusItem {
            if bridge.listenerActive {
                header.title = "zGo — Bộ bắt phím đang hoạt động"
            } else if !bridge.hasRequiredPermissions {
                header.title = "zGo — Cần cấp quyền hệ thống"
            } else {
                header.title = "zGo — Bộ bắt phím chưa kích hoạt"
            }
        }

        toggleVietnameseItem?.state = vietnamese ? .on : .off
        autoClipTranslateItem?.state = bridge.translateService.autoClipboardEnabled ? .on : .off

        for (slug, item) in inputMethodItems {
            item.state = (slug == currentMethod) ? .on : .off
        }

        accessibilityItem?.isHidden = false

        if settingsController.isAnyOpen {
            settingsController.pushSnapshot()
        }
    }

    // MARK: - Actions

    @objc private func handleStatusBarClick(_ sender: NSStatusBarButton) {
        let ev = NSApp.currentEvent
        let isRight = ev?.type == .rightMouseUp || (ev?.modifierFlags.contains(.control) == true)
        if !isRight && bridge.config.tray_click_toggle {
            bridge.toggleVietnamese()
            return
        }
        statusItem?.menu = statusMenu
        sender.performClick(nil)
        statusItem?.menu = nil
    }

    @objc private func handleOpenCapture() {
        settingsController.showCapture()
    }

    @objc private func handleOpenClipboard() {
        settingsController.showClipboard()
    }

    @objc private func handleOpenScanner() {
        settingsController.showScanner()
    }

    @objc private func handleToggleVietnamese() {
        bridge.toggleVietnamese()
    }

    @objc private func handleSelectInputMethod(_ sender: NSMenuItem) {
        guard let slug = sender.representedObject as? String else { return }
        bridge.setInputMethod(slug)
    }

    @objc private func handleConvertClipboard() {
        let (ok, message) = bridge.convertClipboard(from: "tcvn3", to: "unicode", caseMode: "keep", stripDiacritics: false)
        let alert = NSAlert()
        alert.alertStyle = ok ? .informational : .warning
        alert.messageText = ok ? "Chuyển mã Clipboard hoàn tất" : "Không thể chuyển mã Clipboard"
        alert.informativeText = message
        alert.addButton(withTitle: "Đóng")
        NSApp.activate(ignoringOtherApps: true)
        alert.runModal()
    }

    @objc private func handleRescueLastWord() {
        _ = bridge.rescueLastWord()
    }

    @objc private func handleOpenTranslate() {
        settingsController.showTranslate()
    }

    @objc private func handleOpenSearch() {
        settingsController.showSearch()
    }

    @objc private func handleTranslateSelection() {
        bridge.translateService.translateSelection()
    }

    @objc private func handleTranslateOcr() {
        bridge.translateService.captureOcrAndTranslate()
    }

    @objc private func handleToggleAutoClipTranslate() {
        let next = !bridge.translateService.autoClipboardEnabled
        bridge.translateService.applyConfigPatch(["auto_clipboard": next])
    }

    @objc private func handleOpenCompact() {
        settingsController.showCompact()
    }

    @objc private func handleOpenAdvanced() {
        settingsController.showAdvanced()
    }

    @objc private func handleRefreshListener() {
        bridge.refreshListener()
        if !bridge.listenerActive && !AXIsProcessTrusted() {
            bridge.promptAccessibilityPermission()
        }
    }

    @objc private func handleGrantAccessibility() {
        settingsController.showPermissions()
    }

    @objc private func handleQuit() {
        NSApp.terminate(nil)
    }
}
