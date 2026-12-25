// zGo Key Trace: shows which keys were pressed, how fast, and what zGo sent to the application.
//
// Diagnosis tool, started by hand. It records only between "Bắt đầu" and "Dừng", stops by itself after
// two minutes, keeps everything in memory, and never sees password fields (macOS hides those keys).
import AppKit

/// Marks the events zGo creates; same value as `kZGoEventMarker` in KeyboardTap.swift.
private let zGoMarker: Int64 = 0x5A47_4F32
private let maxDuration: TimeInterval = 120

private struct Press {
    let key: String
    let at: TimeInterval
}

private struct Word {
    var presses: [Press] = []
    var sent = ""
    var result = ""
}

private final class Recorder: NSObject, NSApplicationDelegate, NSWindowDelegate {
    private let window = NSPanel(
        contentRect: NSRect(x: 0, y: 0, width: 900, height: 620),
        styleMask: [.titled, .closable, .resizable, .miniaturizable], backing: .buffered, defer: false
    )
    private let button = NSButton(title: "Bắt đầu", target: nil, action: nil)
    private let status = NSTextField(labelWithString: "Chưa ghi")
    private let input = NSTextView()
    private let output = NSTextView()

    private var taps: [CFMachPort] = []
    private var recording = false
    private var stopTimer: Timer?
    private var renderTimer: Timer?
    // Pressed keys and sent keys arrive on separate taps, so each side counts its own words.
    private var words = [Word()]
    private var pressedWord = 0
    private var sentWord = 0

    func applicationDidFinishLaunching(_ notification: Notification) {
        buildWindow()
        guard installTaps() else {
            status.stringValue = "Không nghe được bàn phím: hãy chạy từ cửa sổ dòng lệnh đã có quyền Input Monitoring."
            button.isEnabled = false
            return
        }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }

    // MARK: - Recording

    @objc private func toggle() {
        recording ? stop() : start()
    }

    @objc private func copyReport() {
        NSPasteboard.general.clearContents()
        NSPasteboard.general.setString(output.string, forType: .string)
    }

    private func start() {
        words = [Word()]
        pressedWord = 0
        sentWord = 0
        recording = true
        button.title = "Dừng"
        status.textColor = .systemRed
        status.stringValue = "Đang ghi mọi phím, kể cả khi gõ ở cửa sổ khác. Tự dừng sau 2 phút."
        stopTimer = Timer.scheduledTimer(withTimeInterval: maxDuration, repeats: false) { [weak self] _ in self?.stop() }
        input.string = ""
        window.makeFirstResponder(input)
        render()
    }

    private func stop() {
        recording = false
        stopTimer?.invalidate()
        button.title = "Bắt đầu"
        status.textColor = .labelColor
        status.stringValue = "Đã dừng. Chụp màn hình cửa sổ này, hoặc bấm Chép."
        render()
    }

    private func word(_ index: Int) -> Int {
        while words.count <= index { words.append(Word()) }
        return index
    }

    fileprivate func pressed(_ event: CGEvent) {
        guard recording else { return }
        let name = Self.name(of: event)
        words[word(pressedWord)].presses.append(Press(key: name.label, at: ProcessInfo.processInfo.systemUptime))
        if name.endsWord { pressedWord += 1 }
        scheduleRender()
    }

    fileprivate func sent(_ event: CGEvent) {
        guard recording else { return }
        let name = Self.name(of: event)
        let index = word(sentWord)
        let isZGo = event.getIntegerValueField(.eventSourceUserData) == zGoMarker
        if name.isBackspace {
            words[index].sent += "⌫"
            if !words[index].result.isEmpty { words[index].result.removeLast() }
        } else {
            let isRepeat = event.getIntegerValueField(.keyboardEventAutorepeat) != 0
            words[index].sent += isZGo ? "[\(name.label)\(isRepeat ? "‼" : "")]" : name.label
            if name.isText { words[index].result += name.label }
            if name.endsWord { sentWord += 1 }
        }
        scheduleRender()
    }

    private static func name(of event: CGEvent) -> (label: String, endsWord: Bool, isBackspace: Bool, isText: Bool) {
        switch event.getIntegerValueField(.keyboardEventKeycode) {
        case 0x33: return ("⌫", false, true, false)
        case 0x31: return ("␣", true, false, false)
        case 0x24, 0x4C: return ("⏎", true, false, false)
        case 0x30: return ("⇥", true, false, false)
        case 0x35: return ("⎋", false, false, false)
        case 0x7B: return ("←", true, false, false)
        case 0x7C: return ("→", true, false, false)
        case 0x7D: return ("↓", true, false, false)
        case 0x7E: return ("↑", true, false, false)
        default: break
        }
        var units = [UniChar](repeating: 0, count: 64)
        var count = 0
        event.keyboardGetUnicodeString(maxStringLength: units.count, actualStringLength: &count, unicodeString: &units)
        let text = String(utf16CodeUnits: units, count: count)
        var modifiers = ""
        if event.flags.contains(.maskCommand) { modifiers += "⌘" }
        if event.flags.contains(.maskControl) { modifiers += "⌃" }
        if !modifiers.isEmpty { return (modifiers + text, true, false, false) }
        // zGo types the space itself when it restores an English word.
        return text == " " ? ("␣", true, false, false) : (text, false, false, true)
    }

    // MARK: - Report

    /// Drawing waits for a pause, so it never delays the time stamps of the next keys.
    private func scheduleRender() {
        renderTimer?.invalidate()
        renderTimer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: false) { [weak self] _ in self?.render() }
    }

    private func render() {
        let presses = words.flatMap(\.presses)
        // Pauses to think are not typing speed.
        let gaps = zip(presses.dropFirst(), presses).map { ($0.at - $1.at) * 1000 }.filter { $0 < 1500 }
        var lines: [String] = []
        if let slowest = gaps.max(), let fastest = gaps.min() {
            let mean = gaps.reduce(0, +) / Double(gaps.count)
            lines.append(String(
                format: "%d phím · trung bình %.0f ms/phím (%.0f phím/phút) · nhanh nhất %.0f ms · chậm nhất %.0f ms",
                presses.count, mean, 60000 / max(mean, 1), fastest, slowest
            ))
        } else {
            lines.append("\(presses.count) phím")
        }
        lines.append("Số nhỏ sau mỗi phím: ms kể từ phím trước. [x]: chữ do zGo chèn. ⌫: lệnh xóa. ‼: bị coi là phím lặp.")
        lines.append("")
        var previous: TimeInterval?
        for word in words where !word.presses.isEmpty || !word.sent.isEmpty {
            var keys = ""
            for press in word.presses {
                keys += press.key + (previous.map { String(format: "%.0f ", (press.at - $0) * 1000) } ?? " ")
                previous = press.at
            }
            lines.append("BẤM  \(keys)")
            lines.append("GỬI  \(word.sent)    =>  \(word.result)")
        }
        output.string = lines.joined(separator: "\n")
        output.scrollToEndOfDocument(nil)
    }

    // MARK: - Setup

    private func buildWindow() {
        window.title = "zGo Key Trace"
        window.level = .floating
        window.hidesOnDeactivate = false
        window.delegate = self
        button.target = self
        button.action = #selector(toggle)
        button.keyEquivalent = ""
        let copy = NSButton(title: "Chép", target: self, action: #selector(copyReport))
        status.lineBreakMode = .byTruncatingTail
        let bar = NSStackView(views: [button, copy, status])
        let hint = NSTextField(labelWithString: "Gõ thử vào ô dưới, hoặc bấm Bắt đầu rồi gõ ở ứng dụng bị lỗi:")
        let stack = NSStackView(views: [bar, hint, scroll(input, editable: true), scroll(output, editable: false)])
        stack.orientation = .vertical
        stack.alignment = .leading
        stack.edgeInsets = NSEdgeInsets(top: 12, left: 12, bottom: 12, right: 12)
        window.contentView = stack
        for view in stack.arrangedSubviews.suffix(2) {
            view.widthAnchor.constraint(equalTo: stack.widthAnchor, constant: -24).isActive = true
        }
        stack.arrangedSubviews[2].heightAnchor.constraint(equalToConstant: 84).isActive = true
        input.font = .systemFont(ofSize: 15)
        output.font = .monospacedSystemFont(ofSize: 13, weight: .regular)
        window.center()
        window.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    private func scroll(_ text: NSTextView, editable: Bool) -> NSScrollView {
        let view = NSScrollView()
        view.hasVerticalScroller = true
        view.borderType = .bezelBorder
        text.isEditable = editable
        text.isRichText = false
        text.isAutomaticTextReplacementEnabled = false
        text.isAutomaticSpellingCorrectionEnabled = false
        text.isAutomaticQuoteSubstitutionEnabled = false
        text.autoresizingMask = [.width]
        text.isVerticallyResizable = true
        text.textContainerInset = NSSize(width: 6, height: 6)
        view.documentView = text
        return view
    }

    /// One tap before zGo (the keys as pressed) and one after it (what applications receive).
    private func installTaps() -> Bool {
        let mask = CGEventMask(1 << CGEventType.keyDown.rawValue)
        let context = Unmanaged.passUnretained(self).toOpaque()
        let before = CGEvent.tapCreate(
            tap: .cghidEventTap, place: .headInsertEventTap, options: .listenOnly, eventsOfInterest: mask,
            callback: { _, type, event, context in
                if type == .keyDown { Unmanaged<Recorder>.fromOpaque(context!).takeUnretainedValue().pressed(event) }
                return Unmanaged.passUnretained(event)
            }, userInfo: context
        )
        let after = CGEvent.tapCreate(
            tap: .cgAnnotatedSessionEventTap, place: .tailAppendEventTap, options: .listenOnly, eventsOfInterest: mask,
            callback: { _, type, event, context in
                if type == .keyDown { Unmanaged<Recorder>.fromOpaque(context!).takeUnretainedValue().sent(event) }
                return Unmanaged.passUnretained(event)
            }, userInfo: context
        )
        guard let before = before, let after = after else { return false }
        taps = [before, after]
        for tap in taps {
            CFRunLoopAddSource(CFRunLoopGetMain(), CFMachPortCreateRunLoopSource(nil, tap, 0), .commonModes)
        }
        return true
    }
}

private let app = NSApplication.shared
private let recorder = Recorder()
app.delegate = recorder
app.setActivationPolicy(.regular)
app.run()
