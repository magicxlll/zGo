import AppKit
import AVFoundation
import CoreGraphics
import Foundation
import Vision

/// Native macOS Capture Studio service: region/fullscreen screenshots via `screencapture`,
/// auto-copy PNG to `NSPasteboard`, `AVCaptureSession` screen video recording, file saving, and Vision OCR.
final class CaptureService: NSObject, AVCaptureFileOutputRecordingDelegate {
    private var session: AVCaptureSession?
    private var movieOutput: AVCaptureMovieFileOutput?
    private var activeOutputURL: URL?

    var onCaptureReady: (([String: Any]) -> Void)?
    var onRecordingState: (([String: Any]) -> Void)?
    var onOcrText: ((String) -> Void)?
    var onWriteClipboardImage: ((Data) -> Void)?

    static var capturesDirectoryURL: URL {
        let pictures = FileManager.default.urls(for: .picturesDirectory, in: .userDomainMask).first
            ?? URL(fileURLWithPath: NSHomeDirectory()).appendingPathComponent("Pictures", isDirectory: true)
        let dir = pictures.appendingPathComponent("zGo Captures", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    var isRecording: Bool {
        movieOutput?.isRecording == true
    }

    func captureRegion(autoCopy: Bool) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            let tmpURL = FileManager.default.temporaryDirectory
                .appendingPathComponent("zgo-cap-\(UUID().uuidString).png")
            defer { try? FileManager.default.removeItem(at: tmpURL) }

            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
            proc.arguments = ["-i", "-x", tmpURL.path]
            do {
                try proc.run()
                proc.waitUntilExit()
            } catch {
                return
            }
            guard proc.terminationStatus == 0,
                  let pngData = try? Data(contentsOf: tmpURL),
                  !pngData.isEmpty
            else { return }
            self?.finishCapture(pngData: pngData, autoCopy: autoCopy)
        }
    }

    func captureFullscreen(autoCopy: Bool) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            usleep(180_000)
            let tmpURL = FileManager.default.temporaryDirectory
                .appendingPathComponent("zgo-full-\(UUID().uuidString).png")
            defer { try? FileManager.default.removeItem(at: tmpURL) }

            let proc = Process()
            proc.executableURL = URL(fileURLWithPath: "/usr/sbin/screencapture")
            proc.arguments = ["-x", tmpURL.path]
            do {
                try proc.run()
                proc.waitUntilExit()
            } catch {
                return
            }
            guard proc.terminationStatus == 0,
                  let pngData = try? Data(contentsOf: tmpURL),
                  !pngData.isEmpty
            else { return }
            self?.finishCapture(pngData: pngData, autoCopy: autoCopy)
        }
    }

    private func finishCapture(pngData: Data, autoCopy: Bool) {
        var width = 0
        var height = 0
        if let rep = NSBitmapImageRep(data: pngData) {
            width = rep.pixelsWide
            height = rep.pixelsHigh
        }
        var copied = false
        if autoCopy {
            DispatchQueue.main.sync {
                self.onWriteClipboardImage?(pngData)
            }
            copied = true
        }
        let dataURL = "data:image/png;base64,\(pngData.base64EncodedString())"
        DispatchQueue.main.async { [weak self] in
            self?.onCaptureReady?([
                "data_url": dataURL,
                "width": width,
                "height": height,
                "auto_copied": copied,
            ])
        }
    }

    func copyPngBase64(_ base64: String) {
        guard let data = Data(base64Encoded: base64.trimmingCharacters(in: .whitespacesAndNewlines)),
              !data.isEmpty
        else { return }
        DispatchQueue.main.async { [weak self] in
            self?.onWriteClipboardImage?(data)
        }
    }

    func saveCaptureFile(base64: String, filename: String, format: String) -> (Bool, String) {
        guard let data = Data(base64Encoded: base64.trimmingCharacters(in: .whitespacesAndNewlines)),
              !data.isEmpty
        else {
            return (false, "Dữ liệu ảnh không hợp lệ.")
        }
        let ext: String
        switch format.lowercased() {
        case "jpg", "jpeg": ext = "jpg"
        case "webp": ext = "webp"
        default: ext = "png"
        }
        let baseName = (filename as NSString).lastPathComponent
        let cleaned = baseName.filter { $0.isLetter || $0.isNumber || $0 == "-" || $0 == "_" || $0 == " " }
            .trimmingCharacters(in: .whitespaces)
        let stem = cleaned.isEmpty ? "zgo-capture-\(Int(Date().timeIntervalSince1970))" : String(cleaned.prefix(64))
        let dir = Self.capturesDirectoryURL
        var target = dir.appendingPathComponent("\(stem).\(ext)")
        if FileManager.default.fileExists(atPath: target.path) {
            target = dir.appendingPathComponent("\(stem)-\(Int(Date().timeIntervalSince1970)).\(ext)")
        }
        do {
            try data.write(to: target, options: .atomic)
            return (true, target.path)
        } catch {
            return (false, "Không lưu được tệp: \(error.localizedDescription)")
        }
    }

    func ocrPngData(_ data: Data) {
        DispatchQueue.global(qos: .userInitiated).async { [weak self] in
            guard let image = NSImage(data: data),
                  let cgImage = image.cgImage(forProposedRect: nil, context: nil, hints: nil)
            else { return }
            let request = VNRecognizeTextRequest { req, _ in
                let observations = (req.results as? [VNRecognizedTextObservation]) ?? []
                let lines = observations.compactMap { $0.topCandidates(1).first?.string }
                let text = lines.joined(separator: "\n").trimmingCharacters(in: .whitespacesAndNewlines)
                if !text.isEmpty {
                    DispatchQueue.main.async {
                        self?.onOcrText?(text)
                    }
                }
            }
            request.recognitionLevel = .accurate
            request.usesLanguageCorrection = true
            let supported = (try? request.supportedRecognitionLanguages()) ?? []
            let preferred = ["vi-VN", "vi-VT", "en-US"]
            let picked = preferred.filter { supported.contains($0) }
            if !picked.isEmpty {
                request.recognitionLanguages = picked
            }
            let handler = VNImageRequestHandler(cgImage: cgImage, options: [:])
            try? handler.perform([request])
        }
    }

    func startRecording(region: Bool, mic: Bool) {
        guard !isRecording else { return }
        let outURL = Self.capturesDirectoryURL
            .appendingPathComponent("zgo-rec-\(Int(Date().timeIntervalSince1970)).mov")
        let captureSession = AVCaptureSession()
        captureSession.sessionPreset = .high

        guard let screenInput = AVCaptureScreenInput(displayID: CGMainDisplayID()) else {
            DispatchQueue.main.async { [weak self] in
                self?.onRecordingState?(["recording": false, "error": "Không khởi tạo được nguồn quay màn hình."])
            }
            return
        }
        screenInput.capturesCursor = true
        screenInput.capturesMouseClicks = true
        if captureSession.canAddInput(screenInput) {
            captureSession.addInput(screenInput)
        }
        if mic, let audioDev = AVCaptureDevice.default(for: .audio),
           let audioInput = try? AVCaptureDeviceInput(device: audioDev),
           captureSession.canAddInput(audioInput)
        {
            captureSession.addInput(audioInput)
        }
        let output = AVCaptureMovieFileOutput()
        if captureSession.canAddOutput(output) {
            captureSession.addOutput(output)
        } else {
            DispatchQueue.main.async { [weak self] in
                self?.onRecordingState?(["recording": false, "error": "Không thể tạo đầu ra video."])
            }
            return
        }

        self.session = captureSession
        self.movieOutput = output
        self.activeOutputURL = outURL

        DispatchQueue.global(qos: .userInitiated).async {
            captureSession.startRunning()
            output.startRecording(to: outURL, recordingDelegate: self)
        }
    }

    func stopRecording() {
        movieOutput?.stopRecording()
    }

    func fileOutput(
        _ output: AVCaptureFileOutput,
        didFinishRecordingTo outputFileURL: URL,
        from connections: [AVCaptureConnection],
        error: Error?
    ) {
        session?.stopRunning()
        session = nil
        movieOutput = nil
        activeOutputURL = nil

        DispatchQueue.main.async { [weak self] in
            if let error = error, !FileManager.default.fileExists(atPath: outputFileURL.path) {
                self?.onRecordingState?(["recording": false, "error": error.localizedDescription])
            } else {
                self?.onRecordingState?(["recording": false, "path": outputFileURL.path])
            }
        }
    }
}
