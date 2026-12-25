import Foundation
import Security

/// Accepts an update only when it carries the signature of the running app.
///
/// The checksum file comes from the same release as the package, so it only detects damage. The
/// signature proves who built the package, and it is also what macOS ties the permissions to.
enum UpdateSignature {
    static func isTrusted(_ app: URL) -> Bool {
        guard let running = staticCode(of: Bundle.main.bundleURL) else { return false }
        return isTrusted(app, comparedTo: running)
    }

    static func isTrusted(_ app: URL, comparedTo running: SecStaticCode) -> Bool {
        guard let update = staticCode(of: app) else { return false }
        let flags = SecCSFlags(rawValue: kSecCSCheckAllArchitectures | kSecCSStrictValidate | kSecCSCheckNestedCode)
        // An ad-hoc build has no lasting identity to compare with, only an intact seal to require.
        if isAdHoc(running) {
            return SecStaticCodeCheckValidity(update, flags, nil) == errSecSuccess
        }
        var requirement: SecRequirement?
        guard SecCodeCopyDesignatedRequirement(running, [], &requirement) == errSecSuccess,
              let requirement = requirement
        else { return false }
        return SecStaticCodeCheckValidity(update, flags, requirement) == errSecSuccess
    }

    static func staticCode(of app: URL) -> SecStaticCode? {
        var code: SecStaticCode?
        return SecStaticCodeCreateWithPath(app as CFURL, [], &code) == errSecSuccess ? code : nil
    }

    private static func isAdHoc(_ code: SecStaticCode) -> Bool {
        var info: CFDictionary?
        guard SecCodeCopySigningInformation(code, [], &info) == errSecSuccess,
              let flags = (info as? [CFString: Any])?[kSecCodeInfoFlags] as? UInt32
        else { return false }
        return flags & SecCodeSignatureFlags.adhoc.rawValue != 0
    }
}
