import AppKit
import ApplicationServices
import Foundation
import UniformTypeIdentifiers
import WebKit

/// Weak proxy breaks the strong retain cycle between `WKUserContentController` and `SettingsWindowController`.
private final class WeakScriptMessageHandler: NSObject, WKScriptMessageHandler {
    private weak var target: WKScriptMessageHandler?

    init(_ target: WKScriptMessageHandler) {
        self.target = target
    }

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        target?.userContentController(userContentController, didReceive: message)
    }
}

/// Subclass intercepting Finder file drops so `WKWebView` never navigates away to open a PDF/image.
private final class DropAwareWebView: WKWebView {
    var onFilesDropped: (([String]) -> Void)?

    override func draggingEntered(_ sender: NSDraggingInfo) -> NSDragOperation {
        if onFilesDropped != nil,
           let urls = sender.draggingPasteboard.readObjects(forClasses: [NSURL.self]) as? [URL],
           !urls.isEmpty {
            return .copy
        }
        return super.draggingEntered(sender)
    }

    override func performDragOperation(_ sender: NSDraggingInfo) -> Bool {
        if let cb = onFilesDropped,
           let urls = sender.draggingPasteboard.readObjects(forClasses: [NSURL.self]) as? [URL],
           !urls.isEmpty {
            let paths = urls.filter(\.isFileURL).map(\.path)
            if !paths.isEmpty {
                cb(paths)
                return true
            }
        }
        return super.performDragOperation(sender)
    }
}

private final class ManagedWebWindow {
    var window: NSWindow?
    var effectView: NSVisualEffectView?
    var webView: WKWebView?
    var isPageLoaded: Bool = false

    var isOpen: Bool {
        window != nil
    }

    func release() {
        if let wv = webView {
            wv.stopLoading()
            wv.navigationDelegate = nil
            wv.configuration.userContentController.removeScriptMessageHandler(forName: "zgo")
            wv.removeFromSuperview()
        }
        effectView?.removeFromSuperview()
        window?.delegate = nil
        window?.contentView = nil
        webView = nil
        effectView = nil
        window = nil
        isPageLoaded = false
    }
}

final class SettingsWindowController: NSObject, NSWindowDelegate, WKScriptMessageHandler, WKNavigationDelegate {
    private unowned let bridge: RustBridge
    private let compactSlot = ManagedWebWindow()
    private let advancedSlot = ManagedWebWindow()
    private let translateSlot = ManagedWebWindow()
    private let searchSlot = ManagedWebWindow()
    private let captureSlot = ManagedWebWindow()
    private let clipboardSlot = ManagedWebWindow()
    private let scannerSlot = ManagedWebWindow()
    private let permissionsSlot = ManagedWebWindow()
    private var pendingTranslatePrefill: String?
    private var pendingCapturePayload: [String: Any]?
    private var permissionsPollTimer: Timer?

    init(bridge: RustBridge) {
        self.bridge = bridge
        super.init()
        self.bridge.onTranslateResult = { [weak self] data in
            self?.pushObject([
                "type": "translate_result",
                "data": data,
            ], to: nil)
        }
        self.bridge.onSearchStatus = { [weak self] statusJSON in
            guard let self = self else { return }
            let wrapped = "{\"type\":\"search_status\",\"data\":\(statusJSON)}"
            self.pushJSON(wrapped, to: self.searchSlot)
        }
        self.bridge.onOpenCompact = { [weak self] in
            self?.showCompact()
        }
        self.bridge.onOpenTranslate = { [weak self] in
            self?.showTranslate()
        }
        self.bridge.onOpenSearch = { [weak self] in
            self?.showSearch()
        }
        self.bridge.onOpenCapture = { [weak self] in
            self?.showCapture()
        }
        self.bridge.onOpenClipboard = { [weak self] in
            self?.bridge.rememberLastExternalApp(NSWorkspace.shared.frontmostApplication)
            self?.showClipboard()
        }
        self.bridge.onOpenScanner = { [weak self] in
            self?.showScanner()
        }
        self.bridge.onCaptureOcrResult = { [weak self] text in
            guard let self = self else { return }
            self.pushObject(["type": "capture_ocr_result", "data": ["ok": true, "text": text]], to: self.captureSlot)
        }
        self.bridge.ocrService.onEvent = { [weak self] payload in
            guard let self = self else { return }
            self.pushObject(payload, to: self.scannerSlot)
        }
        self.bridge.onCaptureReady = { [weak self] payload in
            self?.showCapture(initialPayload: payload)
        }
        self.bridge.onRecordingState = { [weak self] payload in
            guard let self = self else { return }
            self.pushObject(["type": "recording_state", "data": payload], to: self.captureSlot)
        }
        self.bridge.onClipboardResults = { [weak self] respJSON in
            guard let self = self else { return }
            self.pushJSON("{\"type\":\"clipboard_results\",\"data\":\(respJSON)}", to: self.clipboardSlot)
        }
        self.bridge.onOpenTranslateWithText = { [weak self] text in
            self?.showTranslate(prefillText: text)
        }
    }

    var isAnyOpen: Bool {
        compactSlot.isOpen || advancedSlot.isOpen || translateSlot.isOpen || searchSlot.isOpen || captureSlot.isOpen || clipboardSlot.isOpen || scannerSlot.isOpen || permissionsSlot.isOpen
    }

    private func positionWindow(_ win: NSWindow, centeredOn reference: NSWindow?) {
        let targetScreen = reference?.screen ?? win.screen ?? NSScreen.main
        let size = win.frame.size
        var origin: NSPoint
        if let ref = reference {
            origin = NSPoint(
                x: ref.frame.midX - size.width / 2.0,
                y: ref.frame.midY - size.height / 2.0
            )
        } else if let visible = targetScreen?.visibleFrame {
            origin = NSPoint(
                x: visible.midX - size.width / 2.0,
                y: visible.midY - size.height / 2.0
            )
        } else {
            win.center()
            return
        }
        if let visible = targetScreen?.visibleFrame {
            origin.x = max(visible.minX, min(origin.x, visible.maxX - size.width))
            origin.y = max(visible.minY, min(origin.y, visible.maxY - size.height))
        }
        win.setFrameOrigin(origin)
    }

    private func fadeOutAndHide(_ slot: ManagedWebWindow) {
        guard let win = slot.window, win.isVisible else { return }
        NSAnimationContext.runAnimationGroup({ ctx in
            ctx.duration = 0.12
            ctx.timingFunction = CAMediaTimingFunction(name: .easeOut)
            win.animator().alphaValue = 0.0
        }, completionHandler: { [weak win] in
            guard let win = win else { return }
            win.orderOut(nil)
            win.alphaValue = 1.0
        })
    }

    private func fadeIn(_ win: NSWindow) {
        win.alphaValue = 0.0
        win.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        NSAnimationContext.runAnimationGroup { ctx in
            ctx.duration = 0.16
            ctx.timingFunction = CAMediaTimingFunction(name: .easeOut)
            win.animator().alphaValue = 1.0
        }
    }

    func showCompact() {
        let ref = (advancedSlot.window?.isVisible == true) ? advancedSlot.window : nil
        if ref != nil {
            fadeOutAndHide(advancedSlot)
        }

        if let existing = compactSlot.window {
            let size = NSSize(width: 380, height: 444)
            existing.contentMinSize = size
            existing.contentMaxSize = size
            existing.setContentSize(size)
            positionWindow(existing, centeredOn: ref)
            applyThemeAppearance(bridge.config.theme)
            pushSnapshot(to: compactSlot)
            fadeIn(existing)
            return
        }

        let size = NSSize(width: 380, height: 444)
        openWindow(
            slot: compactSlot,
            title: "zGo",
            resourceName: "compact",
            size: size,
            minSize: size,
            resizable: false,
            centeredOn: ref
        )
    }

    func showAdvanced() {
        let ref = (compactSlot.window?.isVisible == true) ? compactSlot.window : nil
        if ref != nil {
            fadeOutAndHide(compactSlot)
        }

        if let existing = advancedSlot.window {
            positionWindow(existing, centeredOn: ref)
            applyThemeAppearance(bridge.config.theme)
            pushSnapshot(to: advancedSlot)
            fadeIn(existing)
            return
        }

        openWindow(
            slot: advancedSlot,
            title: "zGo — Thiết lập chuyên sâu",
            resourceName: "index",
            size: NSSize(width: 860, height: 600),
            minSize: NSSize(width: 520, height: 480),
            resizable: true,
            centeredOn: ref
        )
    }

    func showTranslate(prefillText: String? = nil) {
        if let existing = translateSlot.window {
            applyThemeAppearance(bridge.config.theme)
            existing.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            pushSnapshot(to: translateSlot)
            if let prefillText = prefillText, !prefillText.isEmpty {
                pushObject([
                    "type": "prefill_translate",
                    "data": ["text": prefillText],
                ], to: translateSlot)
            }
            return
        }

        if let prefillText = prefillText, !prefillText.isEmpty {
            pendingTranslatePrefill = prefillText
        }
        openWindow(
            slot: translateSlot,
            title: "zGo — Dịch văn bản",
            resourceName: "translate",
            size: NSSize(width: 820, height: 520),
            minSize: NSSize(width: 560, height: 400),
            resizable: true
        )
    }

    func showSearch() {
        if let existing = searchSlot.window {
            applyThemeAppearance(bridge.config.theme)
            existing.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            pushSnapshot(to: searchSlot)
            pushJSON("{\"type\":\"search_status\",\"data\":\(bridge.currentSearchStatusJSON())}", to: searchSlot)
            return
        }

        openWindow(
            slot: searchSlot,
            title: "zGo — Tìm kiếm tức thì",
            resourceName: "search",
            size: NSSize(width: 780, height: 540),
            minSize: NSSize(width: 580, height: 400),
            resizable: true
        )
    }

    func showScanner(initialPaths: [String]? = nil) {
        if let existing = scannerSlot.window {
            applyThemeAppearance(bridge.config.theme)
            existing.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            pushSnapshot(to: scannerSlot)
            pushObject(["type": "scanner_status", "data": bridge.ocrService.statusPayload()], to: scannerSlot)
            if let paths = initialPaths, !paths.isEmpty {
                bridge.ocrService.ingestPaths(paths)
            }
            return
        }
        openWindow(
            slot: scannerSlot,
            title: "zGo — Tài liệu & OCR",
            resourceName: "scanner",
            size: NSSize(width: 1080, height: 700),
            minSize: NSSize(width: 840, height: 540),
            resizable: true
        )
        if let paths = initialPaths, !paths.isEmpty {
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.35) { [weak self] in
                self?.bridge.ocrService.ingestPaths(paths)
            }
        }
    }

    func showCapture(initialPayload: [String: Any]? = nil) {
        if let existing = captureSlot.window {
            applyThemeAppearance(bridge.config.theme)
            existing.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            pushSnapshot(to: captureSlot)
            if let data = initialPayload {
                pushObject(["type": "capture_result", "data": data], to: captureSlot)
            }
            return
        }
        pendingCapturePayload = initialPayload
        openWindow(
            slot: captureSlot,
            title: "zGo — Chụp & Quay màn hình",
            resourceName: "capture",
            size: NSSize(width: 960, height: 640),
            minSize: NSSize(width: 720, height: 480),
            resizable: true
        )
    }

    func showClipboard() {
        bridge.rememberLastExternalApp(NSWorkspace.shared.frontmostApplication)
        if let existing = clipboardSlot.window {
            applyThemeAppearance(bridge.config.theme)
            existing.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            pushSnapshot(to: clipboardSlot)
            bridge.clipboardService.query(json: "{}") { [weak self] resp in
                guard let self = self else { return }
                self.pushJSON("{\"type\":\"clipboard_results\",\"data\":\(resp)}", to: self.clipboardSlot)
            }
            return
        }
        openWindow(
            slot: clipboardSlot,
            title: "zGo — Siêu Clipboard",
            resourceName: "clipboard",
            size: NSSize(width: 820, height: 560),
            minSize: NSSize(width: 620, height: 440),
            resizable: true
        )
    }

    func showPermissions() {
        if let existing = permissionsSlot.window {
            applyThemeAppearance(bridge.config.theme)
            existing.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            pushPermissionsStatus()
            startPermissionsPoll()
            return
        }

        let size = NSSize(width: 580, height: 520)
        openWindow(
            slot: permissionsSlot,
            title: "zGo — Cấp quyền hệ thống",
            resourceName: "permissions",
            size: size,
            minSize: NSSize(width: 520, height: 480),
            resizable: true
        )
        startPermissionsPoll()
    }

    private func startPermissionsPoll() {
        permissionsPollTimer?.invalidate()
        permissionsPollTimer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in
            guard let self = self, self.permissionsSlot.isOpen else {
                self?.permissionsPollTimer?.invalidate()
                self?.permissionsPollTimer = nil
                return
            }
            if self.bridge.hasRequiredPermissions && !self.bridge.listenerActive {
                self.bridge.refreshListener()
            }
            self.pushPermissionsStatus()
        }
    }

    private func stopPermissionsPoll() {
        permissionsPollTimer?.invalidate()
        permissionsPollTimer = nil
    }

    private func pushPermissionsStatus() {
        pushObject([
            "type": "permissions_status",
            "data": bridge.permissionsStatusDict(),
        ], to: permissionsSlot)
    }

    func pushSnapshot() {
        let json = bridge.buildSnapshotJSON()
        pushJSON(json, to: compactSlot)
        pushJSON(json, to: advancedSlot)
        pushJSON(json, to: translateSlot)
        pushJSON(json, to: searchSlot)
        pushJSON(json, to: permissionsSlot)
    }

    func applyThemeAppearance(_ theme: String) {
        let appearance: NSAppearance?
        switch theme {
        case "dark":
            appearance = NSAppearance(named: .darkAqua)
        case "light":
            appearance = NSAppearance(named: .aqua)
        default:
            appearance = nil
        }

        compactSlot.window?.appearance = appearance
        advancedSlot.window?.appearance = appearance
        translateSlot.window?.appearance = appearance
        searchSlot.window?.appearance = appearance
        captureSlot.window?.appearance = appearance
        clipboardSlot.window?.appearance = appearance
        scannerSlot.window?.appearance = appearance
        permissionsSlot.window?.appearance = appearance
        applySurfaceStyle(bridge.config.ui_style, theme: theme)
        bridge.applyOverlayTheme(theme)
    }

    private func applySurfaceStyle(_ style: String, theme: String) {
        let isLiquid = (style == "liquid")
        let allSlots = [compactSlot, advancedSlot, translateSlot, searchSlot, captureSlot, clipboardSlot, scannerSlot, permissionsSlot]
        for slot in allSlots {
            guard let win = slot.window, let wv = slot.webView, let fx = slot.effectView else { continue }
            if isLiquid {
                win.isOpaque = false
                win.backgroundColor = .clear
                win.titlebarAppearsTransparent = true
                fx.blendingMode = .behindWindow
                fx.material = .popover
                fx.state = .active
                wv.setValue(false, forKey: "drawsBackground")
            } else {
                win.isOpaque = true
                win.backgroundColor = .windowBackgroundColor
                win.titlebarAppearsTransparent = false
                fx.state = .inactive
                wv.setValue(true, forKey: "drawsBackground")
            }
            if slot.isPageLoaded {
                let js = isLiquid
                    ? "document.documentElement.classList.add('is-native-liquid'); document.documentElement.dataset.style='liquid';"
                    : "document.documentElement.classList.remove('is-native-liquid'); document.documentElement.dataset.style='paper';"
                wv.evaluateJavaScript(js, completionHandler: nil)
            }
        }
    }

    // MARK: - Window construction

    private func openWindow(
        slot: ManagedWebWindow,
        title: String,
        resourceName: String,
        size: NSSize,
        minSize: NSSize,
        resizable: Bool,
        centeredOn reference: NSWindow? = nil
    ) {
        let contentController = WKUserContentController()
        contentController.add(WeakScriptMessageHandler(self), name: "zgo")

        let wkConfig = WKWebViewConfiguration()
        wkConfig.userContentController = contentController
        wkConfig.preferences.javaScriptCanOpenWindowsAutomatically = false
        wkConfig.suppressesIncrementalRendering = false
        if resourceName == "scanner" {
            wkConfig.setURLSchemeHandler(bridge.ocrService, forURLScheme: "zgo-local")
        }

        let frame = NSRect(origin: .zero, size: size)
        let fx = NSVisualEffectView(frame: frame)
        fx.autoresizingMask = [.width, .height]
        fx.blendingMode = .behindWindow
        fx.material = .popover
        fx.state = .inactive

        let wv: WKWebView
        if resourceName == "scanner" {
            let dwv = DropAwareWebView(frame: fx.bounds, configuration: wkConfig)
            dwv.registerForDraggedTypes([.fileURL])
            dwv.onFilesDropped = { [weak self] paths in
                self?.pushObject(["type": "files_dropped", "data": ["paths": paths]], to: slot)
            }
            wv = dwv
        } else {
            wv = WKWebView(frame: fx.bounds, configuration: wkConfig)
        }
        wv.autoresizingMask = [.width, .height]
        wv.navigationDelegate = self
        if #available(macOS 13.3, *) {
            #if DEBUG
            wv.isInspectable = true
            #endif
        }
        fx.addSubview(wv)

        var styleMask: NSWindow.StyleMask = [.titled, .closable]
        if resizable {
            styleMask.insert(.miniaturizable)
            styleMask.insert(.resizable)
        }

        let win = NSWindow(
            contentRect: frame,
            styleMask: styleMask,
            backing: .buffered,
            defer: false
        )
        win.title = title
        if resizable {
            win.minSize = minSize
        } else {
            win.contentMinSize = size
            win.contentMaxSize = size
        }
        win.isReleasedWhenClosed = false
        win.delegate = self
        win.contentView = fx
        positionWindow(win, centeredOn: reference)

        slot.window = win
        slot.effectView = fx
        slot.webView = wv
        slot.isPageLoaded = false

        applyThemeAppearance(bridge.config.theme)

        if let htmlURL = Bundle.main.url(forResource: resourceName, withExtension: "html") {
            wv.loadFileURL(htmlURL, allowingReadAccessTo: htmlURL.deletingLastPathComponent())
        } else {
            wv.loadHTMLString(
                "<html><body><h3>Không tìm thấy \(resourceName).html trong zGo.app</h3></body></html>",
                baseURL: nil
            )
        }

        // Start transparent and fade in once `didFinish` fires (with 250ms safety fallback) to eliminate white flash.
        win.alphaValue = 0.0
        win.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.25) { [weak win] in
            guard let win = win, win.isVisible, win.alphaValue < 0.99 else { return }
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = 0.16
                ctx.timingFunction = CAMediaTimingFunction(name: .easeOut)
                win.animator().alphaValue = 1.0
            }
        }
    }

    private func slot(for window: NSWindow) -> ManagedWebWindow? {
        if compactSlot.window === window { return compactSlot }
        if advancedSlot.window === window { return advancedSlot }
        if translateSlot.window === window { return translateSlot }
        if searchSlot.window === window { return searchSlot }
        if captureSlot.window === window { return captureSlot }
        if clipboardSlot.window === window { return clipboardSlot }
        if scannerSlot.window === window { return scannerSlot }
        if permissionsSlot.window === window { return permissionsSlot }
        return nil
    }

    private func slot(for webView: WKWebView?) -> ManagedWebWindow? {
        guard let webView = webView else { return nil }
        if compactSlot.webView === webView { return compactSlot }
        if advancedSlot.webView === webView { return advancedSlot }
        if translateSlot.webView === webView { return translateSlot }
        if searchSlot.webView === webView { return searchSlot }
        if captureSlot.webView === webView { return captureSlot }
        if clipboardSlot.webView === webView { return clipboardSlot }
        if scannerSlot.webView === webView { return scannerSlot }
        if permissionsSlot.webView === webView { return permissionsSlot }
        return nil
    }

    private func pushSnapshot(to slot: ManagedWebWindow) {
        pushJSON(bridge.buildSnapshotJSON(), to: slot)
    }

    private func pushJSON(_ json: String, to slot: ManagedWebWindow) {
        DispatchQueue.main.async { [weak slot] in
            guard let slot = slot, let wv = slot.webView, slot.isPageLoaded else { return }
            let script = "window.__zgoReceive && window.__zgoReceive(\(json));"
            wv.evaluateJavaScript(script, completionHandler: nil)
        }
    }

    private func pushObject(_ object: [String: Any], to target: ManagedWebWindow?) {
        guard let data = try? JSONSerialization.data(withJSONObject: object),
              let json = String(data: data, encoding: .utf8)
        else {
            return
        }
        if let target = target {
            pushJSON(json, to: target)
        } else {
            pushJSON(json, to: compactSlot)
            pushJSON(json, to: advancedSlot)
            pushJSON(json, to: translateSlot)
            pushJSON(json, to: searchSlot)
        }
    }

    // MARK: - NSWindowDelegate

    func windowWillClose(_ notification: Notification) {
        guard let win = notification.object as? NSWindow,
              let closedSlot = slot(for: win)
        else {
            return
        }
        if closedSlot === permissionsSlot {
            stopPermissionsPoll()
        }
        closedSlot.release()
    }

    // MARK: - WKNavigationDelegate

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        guard let loadedSlot = slot(for: webView) else { return }
        loadedSlot.isPageLoaded = true
        applySurfaceStyle(bridge.config.ui_style, theme: bridge.config.theme)
        pushSnapshot(to: loadedSlot)
        if let win = loadedSlot.window, win.isVisible, win.alphaValue < 0.99 {
            NSAnimationContext.runAnimationGroup { ctx in
                ctx.duration = 0.16
                ctx.timingFunction = CAMediaTimingFunction(name: .easeOut)
                win.animator().alphaValue = 1.0
            }
        }
        if loadedSlot === searchSlot {
            pushJSON("{\"type\":\"search_status\",\"data\":\(bridge.currentSearchStatusJSON())}", to: searchSlot)
        } else if loadedSlot === captureSlot, let cap = pendingCapturePayload {
            pendingCapturePayload = nil
            pushObject(["type": "capture_result", "data": cap], to: captureSlot)
        } else if loadedSlot === clipboardSlot {
            bridge.clipboardService.query(json: "{}") { [weak self] resp in
                guard let self = self else { return }
                self.pushJSON("{\"type\":\"clipboard_results\",\"data\":\(resp)}", to: self.clipboardSlot)
            }
        } else if loadedSlot === permissionsSlot {
            pushPermissionsStatus()
        } else if loadedSlot === translateSlot, let prefill = pendingTranslatePrefill {
            pendingTranslatePrefill = nil
            pushObject([
                "type": "prefill_translate",
                "data": ["text": prefill],
            ], to: translateSlot)
        }
    }

    // MARK: - WKScriptMessageHandler

    func userContentController(_ userContentController: WKUserContentController, didReceive message: WKScriptMessage) {
        guard message.name == "zgo" else { return }

        let payload: [String: Any]
        if let dict = message.body as? [String: Any] {
            payload = dict
        } else if let str = message.body as? String,
                  let data = str.data(using: .utf8),
                  let dict = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] {
            payload = dict
        } else {
            return
        }

        handleCommand(payload, from: slot(for: message.webView))
    }

    private func handleCommand(_ payload: [String: Any], from senderSlot: ManagedWebWindow?) {
        guard let cmd = payload["cmd"] as? String else { return }

        switch cmd {
        case "ready":
            if let senderSlot = senderSlot {
                senderSlot.isPageLoaded = true
                pushSnapshot(to: senderSlot)
                if senderSlot === searchSlot {
                    pushJSON("{\"type\":\"search_status\",\"data\":\(bridge.currentSearchStatusJSON())}", to: searchSlot)
                } else if senderSlot === translateSlot, let prefill = pendingTranslatePrefill {
                    pendingTranslatePrefill = nil
                    pushObject([
                        "type": "prefill_translate",
                        "data": ["text": prefill],
                    ], to: translateSlot)
                }
            } else {
                pushSnapshot()
            }

        case "open_compact":
            showCompact()

        case "open_advanced":
            showAdvanced()

        case "open_translate":
            showTranslate()

        case "open_translate_with_text":
            let text = (payload["text"] as? String) ?? ""
            showTranslate(prefillText: text)

        case "open_search":
            showSearch()

        case "open_capture":
            showCapture()

        case "capture_region":
            captureSlot.window?.orderOut(nil)
            bridge.captureService.captureRegion(autoCopy: bridge.config.capture_auto_copy)

        case "capture_fullscreen":
            captureSlot.window?.orderOut(nil)
            bridge.captureService.captureFullscreen(autoCopy: bridge.config.capture_auto_copy)

        case "capture_start_recording":
            let region = (payload["region"] as? Bool) ?? false
            let mic = (payload["mic"] as? Bool) ?? false
            bridge.captureService.startRecording(region: region, mic: mic)

        case "capture_stop_recording":
            bridge.captureService.stopRecording()

        case "copy_image_png":
            if let b64 = payload["data_base64"] as? String {
                bridge.captureService.copyPngBase64(b64)
            }

        case "save_capture_file":
            let b64 = (payload["data_base64"] as? String) ?? ""
            let fname = (payload["filename"] as? String) ?? "zgo-capture"
            let fmt = (payload["format"] as? String) ?? "png"
            let (ok, pathOrErr) = bridge.captureService.saveCaptureFile(base64: b64, filename: fname, format: fmt)
            pushObject([
                "type": "capture_saved",
                "data": ok ? ["ok": true, "path": pathOrErr] : ["ok": false, "message": pathOrErr],
            ], to: senderSlot ?? captureSlot)

        case "ocr_image_png":
            if let b64 = payload["data_base64"] as? String,
               let data = Data(base64Encoded: b64.trimmingCharacters(in: .whitespacesAndNewlines))
            {
                bridge.captureService.ocrPngData(data)
            }

        case "open_capture_folder":
            NSWorkspace.shared.open(CaptureService.capturesDirectoryURL)

        case "open_clipboard":
            showClipboard()

        case "open_scanner":
            showScanner()

        case "send_capture_to_scanner":
            if let b64 = payload["data_base64"] as? String,
               let url = bridge.ocrService.saveCaptureTemp(base64: b64) {
                showScanner(initialPaths: [url.path])
            }

        case "send_scanner_to_capture":
            if let p = payload["path"] as? String,
               let data = try? Data(contentsOf: URL(fileURLWithPath: p)) {
                let dataUrl = "data:image/png;base64,\(data.base64EncodedString())"
                showCapture(initialPayload: ["data_url": dataUrl, "width": 0, "height": 0, "auto_copied": false])
            }

        case "scanner_status":
            pushObject(["type": "scanner_status", "data": bridge.ocrService.statusPayload()], to: senderSlot ?? scannerSlot)

        case "scanner_set_privacy_mode":
            let m = (payload["mode"] as? String) ?? "local_only"
            bridge.ocrService.setPrivacyMode(m)

        case "scanner_pick_files":
            let panel = NSOpenPanel()
            panel.allowsMultipleSelection = true
            panel.canChooseFiles = true
            panel.canChooseDirectories = false
            panel.allowedContentTypes = [.pdf, .png, .jpeg, .bmp] + [UTType(filenameExtension: "webp")].compactMap { $0 }
            if panel.runModal() == .OK {
                let paths = panel.urls.map(\.path)
                if !paths.isEmpty {
                    bridge.ocrService.ingestPaths(paths)
                }
            }

        case "scanner_add_paths":
            let paths = (payload["paths"] as? [String]) ?? []
            if !paths.isEmpty {
                bridge.ocrService.ingestPaths(paths)
            }

        case "scanner_page_preview":
            let p = (payload["path"] as? String) ?? ""
            let pi = (payload["page_index"] as? Int) ?? 0
            bridge.ocrService.pagePreview(path: p, pageIndex: pi)

        case "scanner_apply_recipe":
            let p = (payload["path"] as? String) ?? ""
            let pi = (payload["page_index"] as? Int) ?? 0
            let rec = (payload["recipe"] as? [String: Any]) ?? [:]
            bridge.ocrService.applyRecipe(path: p, pageIndex: pi, recipe: rec)

        case "scanner_auto_quad":
            let p = (payload["path"] as? String) ?? ""
            let pi = (payload["page_index"] as? Int) ?? 0
            bridge.ocrService.autoQuad(path: p, pageIndex: pi)

        case "scanner_auto_deskew":
            let p = (payload["path"] as? String) ?? ""
            let pi = (payload["page_index"] as? Int) ?? 0
            bridge.ocrService.autoDeskew(path: p, pageIndex: pi)

        case "scanner_run_ocr":
            let p = (payload["path"] as? String) ?? ""
            let pages = (payload["pages"] as? [Int]) ?? []
            let mode = (payload["mode"] as? String) ?? "natural"
            let ignore = (payload["ignore_regions"] as? [[String: Any]]) ?? []
            bridge.ocrService.runOcr(path: p, pages: pages, mode: mode, ignoreRegions: ignore)

        case "scanner_export_document":
            let fmt = (payload["format"] as? String) ?? "pdf"
            let base = (payload["default_name"] as? String) ?? "zgo-document"
            let ext = fmt == "docx" ? "docx" : (fmt == "md" ? "md" : (fmt == "xlsx" ? "xlsx" : "pdf"))
            let panel = NSSavePanel()
            panel.nameFieldStringValue = "\(base).\(ext)"
            if panel.runModal() == .OK, let url = panel.url {
                bridge.ocrService.exportDocument(format: fmt, outPath: url.path, docIrOverride: payload["doc_ir"] as? [String: Any])
            }

        case "scanner_compile_schema":
            let prompt = (payload["prompt"] as? String) ?? ""
            let prov = (payload["provider"] as? String) ?? "os_native"
            bridge.ocrService.compileSchema(prompt: prompt, provider: prov)

        case "scanner_run_extraction":
            let jid = (payload["job_id"] as? String) ?? "job_default"
            let paths = (payload["paths"] as? [String]) ?? []
            let prompt = (payload["prompt"] as? String) ?? "Trích xuất dữ liệu"
            let prov = (payload["provider"] as? String) ?? "cloud_fast"
            let schema = (payload["schema"] as? [String: Any]) ?? [:]
            bridge.ocrService.runExtraction(jobId: jid, paths: paths, prompt: prompt, providerId: prov, schema: schema)

        case "scanner_export_extract_xlsx":
            let jid = (payload["job_id"] as? String) ?? "job_default"
            let schema = (payload["schema"] as? [String: Any]) ?? [:]
            let panel = NSSavePanel()
            panel.nameFieldStringValue = "zgo-tong-hop.xlsx"
            if panel.runModal() == .OK, let url = panel.url {
                bridge.ocrService.exportExtractXlsx(jobId: jid, schema: schema, outPath: url.path)
            }

        case "clipboard_query":
            let qObj: [String: Any] = [
                "query": (payload["query"] as? String) ?? "",
                "use_regex": (payload["use_regex"] as? Bool) ?? false,
                "kind": (payload["kind"] as? String) ?? "all",
                "source_app": (payload["source_app"] as? String) ?? "",
                "tag": (payload["tag"] as? String) ?? "",
                "limit": 150,
            ]
            let qJSON = jsonText(qObj) ?? "{}"
            bridge.clipboardService.query(json: qJSON) { [weak self] resp in
                guard let self = self else { return }
                self.pushJSON("{\"type\":\"clipboard_results\",\"data\":\(resp)}", to: senderSlot ?? self.clipboardSlot)
            }

        case "clipboard_paste":
            let id = (payload["id"] as? String) ?? ""
            clipboardSlot.window?.orderOut(nil)
            bridge.pasteClipboardItem(id: id)

        case "clipboard_paste_merged":
            let ids = (payload["ids"] as? [String]) ?? []
            let sep = (payload["separator"] as? String) ?? "\n"
            clipboardSlot.window?.orderOut(nil)
            bridge.pasteClipboardMerged(ids: ids, separator: sep)

        case "clipboard_pop_stack":
            clipboardSlot.window?.orderOut(nil)
            bridge.popClipboardStackAndPaste()

        case "clipboard_mutate":
            if let op = payload["op"] as? [String: Any] {
                bridge.clipboardService.mutate(op: op)
            }

        case "clipboard_open_in_capture":
            let id = (payload["id"] as? String) ?? ""
            bridge.clipboardService.imageData(forId: id) { [weak self] data in
                guard let self = self, let data = data else { return }
                let url = "data:image/png;base64,\(data.base64EncodedString())"
                self.showCapture(initialPayload: ["data_url": url, "width": 0, "height": 0, "auto_copied": false])
            }

        case "clipboard_ocr_image":
            let id = (payload["id"] as? String) ?? ""
            bridge.clipboardService.imageData(forId: id) { [weak self] data in
                guard let self = self, let data = data else { return }
                self.bridge.captureService.ocrPngData(data)
            }

        case "permissions_status":
            pushPermissionsStatus()

        case "open_perm_accessibility":
            bridge.promptAccessibilityPermission()
            pushPermissionsStatus()

        case "open_perm_input":
            bridge.promptInputMonitoringPermission()
            pushPermissionsStatus()

        case "open_perm_screen":
            bridge.promptScreenRecordingPermission()
            pushPermissionsStatus()

        case "reveal_app_in_finder":
            bridge.revealAppInFinder()

        case "refresh_permissions":
            bridge.refreshListener()
            pushPermissionsStatus()

        case "finish_permissions":
            stopPermissionsPoll()
            permissionsSlot.window?.close()
            showCompact()

        case "copy_text":
            let text = (payload["text"] as? String) ?? ""
            bridge.copyTextSuppressed(text)

        case "paste_into_translate":
            let text = bridge.readClipboardText()
            pushObject([
                "type": "clipboard_text",
                "data": ["text": text],
            ], to: senderSlot ?? translateSlot)

        case "check_english_grammar":
            let text = (payload["text"] as? String) ?? ""
            let engine = payload["engine"] as? String
            let reportJSON = bridge.checkEnglishGrammarJSON(text: text, engine: engine)
            let wrapped = "{\"type\":\"grammar_result\",\"data\":\(reportJSON)}"
            if let senderSlot = senderSlot {
                pushJSON(wrapped, to: senderSlot)
            } else {
                pushJSON(wrapped, to: translateSlot)
                pushJSON(wrapped, to: advancedSlot)
            }

        case "search_query":
            let query = (payload["query"] as? String) ?? ""
            let mode = (payload["mode"] as? String) ?? "all"
            let category = (payload["category"] as? String) ?? "all"
            let slot = senderSlot ?? searchSlot
            bridge.search(query: query, mode: mode, category: category) { [weak self] respJSON in
                self?.pushJSON("{\"type\":\"search_results\",\"data\":\(respJSON)}", to: slot)
            }

        case "search_open_file":
            let path = (payload["path"] as? String) ?? ""
            let reveal = (payload["reveal_folder"] as? Bool) ?? false
            if !path.isEmpty {
                bridge.searchRecordOpen(path: path)
                let url = URL(fileURLWithPath: path)
                if reveal {
                    NSWorkspace.shared.activateFileViewerSelecting([url])
                } else {
                    NSWorkspace.shared.open(url)
                }
            }

        case "search_reindex":
            bridge.rebuildSearchIndexAsync()

        case "search_update_config":
            if let patch = payload["patch"] as? [String: Any] {
                let (statusJSON, needReindex) = bridge.searchUpdateConfig(patch: patch)
                pushJSON("{\"type\":\"search_status\",\"data\":\(statusJSON)}", to: senderSlot ?? searchSlot)
                if needReindex {
                    bridge.rebuildSearchIndexAsync()
                }
            }

        case "remove_vn_override":
            bridge.removeOverride((payload["raw"] as? String) ?? "")

        case "clear_vn_overrides":
            bridge.clearOverrides()

        case "update_config":
            if let patch = payload["patch"] as? [String: Any] {
                let prevTheme = bridge.config.theme
                let prevStyle = bridge.config.ui_style
                _ = bridge.applyUiPatch(patch)
                if bridge.config.theme != prevTheme || bridge.config.ui_style != prevStyle {
                    applyThemeAppearance(bridge.config.theme)
                }
            }

        case "preview_typing":
            let raw = (payload["raw"] as? String) ?? ""
            let result = bridge.previewSequence(raw: raw)
            pushObject([
                "type": "preview",
                "data": [
                    "raw": raw,
                    "result": result,
                ],
            ], to: senderSlot)

        case "convert_clipboard":
            let from = (payload["from"] as? String) ?? "tcvn3"
            let to = (payload["to"] as? String) ?? "unicode"
            let caseMode = (payload["case_mode"] as? String) ?? "keep"
            let stripDiacritics = (payload["strip_diacritics"] as? Bool) ?? false
            let (ok, message) = bridge.convertClipboard(
                from: from,
                to: to,
                caseMode: caseMode,
                stripDiacritics: stripDiacritics
            )
            pushObject([
                "type": "convert_result",
                "data": [
                    "ok": ok,
                    "message": message,
                ],
            ], to: senderSlot)

        case "check_update":
            bridge.checkForUpdates()

        case "install_update":
            bridge.installUpdate()

        case "add_learned_word":
            let word = (payload["word"] as? String) ?? ""
            bridge.addLearnedWord(word)

        case "remove_learned_word":
            let word = (payload["word"] as? String) ?? ""
            bridge.removeLearnedWord(word)

        case "clear_learned_words":
            bridge.clearLearnedWords()

        case "update_translate_config":
            if let patch = payload["patch"] as? [String: Any] {
                bridge.translateService.applyConfigPatch(patch)
            }

        case "set_translate_api_key":
            let provider = (payload["provider"] as? String) ?? ""
            let apiKey = (payload["api_key"] as? String) ?? ""
            if !provider.isEmpty {
                bridge.translateService.setApiKey(provider: provider, apiKey: apiKey)
            }

        case "clear_translate_api_key":
            let provider = (payload["provider"] as? String) ?? ""
            if !provider.isEmpty {
                bridge.translateService.clearApiKey(provider: provider)
            }

        case "translate_text":
            let text = (payload["text"] as? String) ?? ""
            let src = payload["source_lang"] as? String
            let tgt = payload["target_lang"] as? String
            let showOverlay = (payload["show_overlay"] as? Bool) ?? false
            bridge.translateService.translateText(
                text: text,
                sourceLang: src,
                targetLang: tgt,
                origin: "manual",
                showOverlay: showOverlay
            )

        case "translate_clipboard":
            bridge.translateService.translateClipboard(autoMonitor: false)

        case "capture_ocr_translate":
            bridge.translateService.captureOcrAndTranslate()

        case "speak_text":
            let text = (payload["text"] as? String) ?? ""
            let lang = (payload["lang"] as? String) ?? "vi"
            bridge.translateService.speak(text: text, lang: lang)

        case "stop_speaking":
            bridge.translateService.stopSpeaking()

        case "clear_translate_history":
            bridge.translateService.clearHistory()

        case "reset_defaults":
            bridge.resetDefaults()
            applyThemeAppearance(bridge.config.theme)

        case "open_config_folder":
            let dir = ZgoConfig.configDirectoryURL
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            NSWorkspace.shared.open(dir)

        case "reinstall_hook":
            bridge.refreshListener()
            if !bridge.listenerActive && !AXIsProcessTrusted() {
                bridge.promptAccessibilityPermission()
            }

        case "quit_app":
            NSApp.terminate(nil)

        default:
            break
        }
    }
}
