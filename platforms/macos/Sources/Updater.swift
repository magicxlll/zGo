import AppKit
import Foundation
import ZGoFFI

struct ZgoOtaState {
    var state: String = "idle"
    var currentVersion: String
    var latestVersion: String = ""
    var updateAvailable: Bool = false
    var message: String = ""
    var progressPercent: Int = 0

    func toDictionary() -> [String: Any] {
        [
            "state": state,
            "current_version": currentVersion,
            "latest_version": latestVersion,
            "update_available": updateAvailable,
            "message": message,
            "progress_percent": progressPercent,
        ]
    }
}

private struct ParsedRelease {
    let version: String
    let assetName: String
    let assetURL: URL
    let assetSize: Int64
    let sha256SumsURL: URL
}

/// Handles GitHub Releases OTA checks, SHA-256 verification, zip extraction, and safe app replacement.
final class ZgoUpdater: NSObject, URLSessionDownloadDelegate {
    private static let assetFileName = "zGo-macos.zip"
    private static let sha256FileName = "SHA256SUMS.txt"

    private let currentVersion: String
    private(set) var otaState: ZgoOtaState
    private var pendingRelease: ParsedRelease?
    private var activeTask: URLSessionTask?
    private var downloadCompletion: ((Result<URL, Error>) -> Void)?
    private var isBusy: Bool = false

    private lazy var session: URLSession = {
        let cfg = URLSessionConfiguration.ephemeral
        cfg.timeoutIntervalForRequest = 20
        cfg.timeoutIntervalForResource = 180
        cfg.httpAdditionalHeaders = [
            "User-Agent": "zGo/\(currentVersion)",
            "Accept": "application/vnd.github+json",
        ]
        return URLSession(configuration: cfg, delegate: self, delegateQueue: nil)
    }()

    var onStateChanged: (() -> Void)?

    init(currentVersion: String) {
        self.currentVersion = currentVersion
        self.otaState = ZgoOtaState(currentVersion: currentVersion)
        super.init()
    }

    func snapshotDict() -> [String: Any] {
        otaState.toDictionary()
    }

    func checkForUpdates(repo: String) {
        DispatchQueue.main.async { [weak self] in
            guard let self = self, !self.isBusy else { return }
            let trimmedRepo = repo.trimmingCharacters(in: .whitespacesAndNewlines)
            guard self.isValidRepoSlug(trimmedRepo),
                  let url = URL(string: "https://api.github.com/repos/\(trimmedRepo)/releases?per_page=15")
            else {
                self.updateState(
                    state: "error",
                    latestVersion: "",
                    updateAvailable: false,
                    message: "Địa chỉ kho phát hành không hợp lệ.",
                    progressPercent: 0
                )
                return
            }

            self.isBusy = true
            self.pendingRelease = nil
            self.updateState(
                state: "checking",
                latestVersion: "",
                updateAvailable: false,
                message: "Đang kiểm tra bản cập nhật mới...",
                progressPercent: 0
            )

            var request = URLRequest(url: url)
            request.setValue("zGo/\(self.currentVersion)", forHTTPHeaderField: "User-Agent")
            request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")
            request.setValue("2022-11-28", forHTTPHeaderField: "X-GitHub-Api-Version")

            let task = self.session.dataTask(with: request) { [weak self] data, response, error in
                guard let self = self else { return }
                var handedOff = false
                defer {
                    if !handedOff {
                        DispatchQueue.main.async {
                            self.isBusy = false
                            self.activeTask = nil
                        }
                    }
                }

                if let error = error {
                    self.updateState(
                        state: "error",
                        latestVersion: "",
                        updateAvailable: false,
                        message: "Không thể kết nối máy chủ cập nhật: \(error.localizedDescription)",
                        progressPercent: 0
                    )
                    return
                }

                if let http = response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
                    if http.statusCode == 403 || http.statusCode == 429 {
                        handedOff = true
                        self.checkViaLatestRedirect(repo: trimmedRepo, originalStatus: http.statusCode)
                        return
                    }
                    let msg = http.statusCode == 404
                        ? "Chưa có bản phát hành nào."
                        : "Máy chủ cập nhật phản hồi lỗi HTTP \(http.statusCode)."
                    self.updateState(
                        state: "error",
                        latestVersion: "",
                        updateAvailable: false,
                        message: msg,
                        progressPercent: 0
                    )
                    return
                }

                guard let data = data, let body = String(data: data, encoding: .utf8) else {
                    self.updateState(
                        state: "error",
                        latestVersion: "",
                        updateAvailable: false,
                        message: "Phản hồi từ máy chủ cập nhật không hợp lệ.",
                        progressPercent: 0
                    )
                    return
                }

                self.handleReleaseJSON(body)
            }
            self.activeTask = task
            task.resume()
        }
    }

    private func finishRateLimited(_ code: Int) {
        updateState(
            state: "error",
            latestVersion: "",
            updateAvailable: false,
            message: "Đang vượt giới hạn truy vấn GitHub (HTTP \(code)), vui lòng thử lại sau ít phút.",
            progressPercent: 0
        )
    }

    /// Fallback when GitHub REST API returns HTTP 403/429 (unauthenticated rate limit).
    /// Resolves the newest tag via `HEAD https://github.com/<repo>/releases/latest` (zero API quota)
    /// and verifies `SHA256SUMS.txt` includes `zGo-macos.zip` before delegating to Rust SemVer logic.
    private func checkViaLatestRedirect(repo: String, originalStatus: Int) {
        guard let latestURL = URL(string: "https://github.com/\(repo)/releases/latest") else {
            DispatchQueue.main.async {
                self.isBusy = false
                self.activeTask = nil
                self.finishRateLimited(originalStatus)
            }
            return
        }

        var headReq = URLRequest(url: latestURL)
        headReq.httpMethod = "HEAD"
        headReq.setValue("zGo/\(currentVersion)", forHTTPHeaderField: "User-Agent")

        let headTask = session.dataTask(with: headReq) { [weak self] _, response, error in
            guard let self = self else { return }
            let clearBusy = {
                DispatchQueue.main.async {
                    self.isBusy = false
                    self.activeTask = nil
                }
            }

            guard error == nil,
                  let finalURL = response?.url,
                  finalURL.scheme?.lowercased() == "https",
                  finalURL.host?.lowercased() == "github.com",
                  let tag = self.extractTag(from: finalURL, repo: repo),
                  let sumsURL = URL(string: "https://github.com/\(repo)/releases/download/\(tag)/SHA256SUMS.txt"),
                  let assetURL = URL(string: "https://github.com/\(repo)/releases/download/\(tag)/\(Self.assetFileName)")
            else {
                clearBusy()
                self.finishRateLimited(originalStatus)
                return
            }

            // Confirm SHA256SUMS.txt contains our macOS package before advertising the update.
            var sumsReq = URLRequest(url: sumsURL)
            sumsReq.setValue("zGo/\(self.currentVersion)", forHTTPHeaderField: "User-Agent")
            let sumsTask = self.session.dataTask(with: sumsReq) { [weak self] data, sumsResp, sumsErr in
                guard let self = self else { return }
                defer { clearBusy() }

                guard sumsErr == nil,
                      let http = sumsResp as? HTTPURLResponse,
                      (200...299).contains(http.statusCode),
                      let data = data,
                      let sumsText = String(data: data, encoding: .utf8),
                      self.sha256SumsContainsAsset(sumsText, assetName: Self.assetFileName)
                else {
                    self.finishRateLimited(originalStatus)
                    return
                }

                let synthetic: [String: Any] = [
                    "tag_name": tag,
                    "html_url": "https://github.com/\(repo)/releases/tag/\(tag)",
                    "assets": [
                        [
                            "name": Self.assetFileName,
                            "browser_download_url": assetURL.absoluteString,
                            "size": 0,
                        ],
                        [
                            "name": Self.sha256FileName,
                            "browser_download_url": sumsURL.absoluteString,
                            "size": 0,
                        ],
                    ],
                ]
                guard let jsonData = try? JSONSerialization.data(withJSONObject: synthetic),
                      let jsonStr = String(data: jsonData, encoding: .utf8)
                else {
                    self.finishRateLimited(originalStatus)
                    return
                }
                self.handleReleaseJSON(jsonStr)
            }
            DispatchQueue.main.async { self.activeTask = sumsTask }
            sumsTask.resume()
        }
        DispatchQueue.main.async { self.activeTask = headTask }
        headTask.resume()
    }

    private func extractTag(from url: URL, repo: String) -> String? {
        let path = url.path
        let prefix = "/\(repo)/releases/tag/"
        guard path.lowercased().hasPrefix(prefix.lowercased()) else { return nil }
        let tag = String(path.dropFirst(prefix.count))
            .trimmingCharacters(in: CharacterSet(charactersIn: "/ "))
        guard !tag.isEmpty, !tag.contains("/"), !tag.contains("..") else { return nil }
        return tag
    }

    private func sha256SumsContainsAsset(_ text: String, assetName: String) -> Bool {
        let target = assetName.lowercased()
        for rawLine in text.split(whereSeparator: \.isNewline) {
            let line = rawLine.trimmingCharacters(in: .whitespaces)
            guard !line.isEmpty, !line.hasPrefix("#") else { continue }
            let parts = line.split(maxSplits: 1, whereSeparator: \.isWhitespace)
            guard parts.count == 2, parts[0].count == 64 else { continue }
            var name = parts[1].trimmingCharacters(in: .whitespaces)
            if name.hasPrefix("*") { name.removeFirst() }
            if name.hasPrefix("./") { name.removeFirst(2) }
            if name.lowercased() == target { return true }
        }
        return false
    }

    func installUpdate() {
        DispatchQueue.main.async { [weak self] in
            guard let self = self, !self.isBusy else { return }
            guard let release = self.pendingRelease else {
                self.updateState(
                    state: "error",
                    latestVersion: self.otaState.latestVersion,
                    updateAvailable: false,
                    message: "Chưa có thông tin bản cập nhật để tải. Hãy kiểm tra lại.",
                    progressPercent: 0
                )
                return
            }

            let targetAppURL = Bundle.main.bundleURL
            let targetParentURL = targetAppURL.deletingLastPathComponent()
            guard FileManager.default.isWritableFile(atPath: targetParentURL.path) else {
                self.updateState(
                    state: "error",
                    latestVersion: release.version,
                    updateAvailable: true,
                    message: "Không có quyền ghi tại \(targetParentURL.path). Hãy chuyển zGo.app vào thư mục Ứng dụng hoặc thư mục có quyền ghi.",
                    progressPercent: 0
                )
                return
            }

            self.isBusy = true
            self.updateState(
                state: "downloading",
                latestVersion: release.version,
                updateAvailable: true,
                message: "Đang tải \(release.assetName)...",
                progressPercent: 5
            )

            self.downloadAndInstall(release: release, targetAppURL: targetAppURL)
        }
    }

    // MARK: - Private helpers

    private func handleReleaseJSON(_ body: String) {
        let parsedPtr: UnsafeMutablePointer<CChar>? = body.withCString { bodyPtr in
            currentVersion.withCString { curPtr in
                Self.assetFileName.withCString { assetPtr in
                    zgo_ota_parse_release_json(bodyPtr, curPtr, assetPtr)
                }
            }
        }
        guard let ptr = parsedPtr else {
            updateState(
                state: "error",
                latestVersion: "",
                updateAvailable: false,
                message: "Không phân tích được thông tin bản phát hành.",
                progressPercent: 0
            )
            return
        }
        defer { zgo_string_free(ptr) }

        let jsonStr = String(cString: ptr)
        guard let data = jsonStr.data(using: .utf8),
              let obj = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let status = obj["status"] as? String
        else {
            updateState(
                state: "error",
                latestVersion: "",
                updateAvailable: false,
                message: "Dữ liệu bản phát hành không đúng định dạng.",
                progressPercent: 0
            )
            return
        }

        switch status {
        case "up_to_date":
            pendingRelease = nil
            updateState(
                state: "up_to_date",
                latestVersion: currentVersion,
                updateAvailable: false,
                message: "Bạn đang dùng phiên bản mới nhất (v\(currentVersion)).",
                progressPercent: 0
            )

        case "update_available":
            guard let releaseObj = obj["release"] as? [String: Any],
                  let version = releaseObj["version"] as? String
            else {
                updateState(
                    state: "error",
                    latestVersion: "",
                    updateAvailable: false,
                    message: "Thiếu thông tin phiên bản trong bản phát hành.",
                    progressPercent: 0
                )
                return
            }

            guard let assetObj = releaseObj["asset"] as? [String: Any],
                  let assetName = assetObj["name"] as? String,
                  let assetURLStr = assetObj["url"] as? String,
                  let assetURL = URL(string: assetURLStr),
                  assetURL.scheme?.lowercased() == "https",
                  let sumsURLStr = releaseObj["sha256sums_url"] as? String,
                  let sumsURL = URL(string: sumsURLStr),
                  sumsURL.scheme?.lowercased() == "https"
            else {
                pendingRelease = nil
                updateState(
                    state: "error",
                    latestVersion: version,
                    updateAvailable: true,
                    message: "Phát hiện v\(version) nhưng thiếu gói \(Self.assetFileName) hoặc \(Self.sha256FileName).",
                    progressPercent: 0
                )
                return
            }

            let size = (assetObj["size"] as? NSNumber)?.int64Value ?? 0
            pendingRelease = ParsedRelease(
                version: version,
                assetName: assetName,
                assetURL: assetURL,
                assetSize: size,
                sha256SumsURL: sumsURL
            )
            updateState(
                state: "available",
                latestVersion: version,
                updateAvailable: true,
                message: "Có bản cập nhật mới v\(version). Nhấn để tải về và xác minh SHA-256.",
                progressPercent: 0
            )

        default:
            let errMsg = (obj["message"] as? String) ?? "Không thể kiểm tra cập nhật."
            updateState(
                state: "error",
                latestVersion: "",
                updateAvailable: false,
                message: errMsg,
                progressPercent: 0
            )
        }
    }

    private func downloadAndInstall(release: ParsedRelease, targetAppURL: URL) {
        let fm = FileManager.default
        let updatesDir = updatesCacheDirectory()

        do {
            try fm.createDirectory(at: updatesDir, withIntermediateDirectories: true)
        } catch {
            finishWithError("Không tạo được thư mục tạm cập nhật: \(error.localizedDescription)", release: release)
            return
        }

        let zipDest = updatesDir.appendingPathComponent(Self.assetFileName)
        let sumsDest = updatesDir.appendingPathComponent(Self.sha256FileName)
        try? fm.removeItem(at: zipDest)
        try? fm.removeItem(at: sumsDest)

        // 1) Download SHA256SUMS.txt first (small file).
        var sumsRequest = URLRequest(url: release.sha256SumsURL)
        sumsRequest.setValue("zGo/\(currentVersion)", forHTTPHeaderField: "User-Agent")

        let sumsTask = session.dataTask(with: sumsRequest) { [weak self] data, response, error in
            guard let self = self else { return }
            if let error = error {
                self.finishWithError("Không tải được \(Self.sha256FileName): \(error.localizedDescription)", release: release)
                return
            }
            if let http = response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
                self.finishWithError("Lỗi tải \(Self.sha256FileName) (HTTP \(http.statusCode)).", release: release)
                return
            }
            guard let sumsData = data,
                  let sumsText = String(data: sumsData, encoding: .utf8),
                  !sumsText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            else {
                self.finishWithError("Nội dung \(Self.sha256FileName) rỗng hoặc không hợp lệ.", release: release)
                return
            }

            do {
                try sumsData.write(to: sumsDest, options: .atomic)
            } catch {
                self.finishWithError("Không lưu được \(Self.sha256FileName): \(error.localizedDescription)", release: release)
                return
            }

            // 2) Download zGo-macos.zip with progress updates.
            self.startZipDownload(release: release, zipDest: zipDest, sumsText: sumsText, targetAppURL: targetAppURL)
        }
        activeTask = sumsTask
        sumsTask.resume()
    }

    private func startZipDownload(
        release: ParsedRelease,
        zipDest: URL,
        sumsText: String,
        targetAppURL: URL
    ) {
        downloadCompletion = { [weak self] result in
            guard let self = self else { return }
            switch result {
            case .failure(let error):
                self.finishWithError("Tải bản cập nhật thất bại: \(error.localizedDescription)", release: release)
            case .success(let tempURL):
                self.verifyExtractAndRelaunch(
                    tempZipURL: tempURL,
                    zipDest: zipDest,
                    sumsText: sumsText,
                    release: release,
                    targetAppURL: targetAppURL
                )
            }
        }

        var request = URLRequest(url: release.assetURL)
        request.setValue("zGo/\(currentVersion)", forHTTPHeaderField: "User-Agent")
        let task = session.downloadTask(with: request)
        activeTask = task
        task.resume()
    }

    private func verifyExtractAndRelaunch(
        tempZipURL: URL,
        zipDest: URL,
        sumsText: String,
        release: ParsedRelease,
        targetAppURL: URL
    ) {
        let fm = FileManager.default
        do {
            try? fm.removeItem(at: zipDest)
            try fm.moveItem(at: tempZipURL, to: zipDest)
        } catch {
            finishWithError("Không lưu được gói cập nhật: \(error.localizedDescription)", release: release)
            return
        }

        updateState(
            state: "verifying",
            latestVersion: release.version,
            updateAvailable: true,
            message: "Đang xác minh chữ ký SHA-256...",
            progressPercent: 92
        )

        let verified: Bool = zipDest.path.withCString { pathPtr in
            sumsText.withCString { sumsPtr in
                release.assetName.withCString { assetPtr in
                    zgo_ota_verify_sha256(pathPtr, sumsPtr, assetPtr)
                }
            }
        }

        guard verified else {
            try? fm.removeItem(at: zipDest)
            finishWithError("Xác minh SHA-256 thất bại. Đã hủy bản cập nhật để đảm bảo an toàn.", release: release)
            return
        }

        let extractDir = updatesCacheDirectory().appendingPathComponent("extracted-\(UUID().uuidString)", isDirectory: true)
        do {
            try fm.createDirectory(at: extractDir, withIntermediateDirectories: true)
            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: "/usr/bin/ditto")
            proc.arguments = ["-xk", zipDest.path, extractDir.path]
            try proc.run()
            proc.waitUntilExit()
            guard proc.terminationStatus == 0 else {
                try? fm.removeItem(at: extractDir)
                finishWithError("Không giải nén được gói cập nhật (mã lỗi \(proc.terminationStatus)).", release: release)
                return
            }
        } catch {
            try? fm.removeItem(at: extractDir)
            finishWithError("Lỗi giải nén gói cập nhật: \(error.localizedDescription)", release: release)
            return
        }

        guard let stagedAppURL = findAppBundle(in: extractDir) else {
            try? fm.removeItem(at: extractDir)
            finishWithError("Không tìm thấy zGo.app bên trong gói cập nhật.", release: release)
            return
        }

        guard UpdateSignature.isTrusted(stagedAppURL) else {
            try? fm.removeItem(at: extractDir)
            finishWithError("Gói cập nhật không mang chữ ký của zGo đang dùng. Đã hủy để bảo vệ máy và giữ quyền đã cấp.", release: release)
            return
        }

        // Write a small shell script to swap the bundle after zGo exits and relaunch cleanly.
        let pid = ProcessInfo.processInfo.processIdentifier
        let scriptURL = updatesCacheDirectory().appendingPathComponent("apply-update.sh")
        let targetPath = targetAppURL.path
        let stagedPath = stagedAppURL.path
        let extractPath = extractDir.path
        let backupPath = targetAppURL.deletingLastPathComponent()
            .appendingPathComponent(".zGo-backup-\(pid).app").path

        let script = """
        #!/bin/sh
        PID="$1"
        STAGED="$2"
        TARGET="$3"
        BACKUP="$4"
        EXTRACT_DIR="$5"

        while kill -0 "$PID" 2>/dev/null; do
          sleep 0.2
        done

        rm -rf "$BACKUP"
        if [ -d "$TARGET" ]; then
          mv "$TARGET" "$BACKUP" || exit 1
        fi
        if mv "$STAGED" "$TARGET"; then
          rm -rf "$BACKUP"
          rm -rf "$EXTRACT_DIR"
          open -a "$TARGET"
        else
          if [ -d "$BACKUP" ]; then
            mv "$BACKUP" "$TARGET"
          fi
          exit 1
        fi
        """

        do {
            try script.write(to: scriptURL, atomically: true, encoding: .utf8)
            try fm.setAttributes([.posixPermissions: 0o755], ofItemAtPath: scriptURL.path)
        } catch {
            try? fm.removeItem(at: extractDir)
            finishWithError("Không chuẩn bị được tác vụ cập nhật: \(error.localizedDescription)", release: release)
            return
        }

        updateState(
            state: "ready_to_restart",
            latestVersion: release.version,
            updateAvailable: true,
            message: "Đã xác minh v\(release.version). Đang khởi động lại zGo...",
            progressPercent: 100
        )

        DispatchQueue.main.asyncAfter(deadline: .now() + 0.5) {
            let helper = Process()
            helper.executableURL = URL(fileURLWithPath: "/bin/sh")
            helper.arguments = [scriptURL.path, "\(pid)", stagedPath, targetPath, backupPath, extractPath]
            helper.standardOutput = FileHandle.nullDevice
            helper.standardError = FileHandle.nullDevice
            do {
                try helper.run()
                NSApp.terminate(nil)
            } catch {
                self.finishWithError("Không thể khởi chạy trình cập nhật: \(error.localizedDescription)", release: release)
            }
        }
    }

    private func findAppBundle(in dir: URL) -> URL? {
        let direct = dir.appendingPathComponent("zGo.app", isDirectory: true)
        if FileManager.default.fileExists(atPath: direct.path) {
            return direct
        }
        guard let items = try? FileManager.default.contentsOfDirectory(
            at: dir,
            includingPropertiesForKeys: nil,
            options: [.skipsHiddenFiles]
        ) else {
            return nil
        }
        for item in items where item.pathExtension.lowercased() == "app" {
            return item
        }
        for item in items {
            let nested = item.appendingPathComponent("zGo.app", isDirectory: true)
            if FileManager.default.fileExists(atPath: nested.path) {
                return nested
            }
        }
        return nil
    }

    private func updatesCacheDirectory() -> URL {
        let caches = FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Library/Caches", isDirectory: true)
        return caches.appendingPathComponent("zGo/updates", isDirectory: true)
    }

    private func isValidRepoSlug(_ slug: String) -> Bool {
        let parts = slug.split(separator: "/")
        guard parts.count == 2 else { return false }
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: "-_."))
        return parts.allSatisfy { part in
            !part.isEmpty && part != "." && part != ".." && part.unicodeScalars.allSatisfy { allowed.contains($0) }
        }
    }

    private func finishWithError(_ message: String, release: ParsedRelease) {
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            self.isBusy = false
            self.activeTask = nil
            self.downloadCompletion = nil
            self.updateState(
                state: "error",
                latestVersion: release.version,
                updateAvailable: true,
                message: message,
                progressPercent: 0
            )
        }
    }

    private func updateState(
        state: String,
        latestVersion: String,
        updateAvailable: Bool,
        message: String,
        progressPercent: Int
    ) {
        DispatchQueue.main.async { [weak self] in
            guard let self = self else { return }
            self.otaState.state = state
            self.otaState.currentVersion = self.currentVersion
            self.otaState.latestVersion = latestVersion
            self.otaState.updateAvailable = updateAvailable
            self.otaState.message = message
            self.otaState.progressPercent = max(0, min(100, progressPercent))
            self.onStateChanged?()
        }
    }

    // MARK: - URLSessionDownloadDelegate

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didWriteData bytesWritten: Int64,
        totalBytesWritten: Int64,
        totalBytesExpectedToWrite: Int64
    ) {
        let expected = totalBytesExpectedToWrite > 0
            ? totalBytesExpectedToWrite
            : (pendingRelease?.assetSize ?? 0)
        guard expected > 0 else { return }
        let ratio = Double(totalBytesWritten) / Double(expected)
        let pct = max(5, min(90, Int((ratio * 85.0).rounded()) + 5))
        DispatchQueue.main.async { [weak self] in
            guard let self = self, self.otaState.state == "downloading" else { return }
            if pct != self.otaState.progressPercent {
                self.otaState.progressPercent = pct
                self.onStateChanged?()
            }
        }
    }

    func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didFinishDownloadingTo location: URL
    ) {
        if let http = downloadTask.response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
            let cb = downloadCompletion
            downloadCompletion = nil
            let err = NSError(
                domain: "ZgoUpdater",
                code: http.statusCode,
                userInfo: [NSLocalizedDescriptionKey: "Máy chủ trả về mã lỗi HTTP \(http.statusCode)."]
            )
            cb?(.failure(err))
            return
        }

        // Move immediately out of URLSession's ephemeral location before delegate returns.
        let tmpCopy = updatesCacheDirectory().appendingPathComponent("dl-\(UUID().uuidString).zip")
        do {
            try FileManager.default.createDirectory(at: updatesCacheDirectory(), withIntermediateDirectories: true)
            try FileManager.default.moveItem(at: location, to: tmpCopy)
            let cb = downloadCompletion
            downloadCompletion = nil
            cb?(.success(tmpCopy))
        } catch {
            let cb = downloadCompletion
            downloadCompletion = nil
            cb?(.failure(error))
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        guard let error = error, let cb = downloadCompletion else { return }
        downloadCompletion = nil
        cb(.failure(error))
    }
}
