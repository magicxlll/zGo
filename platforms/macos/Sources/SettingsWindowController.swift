import AppKit
import Foundation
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

final class SettingsWindowController: NSObject, NSWindowDelegate, WKScriptMessageHandler, WKNavigationDelegate {
    private unowned let bridge: RustBridge
    private var window: NSWindow?
    private var webView: WKWebView?
    private var isPageLoaded: Bool = false

    init(bridge: RustBridge) {
        self.bridge = bridge
        super.init()
    }

    var isOpen: Bool {
        window != nil
    }

    func showOrFocus() {
        if let existing = window {
            applyThemeAppearance(bridge.config.theme)
            existing.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
            pushSnapshot()
            return
        }

        let contentController = WKUserContentController()
        contentController.add(WeakScriptMessageHandler(self), name: "zgo")

        let wkConfig = WKWebViewConfiguration()
        wkConfig.userContentController = contentController
        wkConfig.preferences.javaScriptCanOpenWindowsAutomatically = false
        wkConfig.suppressesIncrementalRendering = false

        let frame = NSRect(x: 0, y: 0, width: 840, height: 580)
        let wv = WKWebView(frame: frame, configuration: wkConfig)
        wv.autoresizingMask = [.width, .height]
        wv.navigationDelegate = self
        if #available(macOS 13.3, *) {
            #if DEBUG
            wv.isInspectable = true
            #endif
        }

        let win = NSWindow(
            contentRect: frame,
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        win.title = "zGo — Cài đặt"
        win.minSize = NSSize(width: 520, height: 480)
        win.isReleasedWhenClosed = false
        win.delegate = self
        win.contentView = wv
        win.center()

        self.window = win
        self.webView = wv
        self.isPageLoaded = false

        applyThemeAppearance(bridge.config.theme)

        if let htmlURL = Bundle.main.url(forResource: "index", withExtension: "html") {
            wv.loadFileURL(htmlURL, allowingReadAccessTo: htmlURL.deletingLastPathComponent())
        } else {
            wv.loadHTMLString("<html><body><h3>Không tìm thấy index.html trong zGo.app</h3></body></html>", baseURL: nil)
        }

        win.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    func pushSnapshot() {
        pushJSON(bridge.buildSnapshotJSON())
    }

    func pushJSON(_ json: String) {
        DispatchQueue.main.async { [weak self] in
            guard let self = self, let wv = self.webView, self.isPageLoaded else { return }
            let script = "window.__zgoReceive && window.__zgoReceive(\(json));"
            wv.evaluateJavaScript(script, completionHandler: nil)
        }
    }

    func applyThemeAppearance(_ theme: String) {
        guard let win = window else { return }
        switch theme {
        case "dark":
            win.appearance = NSAppearance(named: .darkAqua)
        case "light":
            win.appearance = NSAppearance(named: .aqua)
        default:
            win.appearance = nil
        }
    }

    // MARK: - NSWindowDelegate

    func windowWillClose(_ notification: Notification) {
        // Release WKWebView when closed so background menu bar footprint stays minimal.
        if let wv = webView {
            wv.stopLoading()
            wv.navigationDelegate = nil
            wv.configuration.userContentController.removeScriptMessageHandler(forName: "zgo")
            wv.removeFromSuperview()
        }
        window?.delegate = nil
        window?.contentView = nil
        webView = nil
        window = nil
        isPageLoaded = false
    }

    // MARK: - WKNavigationDelegate

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation!) {
        isPageLoaded = true
        pushSnapshot()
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

        handleCommand(payload)
    }

    private func handleCommand(_ payload: [String: Any]) {
        guard let cmd = payload["cmd"] as? String else { return }

        switch cmd {
        case "ready":
            isPageLoaded = true
            pushSnapshot()

        case "update_config":
            if let patch = payload["patch"] as? [String: Any] {
                let prevTheme = bridge.config.theme
                _ = bridge.applyUiPatch(patch)
                if bridge.config.theme != prevTheme {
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
            ])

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
            ])

        case "reset_defaults":
            bridge.resetDefaults()
            applyThemeAppearance(bridge.config.theme)

        case "open_config_folder":
            let dir = ZgoConfig.configDirectoryURL
            try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
            NSWorkspace.shared.open(dir)

        case "reinstall_hook":
            bridge.reinstallHook()
            if !bridge.hookActive && !AXIsProcessTrusted() {
                bridge.promptAccessibilityPermission()
            }

        case "quit_app":
            NSApp.terminate(nil)

        default:
            break
        }
    }

    private func pushObject(_ object: [String: Any]) {
        guard let data = try? JSONSerialization.data(withJSONObject: object),
              let json = String(data: data, encoding: .utf8)
        else {
            return
        }
        pushJSON(json)
    }
}
