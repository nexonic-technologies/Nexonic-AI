// Nexonic AI context helper: when the user asks, reads something they chose
// and prints one JSON line.
//
//   nexonic-see look <exclude-pid>       the window they were working in: captured
//                                        once, text read with Apple Vision
//   nexonic-see selection <exclude-pid>  the text selected in that app (Accessibility)
//   nexonic-see read <file>              the text of a document (txt, md, pdf, docx,
//                                        rtf, html, …) with PDFKit / AppKit
//   nexonic-see camera                   one photo from the camera when the user asks
//                                        (e.g. a page held up), text read with Vision
//   nexonic-see act <exclude-pid> type <text>   types the text into the app the
//   nexonic-see act <exclude-pid> keys <combo>  user was working in, presses a key
//   nexonic-see act <exclude-pid> click <name>  combination there, or clicks the
//                                        button or menu item with that name
//                                        (Computer Control; the user confirmed it)
//
// The picture is returned only as a small preview for the user to check; it is
// never written to disk. Only the recognised text goes to Core, and
// only after the user sends it.

import AppKit
import ApplicationServices
import AVFoundation
import CoreGraphics
import Foundation
import PDFKit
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
    let pid: pid_t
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
        return Target(pid: pid, windowID: id, app: app, title: w[kCGWindowName as String] as? String ?? "")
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

/// The text selected in the app the user was working in (needs Accessibility).
func selection(excludePid: pid_t) -> Never {
    let prompt = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
    guard AXIsProcessTrustedWithOptions(prompt) else {
        fail("Allow Nexonic AI in System Settings → Privacy & Security → Accessibility, then try again.", code: "axDenied")
    }
    guard let target = frontWindow(excluding: excludePid) else {
        fail("There is no other app on screen to read a selection from.", code: "noWindow")
    }
    let app = AXUIElementCreateApplication(target.pid)
    var focused: CFTypeRef?
    guard AXUIElementCopyAttributeValue(app, kAXFocusedUIElementAttribute as CFString, &focused) == .success,
          let element = focused, CFGetTypeID(element) == AXUIElementGetTypeID()
    else {
        fail("\(target.app) did not say what is selected. Select some text there and try again.", code: "noSelection")
    }
    var selected: CFTypeRef?
    AXUIElementCopyAttributeValue(element as! AXUIElement, kAXSelectedTextAttribute as CFString, &selected)
    let text = (selected as? String)?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
    guard !text.isEmpty else {
        fail("Nothing is selected in \(target.app). Select some text there and try again.", code: "noSelection")
    }
    let truncated = text.count > maxChars
    emit(["type": "selection", "app": target.app, "title": target.title,
          "text": truncated ? String(text.prefix(maxChars)) : text, "truncated": truncated])
    exit(0)
}

/// The text of a document the user chose.
func readFile(_ path: String) -> Never {
    let url = URL(fileURLWithPath: path)
    let ext = url.pathExtension.lowercased()
    var text: String?
    var pages: Int?
    switch ext {
    case "pdf":
        if let doc = PDFDocument(url: url) {
            pages = doc.pageCount
            text = doc.string
        }
    case "txt", "md", "markdown", "csv", "tsv", "json", "log", "xml", "yaml", "yml":
        text = (try? String(contentsOf: url, encoding: .utf8)) ?? (try? String(contentsOf: url, encoding: .isoLatin1))
    default:
        // docx, doc, rtf, rtfd, odt, html, webarchive: AppKit's document readers.
        text = (try? NSAttributedString(url: url, options: [:], documentAttributes: nil))?.string
    }
    guard let full = text?.trimmingCharacters(in: .whitespacesAndNewlines), !full.isEmpty else {
        fail("No text could be read from this file. Scanned PDFs and images are not read yet.", code: "noText")
    }
    let truncated = full.count > maxChars
    var out: [String: Any] = ["type": "file", "name": url.lastPathComponent,
                              "text": truncated ? String(full.prefix(maxChars)) : full, "truncated": truncated]
    if let pages { out["pages"] = pages }
    emit(out)
    exit(0)
}

/// One frame from the default camera, after a moment for exposure to settle.
final class OneFrame: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
    let session = AVCaptureSession()
    let queue = DispatchQueue(label: "camera")
    var frames = 0
    var done: ((CGImage) -> Void)?

    func start(_ done: @escaping (CGImage) -> Void) {
        self.done = done
        guard let device = AVCaptureDevice.default(for: .video),
              let input = try? AVCaptureDeviceInput(device: device), session.canAddInput(input)
        else { fail("No camera is available.", code: "noCamera") }
        session.sessionPreset = .high
        session.addInput(input)
        let output = AVCaptureVideoDataOutput()
        output.videoSettings = [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA]
        output.setSampleBufferDelegate(self, queue: queue)
        guard session.canAddOutput(output) else { fail("The camera could not start.", code: "camera") }
        session.addOutput(output)
        session.startRunning()
    }

    private let ciContext = CIContext()
    private var captured = false

    func captureOutput(_ output: AVCaptureOutput, didOutput sample: CMSampleBuffer, from connection: AVCaptureConnection) {
        frames += 1
        // About a second of frames lets exposure and focus settle.
        guard !captured, frames >= 30, let buffer = CMSampleBufferGetImageBuffer(sample) else { return }
        let ci = CIImage(cvPixelBuffer: buffer)
        guard let image = ciContext.createCGImage(ci, from: ci.extent) else { return }
        captured = true
        session.stopRunning()
        done?(image)
    }
}

var cameraGrab: OneFrame?

/// The user asked to show something to the camera: one photo, its text read on the Mac.
func camera() {
    AVCaptureDevice.requestAccess(for: .video) { granted in
        guard granted else {
            fail("Camera access is off for Nexonic AI. Allow it in System Settings → Privacy & Security → Camera.", code: "cameraDenied")
        }
        DispatchQueue.main.async {
            let grab = OneFrame()
            grab.start { image in
                do {
                    let lines = try recognise(image)
                    var text = lines.joined(separator: "\n")
                    let truncated = text.count > maxChars
                    if truncated { text = String(text.prefix(maxChars)) }
                    emit(["type": "camera", "text": text, "lines": lines.count, "truncated": truncated, "preview": preview(image) ?? ""])
                    exit(0)
                } catch {
                    fail("The photo could not be read: \(error.localizedDescription)", code: "camera")
                }
            }
            // Keep the grabber alive until it answers.
            cameraGrab = grab
            DispatchQueue.main.asyncAfter(deadline: .now() + 15) {
                fail("The camera did not deliver a picture.", code: "camera")
            }
        }
    }
    dispatchMain()
}

// MARK: - Computer Control: typing, keys and clicking (only after the user confirmed)

func needAccessibility() {
    let prompt = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
    guard AXIsProcessTrustedWithOptions(prompt) else {
        fail("Allow Nexonic AI in System Settings → Privacy & Security → Accessibility, then try again.", code: "axDenied")
    }
}

/// Brings the app the user was working in to the front and returns it.
func activateTarget(excludePid: pid_t) -> Target {
    guard let target = frontWindow(excluding: excludePid),
          let app = NSRunningApplication(processIdentifier: target.pid)
    else { fail("There is no other app on screen to act in.", code: "noWindow") }
    app.activate(options: [.activateIgnoringOtherApps])
    Thread.sleep(forTimeInterval: 0.35)
    return target
}

let keyCodes: [String: CGKeyCode] = [
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12,
    "w": 13, "e": 14, "r": 15, "y": 16, "t": 17, "1": 18, "2": 19, "3": 20, "4": 21, "6": 22, "5": 23,
    "9": 25, "7": 26, "8": 28, "0": 29, "o": 31, "u": 32, "i": 34, "p": 35, "l": 37, "j": 38, "k": 40,
    "n": 45, "m": 46, "return": 36, "enter": 36, "tab": 48, "space": 49, "delete": 51, "backspace": 51,
    "escape": 53, "esc": 53, "left": 123, "right": 124, "down": 125, "up": 126, ",": 43, ".": 47, "/": 44,
    "-": 27, "=": 24, "[": 33, "]": 30, ";": 41, "'": 39,
]

/// "cmd+shift+s" → (key code, flags), or nil if it is not a key we know.
func parseCombo(_ combo: String) -> (CGKeyCode, CGEventFlags)? {
    var flags: CGEventFlags = []
    var key: CGKeyCode?
    for raw in combo.lowercased().split(separator: "+") {
        let part = raw.trimmingCharacters(in: .whitespaces)
        switch part {
        case "cmd", "command", "⌘": flags.insert(.maskCommand)
        case "shift", "⇧": flags.insert(.maskShift)
        case "alt", "option", "opt", "⌥": flags.insert(.maskAlternate)
        case "ctrl", "control", "⌃": flags.insert(.maskControl)
        default:
            guard key == nil, let code = keyCodes[part] else { return nil }
            key = code
        }
    }
    guard let key else { return nil }
    return (key, flags)
}

func post(_ code: CGKeyCode, _ flags: CGEventFlags) {
    let src = CGEventSource(stateID: .combinedSessionState)
    for down in [true, false] {
        let e = CGEvent(keyboardEventSource: src, virtualKey: code, keyDown: down)
        e?.flags = flags
        e?.post(tap: .cghidEventTap)
        usleep(12_000)
    }
}

func typeText(_ text: String) {
    let src = CGEventSource(stateID: .combinedSessionState)
    for ch in text {
        if ch == "\n" { post(36, []); continue }
        let units = Array(String(ch).utf16)
        for down in [true, false] {
            let e = CGEvent(keyboardEventSource: src, virtualKey: 0, keyDown: down)
            e?.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
            e?.post(tap: .cghidEventTap)
        }
        usleep(6_000)
    }
}

func axString(_ el: AXUIElement, _ attr: String) -> String? {
    var v: CFTypeRef?
    guard AXUIElementCopyAttributeValue(el, attr as CFString, &v) == .success else { return nil }
    return v as? String
}

/// The first pressable element called `name` (buttons, menu items, links, …),
/// searched breadth-first in the app's windows and menu bar.
func findPressable(in app: AXUIElement, named name: String) -> AXUIElement? {
    let want = name.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
    let roles: Set<String> = ["AXButton", "AXMenuItem", "AXMenuBarItem", "AXCheckBox", "AXRadioButton",
                              "AXLink", "AXPopUpButton", "AXMenuButton", "AXTab", "AXDisclosureTriangle"]
    var queue: [AXUIElement] = []
    for attr in [kAXFocusedWindowAttribute, kAXMainWindowAttribute, kAXMenuBarAttribute] {
        var v: CFTypeRef?
        if AXUIElementCopyAttributeValue(app, attr as CFString, &v) == .success, let v, CFGetTypeID(v) == AXUIElementGetTypeID() {
            queue.append(v as! AXUIElement)
        }
    }
    var seen = 0
    while !queue.isEmpty && seen < 4000 {
        let el = queue.removeFirst()
        seen += 1
        if let role = axString(el, kAXRoleAttribute), roles.contains(role) {
            for attr in [kAXTitleAttribute, kAXDescriptionAttribute, "AXIdentifier"] {
                if let t = axString(el, attr), t.lowercased().trimmingCharacters(in: .whitespaces) == want { return el }
            }
        }
        var kids: CFTypeRef?
        if AXUIElementCopyAttributeValue(el, kAXChildrenAttribute as CFString, &kids) == .success,
           let arr = kids as? [AXUIElement] { queue.append(contentsOf: arr) }
    }
    return nil
}

func act(excludePid: pid_t, kind: String, value: String) -> Never {
    needAccessibility()
    switch kind {
    case "type":
        guard !value.isEmpty, value.count <= 2000 else { fail("Nothing to type, or too much (2,000 characters at most).", code: "bad") }
        let target = activateTarget(excludePid: excludePid)
        typeText(value)
        emit(["type": "act", "app": target.app, "did": "Typed \(value.count) characters in \(target.app)"])
    case "keys":
        guard let (code, flags) = parseCombo(value) else { fail("\(value) is not a key combination I know.", code: "bad") }
        let target = activateTarget(excludePid: excludePid)
        post(code, flags)
        emit(["type": "act", "app": target.app, "did": "Pressed \(value) in \(target.app)"])
    case "click":
        let target = activateTarget(excludePid: excludePid)
        let app = AXUIElementCreateApplication(target.pid)
        guard let el = findPressable(in: app, named: value) else {
            fail("There is no button or menu item called \"\(value)\" in \(target.app).", code: "notFound")
        }
        guard AXUIElementPerformAction(el, kAXPressAction as CFString) == .success else {
            fail("\(target.app) did not let me click \"\(value)\".", code: "press")
        }
        emit(["type": "act", "app": target.app, "did": "Clicked \"\(value)\" in \(target.app)"])
    default:
        fail("unknown action \(kind)", code: "bad")
    }
    exit(0)
}

let args = CommandLine.arguments
switch args.count > 1 ? args[1] : "" {
case "look":
    let pid = pid_t(args.count > 2 ? args[2] : "") ?? -1
    Task { await look(excludePid: pid) }
    dispatchMain()
case "selection":
    selection(excludePid: pid_t(args.count > 2 ? args[2] : "") ?? -1)
case "camera":
    camera()
case "read" where args.count > 2:
    readFile(args[2])
case "act" where args.count > 4:
    act(excludePid: pid_t(args[2]) ?? -1, kind: args[3], value: args[4...].joined(separator: " "))
case "check":
    // Used by CI: the frameworks load and permission state can be read.
    emit(["type": "check", "screen": CGPreflightScreenCaptureAccess()])
default:
    FileHandle.standardError.write("usage: nexonic-see look|selection <exclude-pid> | act <exclude-pid> type|keys|click <value> | read <file> | camera | check\n".data(using: .utf8)!)
    exit(2)
}
