import Foundation
import ZGoFFI

/// Copies and frees a string returned by a `zgo_*` function.
func takeZgoString(_ ptr: UnsafeMutablePointer<CChar>?) -> String? {
    guard let ptr = ptr else { return nil }
    defer { zgo_string_free(ptr) }
    return String(cString: ptr)
}

func jsonObject(_ json: String?) -> [String: Any]? {
    guard let data = json?.data(using: .utf8) else { return nil }
    return (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
}

func jsonText(_ object: Any) -> String? {
    guard let data = try? JSONSerialization.data(withJSONObject: object) else { return nil }
    return String(data: data, encoding: .utf8)
}

struct ZgoMacroEntry: Codable {
    var id: String
    var trigger: String
    var replacement: String
    var enabled: Bool
}

/// Read-only view of the `AppConfig` document owned by zGo Core.
///
/// `json` is the whole document, including settings this shell does not know, so changing one
/// setting never drops another. Defaults, migration, and validation all live in the core.
struct ZgoConfig: Decodable {
    private(set) var json: String = "{}"

    let enabled: Bool
    let input_method: String
    let modern_tone: Bool
    let free_tone: Bool
    let restore_non_vn: Bool
    let fix_swapped_keys: Bool
    let w2u: Bool
    let brackets: Bool
    let short_finals: Bool
    let short_onsets: Bool
    let teencode: Bool
    let smart_switch: Bool
    let launch_at_login: Bool
    let toggle_hotkey: String
    let theme: String
    let ui_style: String
    let compact_hotkey: String
    let rescue_hotkey: String
    let convert_hotkey: String
    let smart_case_hotkey: String
    let macros: [ZgoMacroEntry]
    let excluded_apps: [String]
    let browser_apps: [String]
    let shift_left_apps: [String]
    let vn_word_overrides: [String: String]
    let english_autocorrect: Bool
    let app_lang_memory: [String: Bool]
    let code_mode: Bool
    let code_terminal_apps: [String]
    let terminal_pace_ms: Int
    let ghost_enabled: Bool
    let auto_learn_enabled: Bool
    let smart_enter_enabled: Bool
    let accel_backspace_enabled: Bool
    let accel_backspace_speed: Int
    let ota_auto_check: Bool
    let ota_repo: String
    let grammar_engine: String
    let search_hotkey: String
    let ghost_in_terminal: Bool
    let private_mode: Bool
    let banking_strip_accents: Bool

    private enum CodingKeys: String, CodingKey {
        case enabled, input_method, modern_tone, free_tone, restore_non_vn, fix_swapped_keys, w2u, brackets
        case short_finals, short_onsets, teencode, smart_switch, launch_at_login, toggle_hotkey
        case theme, ui_style, compact_hotkey, rescue_hotkey, convert_hotkey, smart_case_hotkey
        case macros, excluded_apps, browser_apps, shift_left_apps, vn_word_overrides
        case english_autocorrect, app_lang_memory, code_mode, code_terminal_apps, terminal_pace_ms
        case ghost_enabled, auto_learn_enabled, smart_enter_enabled, accel_backspace_enabled
        case accel_backspace_speed, ota_auto_check, ota_repo, grammar_engine, search_hotkey
        case ghost_in_terminal, private_mode, banking_strip_accents
    }

    /// Names used by the settings page for settings the core calls differently.
    private static let uiAliases = [
        "vietnamese": "enabled",
        "modern_tone_placement": "modern_tone",
        "auto_restore_english": "restore_non_vn",
        "w_to_u_horn": "w2u",
        "bracket_keys": "brackets",
    ]
    /// Settings-page fields that are not part of the stored configuration.
    private static let uiOnlyKeys: Set<String> = ["status", "ota", "learned_words"]

    static let configDirectoryURL: URL = {
        let appSupport = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Application Support", isDirectory: true)
        return appSupport.appendingPathComponent("zGo", isDirectory: true)
    }()

    static var configURL: URL {
        configDirectoryURL.appendingPathComponent("config.json", isDirectory: false)
    }

    private init?(document: String?) {
        guard let document = document,
              let data = document.data(using: .utf8),
              let decoded = try? JSONDecoder().decode(ZgoConfig.self, from: data)
        else {
            return nil
        }
        self = decoded
        json = document
    }

    static func load() -> ZgoConfig {
        ZgoConfig(document: takeZgoString(zgo_config_load_json())) ?? defaults()
    }

    static func defaults() -> ZgoConfig {
        guard let config = ZgoConfig(document: takeZgoString(zgo_config_apply_patch_json("{}", "{}"))) else {
            fatalError("zGo Core returned an unreadable default configuration")
        }
        return config
    }

    /// Returns the configuration with `patch` applied, or nil if the core rejects it.
    func patched(_ patch: [String: Any]) -> ZgoConfig? {
        guard let text = jsonText(patch) else { return nil }
        return ZgoConfig(document: takeZgoString(zgo_config_apply_patch_json(json, text)))
    }

    func patchedFromUi(_ patch: [String: Any]) -> ZgoConfig? {
        var translated: [String: Any] = [:]
        for (key, value) in patch where !Self.uiOnlyKeys.contains(key) {
            translated[Self.uiAliases[key] ?? key] = value
        }
        return patched(translated)
    }

    func save() -> Bool {
        zgo_config_save_json(json)
    }

    private static func normalizeAppId(_ value: String) -> String {
        let trimmed = value.trimmingCharacters(in: .whitespacesAndNewlines)
        let parts = trimmed.split(whereSeparator: { $0 == "/" || $0 == "\\" })
        return (parts.last.map(String.init) ?? trimmed).lowercased()
    }

    private func listContains(_ list: [String], bundleId: String, name: String) -> Bool {
        let b = Self.normalizeAppId(bundleId)
        let n = Self.normalizeAppId(name)
        return list.contains { raw in
            let entry = Self.normalizeAppId(raw)
            return !entry.isEmpty && (entry == b || entry == n)
        }
    }

    func isExcludedApp(bundleId: String, name: String) -> Bool {
        listContains(excluded_apps, bundleId: bundleId, name: name)
    }

    func appProfile(bundleId: String, name: String) -> (raw: UInt32, slug: String) {
        if listContains(code_terminal_apps, bundleId: bundleId, name: name) {
            return (ZGO_PROFILE_CODE_TERMINAL.rawValue, "code_terminal")
        }
        if listContains(browser_apps + shift_left_apps, bundleId: bundleId, name: name) {
            return (ZGO_PROFILE_BROWSER_OMNIBOX.rawValue, "browser_omnibox")
        }
        return (ZGO_PROFILE_NORMAL.rawValue, "normal")
    }
}
