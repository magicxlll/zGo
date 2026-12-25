import AppKit
import ApplicationServices

/// Follows keyboard focus inside the frontmost application and describes the focused field, on its
/// own thread so a hung application never delays typing or the UI.
final class FocusProbe {
    /// Focus moved; the field is not known yet.
    var onFocusMoved: (() -> Void)?
    /// The field was identified. Receives a `FieldHints` JSON document and its generation.
    var onHints: ((String, UInt64) -> Void)?

    private static let callTimeout: Float = 0.1
    private static let locationBudget: TimeInterval = 0.15
    private static let maxAncestors = 64
    private static let observerRetries = 3
    /// Browsers need up to about two seconds to describe a page for the first time.
    private static let pageRetries = 20
    private static let pageRetryDelay: TimeInterval = 0.1

    private let thread = RunLoopThread(name: "dev.zgo.focus", qos: .userInitiated)
    private let generation = Protected<UInt64>(0)

    // Only touched on `thread`.
    private var observer: AXObserver?
    private var appElement: AXUIElement?
    private var appId = ""
    private var wantsLocation = false
    private var isBrowser = false

    func isCurrent(_ candidate: UInt64) -> Bool {
        generation.withLock { $0 == candidate }
    }

    /// Starts following `pid`. Pass `wantsLocation` where the page address matters, and `isBrowser`
    /// where a field that cannot be read yet may belong to a bank.
    func watch(pid: pid_t, appId: String, wantsLocation: Bool, isBrowser: Bool) {
        let token = moved()
        thread.perform { [weak self] in
            guard let self = self, self.isCurrent(token) else { return }
            self.detach()
            self.appId = appId
            self.wantsLocation = wantsLocation
            self.isBrowser = isBrowser
            let element = AXUIElementCreateApplication(pid)
            AXUIElementSetMessagingTimeout(element, Self.callTimeout)
            self.appElement = element
            self.attach(pid: pid, element: element, retries: Self.observerRetries)
            self.collect(token)
        }
    }

    func stop() {
        _ = moved()
        thread.perform { [weak self] in self?.detach() }
    }

    private func moved() -> UInt64 {
        let token: UInt64 = generation.withLock {
            $0 += 1
            return $0
        }
        onFocusMoved?()
        return token
    }

    private func detach() {
        if let observer = observer {
            CFRunLoopRemoveSource(thread.runLoop, AXObserverGetRunLoopSource(observer), .commonModes)
        }
        observer = nil
        appElement = nil
    }

    private func attach(pid: pid_t, element: AXUIElement, retries: Int) {
        let callback: AXObserverCallback = { _, _, _, context in
            guard let context = context else { return }
            let probe = Unmanaged<FocusProbe>.fromOpaque(context).takeUnretainedValue()
            let token = probe.moved()
            // Focus often passes through several elements; only the last one is worth reading.
            probe.thread.perform { probe.collect(token) }
        }
        var created: AXObserver?
        guard AXObserverCreate(pid, callback, &created) == .success, let created = created else { return }
        let context = Unmanaged.passUnretained(self).toOpaque()
        let result = AXObserverAddNotification(
            created, element, kAXFocusedUIElementChangedNotification as CFString, context
        )
        guard result == .success || result == .notificationAlreadyRegistered else {
            // Applications that are still launching do not answer yet.
            if result == .cannotComplete, retries > 0 {
                DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + 1) { [weak self] in
                    self?.thread.perform {
                        guard let self = self, self.observer == nil, self.appElement === element else { return }
                        self.attach(pid: pid, element: element, retries: retries - 1)
                        self.collect(self.moved())
                    }
                }
            }
            return
        }
        AXObserverAddNotification(
            created, element, kAXFocusedWindowChangedNotification as CFString, context
        )
        CFRunLoopAddSource(thread.runLoop, AXObserverGetRunLoopSource(created), .commonModes)
        observer = created
    }

    private func collect(_ token: UInt64, retries: Int = FocusProbe.pageRetries) {
        guard isCurrent(token) else { return }
        var hints: [String: Any] = ["app_id": appId]
        let field = focusedField()
        if field == nil, isBrowser {
            // The page may be a bank: stay with the cautious policy instead of guessing.
            guard retries > 0 else { return }
            // Browsers describe their pages only after an accessibility client asked for the role of
            // the application, and one that is still launching has to be asked again.
            var role: CFTypeRef?
            if let app = appElement { AXUIElementCopyAttributeValue(app, kAXRoleAttribute as CFString, &role) }
            DispatchQueue.global(qos: .utility).asyncAfter(deadline: .now() + Self.pageRetryDelay) { [weak self] in
                self?.thread.perform { self?.collect(token, retries: retries - 1) }
            }
            return
        }
        if let field = field {
            let text = Self.strings(field, [
                kAXRoleAttribute, kAXSubroleAttribute, kAXTitleAttribute, kAXDescriptionAttribute,
                kAXPlaceholderValueAttribute, kAXHelpAttribute, kAXIdentifierAttribute,
                "AXDOMIdentifier",
            ])
            let role = text[0]
            hints["role"] = role
            hints["is_password"] = text[1] == kAXSecureTextFieldSubrole as String
            hints["multiline"] = role == kAXTextAreaRole as String
            // The title of a whole page says nothing about the field.
            if role != "AXWebArea" {
                hints["label"] = text[2...].filter { !$0.isEmpty }.joined(separator: " ")
            }
            if wantsLocation, let url = pageAddress(from: field) {
                hints["location"] = url
            }
        }
        guard isCurrent(token), let json = jsonText(hints) else { return }
        onHints?(json, token)
    }

    private func focusedField() -> AXUIElement? {
        guard let app = appElement,
              let field = Self.element(app, kAXFocusedUIElementAttribute as String)
        else { return nil }
        AXUIElementSetMessagingTimeout(field, Self.callTimeout)
        return field
    }

    private func pageAddress(from field: AXUIElement) -> String? {
        let deadline = Date().addingTimeInterval(Self.locationBudget)
        var current = field
        for _ in 0..<Self.maxAncestors {
            if Self.strings(current, [kAXRoleAttribute as String])[0] == "AXWebArea" {
                var value: CFTypeRef?
                if AXUIElementCopyAttributeValue(current, kAXURLAttribute as CFString, &value) == .success,
                   let url = value as? URL {
                    return url.absoluteString
                }
            }
            guard Date() < deadline, let parent = Self.element(current, kAXParentAttribute as String) else {
                return nil
            }
            current = parent
        }
        return nil
    }

    private static func element(_ element: AXUIElement, _ attribute: String) -> AXUIElement? {
        var value: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute as CFString, &value) == .success,
              let value = value, CFGetTypeID(value) == AXUIElementGetTypeID()
        else { return nil }
        return (value as! AXUIElement)
    }

    /// Reads several attributes in one round trip; missing ones become empty strings.
    private static func strings(_ element: AXUIElement, _ attributes: [String]) -> [String] {
        var values: CFArray?
        let result = AXUIElementCopyMultipleAttributeValues(
            element, attributes as CFArray, AXCopyMultipleAttributeOptions(), &values
        )
        guard result == .success, let list = values as? [Any], list.count == attributes.count else {
            return Array(repeating: "", count: attributes.count)
        }
        return list.map { ($0 as? String) ?? "" }
    }
}
