import Foundation

/// Shared POSIX `0600` local API key vault stored at `~/Library/Application Support/zGo/secrets.json`.
enum SecretStore {
    static var secretsURL: URL {
        ZgoConfig.configDirectoryURL.appendingPathComponent("secrets.json", isDirectory: false)
    }

    static func loadMap() -> [String: String] {
        guard let data = try? Data(contentsOf: secretsURL),
              let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: String]
        else {
            return [:]
        }
        return obj
    }

    static func getKey(_ providerId: String) -> String {
        loadMap()[providerId] ?? ""
    }

    static func saveMap(_ map: [String: String]) {
        try? FileManager.default.createDirectory(at: ZgoConfig.configDirectoryURL, withIntermediateDirectories: true)
        if map.isEmpty {
            try? FileManager.default.removeItem(at: secretsURL)
            return
        }
        guard let data = try? JSONSerialization.data(withJSONObject: map, options: [.sortedKeys]) else { return }
        try? data.write(to: secretsURL, options: .atomic)
        try? FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: secretsURL.path)
    }
}
