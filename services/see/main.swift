// Nexonic AI screen helper: when the user asks, captures the window they were
// working in (the frontmost window that is not Nexonic AI) once, reads its text
// with Apple's Vision framework on the Mac, and prints one JSON line.
//
//   nexonic-see look <exclude-pid>
//
// The picture is returned only as a small preview for the user to check; it is
// never written to disk. Only the recognised text goes to Sharee and Nexa, and
// only after the user sends it.

import AppKit
import CoreGraphics
import Foundation
import ScreenCaptureKit
import Vision

let previewWidth = 960.0
let maxChars = 12_000

func emit(_ object: [String: Any]) {
    guard let data = try? JSONSerialization.data(withJSONObject: object),
          var line = String(data: data, encoding: .utf8)
    else { return }
    line += "\n"
    FileHandle.standardOutput.write(line.data(using: .utf8)!)
}

func fail(_ message: String, code: String) -> Never {
    emit(["type": "error", "message": message, "code": code])
    exit(1)
}

struct Target {
    let windowID: CGWindowID
    let app: String
    let title: String
}

/// The topmost normal window on screen that does not belong to `excludePid`
/// (CGWindowList is ordered front to back).
func frontWindow(excluding excludePid: pid_t) -> Target? {
    guard let list = CGWindowListCopyWindowInfo([.optionOnScreenOnly, .excludeDesktopElements], kCGNullWindowID)
        as? [[String: Any]] else { return nil }
    for w in list {
        guard (w[kCGWindowLayer as String] as? Int) == 0,
              let pid = w[kCGWindowOwnerPID as String] as? pid_t, pid != excludePid,
              let id = w[kCGWindowNumber as String] as? CGWindowID,
              let bounds = w[kCGWindowBounds as String] as? [String: CGFloat],
              (bounds["Width"] ?? 0) >= 120, (bounds["Height"] ?? 0) >= 80
        else { continue }
        let app = w[kCGWindowOwnerName as String] as? String ?? "App"
        if app == "Window Server" || app == "Dock" { continue }
        return Target(windowID: id, app: app, title: w[kCGWindowName as String] as? String ?? "")
    }
    return nil
}

func recognise(_ image: CGImage) throws -> [String] {
    let request = VNRecognizeTextRequest()
    request.recognitionLevel = .accurate
    request.usesLanguageCorrection = true
    request.automaticallyDetectsLanguage = true
    try VNImageRequestHandler(cgImage: image, options: [:]).perform([request])
    let observations = request.results ?? []
    // Reading order: top to bottom, then left to right (Vision's origin is bottom-left).
    let sorted = observations.sorted {
        let a = $0.boundingBox, b = $1.boundingBox
        if abs(a.midY - b.midY) > 0.01 { return a.midY > b.midY }
        return a.minX < b.minX
    }
    return sorted.compactMap { $0.topCandidates(1).first?.string }
}

func preview(_ image: CGImage) -> String? {
    let scale = min(1, previewWidth / Double(image.width))
    let w = Int(Double(image.width) * scale), h = Int(Double(image.height) * scale)
    guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: 0,
                              space: CGColorSpaceCreateDeviceRGB(),
                              bitmapInfo: CGImageAlphaInfo.noneSkipLast.rawValue) else { return nil }
    ctx.interpolationQuality = .high
    ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
    guard let small = ctx.makeImage() else { return nil }
    let rep = NSBitmapImageRep(cgImage: small)
    guard let jpeg = rep.representation(using: .jpeg, properties: [.compressionFactor: 0.72]) else { return nil }
    return "data:image/jpeg;base64," + jpeg.base64EncodedString()
}

func look(excludePid: pid_t) async {
    guard CGPreflightScreenCaptureAccess() else {
        // Shows the macOS prompt (or opens the setting) the first time.
        _ = CGRequestScreenCaptureAccess()
        fail("Allow Nexonic AI in System Settings → Privacy & Security → Screen & System Audio Recording, then try again.",
             code: "screenDenied")
    }
    guard #available(macOS 14.0, *) else {
        fail("Looking at the screen needs macOS 14 or newer.", code: "osTooOld")
    }
    guard let target = frontWindow(excluding: excludePid) else {
        fail("There is no other window on screen to look at.", code: "noWindow")
    }
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        guard let window = content.windows.first(where: { $0.windowID == target.windowID }) else {
            fail("That window could not be captured.", code: "noWindow")
        }
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let config = SCStreamConfiguration()
        let scale = Double(NSScreen.main?.backingScaleFactor ?? 2)
        config.width = Int(window.frame.width * scale)
        config.height = Int(window.frame.height * scale)
        config.showsCursor = false
        let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
        let lines = try recognise(image)
        var text = lines.joined(separator: "\n")
        let truncated = text.count > maxChars
        if truncated { text = String(text.prefix(maxChars)) }
        emit([
            "type": "seen",
            "app": target.app,
            "title": target.title,
            "text": text,
            "lines": lines.count,
            "truncated": truncated,
            "preview": preview(image) ?? "",
        ])
        exit(0)
    } catch {
        fail("The window could not be captured: \(error.localizedDescription)", code: "capture")
    }
}

let args = CommandLine.arguments
switch args.count > 1 ? args[1] : "" {
case "look":
    let pid = pid_t(args.count > 2 ? args[2] : "") ?? -1
    Task { await look(excludePid: pid) }
    dispatchMain()
case "check":
    // Used by CI: the frameworks load and permission state can be read.
    emit(["type": "check", "screen": CGPreflightScreenCaptureAccess()])
default:
    FileHandle.standardError.write("usage: nexonic-see look <exclude-pid> | check\n".data(using: .utf8)!)
    exit(2)
}
