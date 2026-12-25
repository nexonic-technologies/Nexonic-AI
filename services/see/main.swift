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
//   nexonic-see serve <exclude-pid>      stays running while Nexo works in an app and
//                                        answers look / screen_ui / act / locate, one JSON
//                                        request per line on stdin (no start-up time, and a
//                                        window that did not change is not read again)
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

/// Something that did not work, in words for the user.
struct HelperError: Error {
    let message: String
    let code: String
}

/// Prints the answer of a one-shot command and ends the helper.
func finish(_ body: () throws -> [String: Any]) -> Never {
    do {
        emit(try body())
        exit(0)
    } catch let e as HelperError {
        fail(e.message, code: e.code)
    } catch {
        fail(error.localizedDescription, code: "failed")
    }
}

struct Target {
    let pid: pid_t
    let windowID: CGWindowID
    let app: String
    let title: String
    let bounds: CGRect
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
        let frame = CGRect(x: bounds["X"] ?? 0, y: bounds["Y"] ?? 0, width: bounds["Width"] ?? 0, height: bounds["Height"] ?? 0)
        return Target(pid: pid, windowID: id, app: app, title: w[kCGWindowName as String] as? String ?? "", bounds: frame)
    }
    return nil
}

/// A line of text read from a picture and where it is (0…1, Vision's bottom-left origin).
struct ReadLine {
    let text: String
    let box: CGRect
}

func recognise(_ image: CGImage) throws -> [String] {
    try recogniseLines(image).map(\.text)
}

func recogniseLines(_ image: CGImage) throws -> [ReadLine] {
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
    return sorted.compactMap { o in
        o.topCandidates(1).first.map { ReadLine(text: $0.string, box: o.boundingBox) }
    }
}

/// A small grey copy of a picture: two equal ones mean the window did not change.
func fingerprint(_ image: CGImage) -> [UInt8] {
    let side = 96
    var pixels = [UInt8](repeating: 0, count: side * side)
    pixels.withUnsafeMutableBytes { raw in
        guard let ctx = CGContext(data: raw.baseAddress, width: side, height: side, bitsPerComponent: 8, bytesPerRow: side,
                                  space: CGColorSpaceCreateDeviceGray(), bitmapInfo: CGImageAlphaInfo.none.rawValue) else { return }
        ctx.interpolationQuality = .medium
        ctx.draw(image, in: CGRect(x: 0, y: 0, width: side, height: side))
    }
    return pixels
}

/// The last look, kept while the helper serves requests.
struct LastLook {
    let windowID: CGWindowID
    let frame: CGRect
    let print: [UInt8]
    let lines: [ReadLine]
    let answer: [String: Any]
}

enum Kept {
    static var look: LastLook?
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

func look(excludePid: pid_t) async throws -> [String: Any] {
    guard CGPreflightScreenCaptureAccess() else {
        // Shows the macOS prompt (or opens the setting) the first time.
        _ = CGRequestScreenCaptureAccess()
        throw HelperError(message: "Allow Nexonic AI in System Settings → Privacy & Security → Screen & System Audio Recording, then try again.",
                          code: "screenDenied")
    }
    guard #available(macOS 14.0, *) else {
        throw HelperError(message: "Looking at the screen needs macOS 14 or newer.", code: "osTooOld")
    }
    guard let target = frontWindow(excluding: excludePid) else {
        throw HelperError(message: "There is no other window on screen to look at.", code: "noWindow")
    }
    do {
        let content = try await SCShareableContent.excludingDesktopWindows(true, onScreenWindowsOnly: true)
        guard let window = content.windows.first(where: { $0.windowID == target.windowID }) else {
            throw HelperError(message: "That window could not be captured.", code: "noWindow")
        }
        let filter = SCContentFilter(desktopIndependentWindow: window)
        let config = SCStreamConfiguration()
        let scale = Double(NSScreen.main?.backingScaleFactor ?? 2)
        config.width = Int(window.frame.width * scale)
        config.height = Int(window.frame.height * scale)
        config.showsCursor = false
        let image = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
        // Reading text takes most of the time: the same picture is not read twice.
        let print = fingerprint(image)
        if let last = Kept.look, last.windowID == target.windowID, last.frame == window.frame, last.print == print {
            var same = last.answer
            same["title"] = target.title
            same["changed"] = false
            return same
        }
        let read = try recogniseLines(image)
        var text = read.map(\.text).joined(separator: "\n")
        let truncated = text.count > maxChars
        if truncated { text = String(text.prefix(maxChars)) }
        // M106: where the picture sits on screen, so Nexo can click a point in it.
        let shot = preview(image) ?? ""
        let pw = min(previewWidth, Double(image.width))
        let ph = Double(image.height) * (pw / Double(image.width))
        let answer: [String: Any] = [
            "type": "seen",
            "app": target.app,
            "title": target.title,
            "text": text,
            "lines": read.count,
            "truncated": truncated,
            "preview": shot,
            "changed": true,
            "frame": ["x": window.frame.minX, "y": window.frame.minY, "w": window.frame.width, "h": window.frame.height,
                      "imageW": Int(pw), "imageH": Int(ph)],
        ]
        Kept.look = LastLook(windowID: target.windowID, frame: window.frame, print: print, lines: read, answer: answer)
        return answer
    } catch let e as HelperError {
        throw e
    } catch {
        throw HelperError(message: "The window could not be captured: \(error.localizedDescription)", code: "capture")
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

/// One frame from the default (or selected) camera, after a moment for exposure to settle.
final class OneFrame: NSObject, AVCaptureVideoDataOutputSampleBufferDelegate {
    let session = AVCaptureSession()
    let queue = DispatchQueue(label: "camera")
    var frames = 0
    var done: ((CGImage) -> Void)?

    func start(deviceId: String? = nil, _ done: @escaping (CGImage) -> Void) {
        self.done = done
        let device: AVCaptureDevice?
        if let id = deviceId, !id.isEmpty, let byId = AVCaptureDevice(uniqueID: id) {
            device = byId
        } else {
            device = AVCaptureDevice.default(for: .video)
        }
        guard let device,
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

func authStatusLabel(_ status: AVAuthorizationStatus) -> String {
    switch status {
    case .authorized: return "granted"
    case .denied: return "denied"
    case .restricted: return "restricted"
    case .notDetermined: return "notDetermined"
    @unknown default: return "unknown"
    }
}

func cameraPositionLabel(_ pos: AVCaptureDevice.Position) -> String {
    switch pos {
    case .front: return "front"
    case .back: return "back"
    default: return "external"
    }
}

func listCameras() -> Never {
    let status = AVCaptureDevice.authorizationStatus(for: .video)
    var types: [AVCaptureDevice.DeviceType] = [.builtInWideAngleCamera]
    if #available(macOS 14.0, *) {
        types.append(contentsOf: [.external, .continuityCamera])
    } else {
        types.append(.externalUnknown)
    }
    let session = AVCaptureDevice.DiscoverySession(deviceTypes: types, mediaType: .video, position: .unspecified)
    let devices: [[String: Any]] = session.devices.map { d in
        [
            "id": d.uniqueID,
            "name": d.localizedName,
            "position": cameraPositionLabel(d.position),
            "connected": d.isConnected,
        ]
    }
    emit([
        "type": "cameras",
        "authorized": status == .authorized,
        "status": authStatusLabel(status),
        "devices": devices,
    ])
    exit(0)
}

func meanLuma(_ image: CGImage) -> Int {
    let w = 32, h = 24
    guard let ctx = CGContext(data: nil, width: w, height: h, bitsPerComponent: 8, bytesPerRow: w * 4,
                              space: CGColorSpaceCreateDeviceRGB(),
                              bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { return 0 }
    ctx.draw(image, in: CGRect(x: 0, y: 0, width: w, height: h))
    guard let ptr = ctx.data?.assumingMemoryBound(to: UInt8.self) else { return 0 }
    var sum = 0.0
    let count = w * h
    for i in 0..<count {
        let off = i * 4
        sum += Double(ptr[off]) * 0.299 + Double(ptr[off + 1]) * 0.587 + Double(ptr[off + 2]) * 0.114
    }
    return Int((sum / Double(count)).rounded())
}

func pointSpread(_ region: VNFaceLandmarkRegion2D?) -> (minX: CGFloat, maxX: CGFloat, minY: CGFloat, maxY: CGFloat, midY: CGFloat)? {
    guard let pts = region?.normalizedPoints, !pts.isEmpty else { return nil }
    var minX = CGFloat.greatestFiniteMagnitude
    var maxX = -CGFloat.greatestFiniteMagnitude
    var minY = CGFloat.greatestFiniteMagnitude
    var maxY = -CGFloat.greatestFiniteMagnitude
    var sumY: CGFloat = 0
    for p in pts {
        if p.x < minX { minX = p.x }
        if p.x > maxX { maxX = p.x }
        if p.y < minY { minY = p.y }
        if p.y > maxY { maxY = p.y }
        sumY += p.y
    }
    return (minX, maxX, minY, maxY, sumY / CGFloat(pts.count))
}

func analyzeFace(_ face: VNFaceObservation) -> (expression: String, eyes: String, yaw: Int, pitch: Int, roll: Int) {
    let yawRad = face.yaw?.doubleValue ?? 0
    let rollRad = face.roll?.doubleValue ?? 0
    var pitchRad = 0.0
    if #available(macOS 12.0, *) {
        pitchRad = face.pitch?.doubleValue ?? 0
    }
    let yaw = Int((yawRad * 180.0 / .pi).rounded())
    let pitch = Int((pitchRad * 180.0 / .pi).rounded())
    let roll = Int((rollRad * 180.0 / .pi).rounded())

    guard let lm = face.landmarks else {
        let dir = yaw > 16 ? "Looking right" : yaw < -16 ? "Looking left" : "Neutral"
        return (dir, "open", yaw, pitch, roll)
    }

    let leftEye = pointSpread(lm.leftEye)
    let rightEye = pointSpread(lm.rightEye)
    let lips = pointSpread(lm.outerLips)
    let leftBrow = pointSpread(lm.leftEyebrow)
    let rightBrow = pointSpread(lm.rightEyebrow)

    var eyeRatios: [CGFloat] = []
    if let le = leftEye, (le.maxX - le.minX) > 0.01 {
        eyeRatios.append((le.maxY - le.minY) / (le.maxX - le.minX))
    }
    if let re = rightEye, (re.maxX - re.minX) > 0.01 {
        eyeRatios.append((re.maxY - re.minY) / (re.maxX - re.minX))
    }
    let avgEye = eyeRatios.isEmpty ? 0.24 : eyeRatios.reduce(0, +) / CGFloat(eyeRatios.count)
    let eyes = avgEye < 0.14 ? "blinking" : avgEye > 0.34 ? "wide" : "open"

    var interOcular: CGFloat = 0.36
    if let le = leftEye, let re = rightEye {
        let lx = (le.minX + le.maxX) * 0.5
        let rx = (re.minX + re.maxX) * 0.5
        interOcular = max(0.15, abs(rx - lx))
    }

    var mouthAspect: CGFloat = 0.2
    var mouthSpanRatio: CGFloat = 0.68
    if let m = lips, (m.maxX - m.minX) > 0.01 {
        let mw = m.maxX - m.minX
        let mh = m.maxY - m.minY
        mouthAspect = mh / mw
        mouthSpanRatio = mw / interOcular
    }

    var browLift: CGFloat = 0.11
    if let le = leftEye, let lb = leftBrow {
        browLift = lb.midY - le.midY
    } else if let re = rightEye, let rb = rightBrow {
        browLift = rb.midY - re.midY
    }

    let expression: String
    if mouthAspect > 0.45 && browLift > 0.15 {
        expression = "Surprised"
    } else if mouthAspect > 0.38 {
        expression = "Speaking / Open"
    } else if mouthSpanRatio > 0.84 {
        expression = "Happy / Smiling"
    } else if browLift < 0.08 {
        expression = "Focused / Serious"
    } else if eyes == "blinking" {
        expression = "Blinking / Relaxed"
    } else if abs(yaw) > 18 {
        expression = yaw > 0 ? "Turned Right" : "Turned Left"
    } else {
        expression = "Calm / Neutral"
    }

    return (expression, eyes, yaw, pitch, roll)
}

func dist2D(_ a: VNRecognizedPoint, _ b: VNRecognizedPoint) -> Double {
    hypot(a.location.x - b.location.x, a.location.y - b.location.y)
}

func classifyHand(_ obs: VNHumanHandPoseObservation) -> [String: Any]? {
    guard let pts = try? obs.recognizedPoints(.all),
          let wrist = pts[.wrist], wrist.confidence > 0.25 else { return nil }

    func isExtended(_ tipKey: VNHumanHandPoseObservation.JointName, _ pipKey: VNHumanHandPoseObservation.JointName) -> Bool {
        guard let tip = pts[tipKey], let pip = pts[pipKey],
              tip.confidence > 0.22, pip.confidence > 0.22 else { return false }
        return dist2D(tip, wrist) > dist2D(pip, wrist) * 1.12
    }

    let thumbExt: Bool = {
        guard let tip = pts[.thumbTip], let ip = pts[.thumbIP], let pinkMcp = pts[.littleMCP],
              tip.confidence > 0.2, ip.confidence > 0.2 else { return false }
        return dist2D(tip, pinkMcp) > dist2D(ip, pinkMcp) * 1.14
    }()
    let indexExt = isExtended(.indexTip, .indexPIP)
    let middleExt = isExtended(.middleTip, .middlePIP)
    let ringExt = isExtended(.ringTip, .ringPIP)
    let littleExt = isExtended(.littleTip, .littlePIP)
    let extendedCount = [thumbExt, indexExt, middleExt, ringExt, littleExt].filter { $0 }.count

    let pinch = (pts[.thumbTip].flatMap { t in pts[.indexTip].map { i in (t, i) } })
        .map { $0.0.confidence > 0.25 && $0.1.confidence > 0.25 && dist2D($0.0, $0.1) < 0.065 } ?? false

    let gesture: String
    if pinch && !middleExt && !ringExt {
        gesture = "Pinch"
    } else if thumbExt && !indexExt && !middleExt && !ringExt && !littleExt,
              let t = pts[.thumbTip], t.location.y > wrist.location.y + 0.06 {
        gesture = "Thumbs Up"
    } else if extendedCount == 0 {
        gesture = "Closed Fist"
    } else if indexExt && !middleExt && !ringExt && !littleExt {
        gesture = "Pointing"
    } else if indexExt && middleExt && !ringExt && !littleExt {
        gesture = "Peace / Two"
    } else if pinch {
        gesture = "OK / Pinch"
    } else if extendedCount >= 4 {
        gesture = "Open Palm"
    } else {
        gesture = "\(extendedCount) Fingers"
    }

    var side = "hand"
    if #available(macOS 12.0, *) {
        switch obs.chirality {
        case .left: side = "left"
        case .right: side = "right"
        default: side = "hand"
        }
    }
    let anchor = pts[.middleMCP] ?? wrist
    return [
        "side": side,
        "gesture": gesture,
        "fingers": extendedCount,
        "x": Double((anchor.location.x * 100).rounded() / 100),
        "y": Double(((1.0 - anchor.location.y) * 100).rounded() / 100),
        "confidence": Int((Double(wrist.confidence) * 100).rounded()),
    ]
}

func cameraDetect(deviceId: String?) {
    AVCaptureDevice.requestAccess(for: .video) { granted in
        guard granted else {
            fail("Camera access is off for Nexonic AI. Allow it in System Settings → Privacy & Security → Camera.", code: "cameraDenied")
        }
        DispatchQueue.main.async {
            let grab = OneFrame()
            grab.start(deviceId: deviceId) { image in
                do {
                    let textReq = VNRecognizeTextRequest()
                    textReq.recognitionLevel = .accurate
                    textReq.usesLanguageCorrection = true
                    textReq.automaticallyDetectsLanguage = true
                    let faceReq = VNDetectFaceLandmarksRequest()
                    let humanReq = VNDetectHumanRectanglesRequest()
                    if #available(macOS 12.0, *) {
                        humanReq.upperBodyOnly = false
                    }
                    let handReq = VNDetectHumanHandPoseRequest()
                    handReq.maximumHandCount = 2
                    let barcodeReq = VNDetectBarcodesRequest()

                    try VNImageRequestHandler(cgImage: image, options: [:]).perform([textReq, faceReq, humanReq, handReq, barcodeReq])

                    let observations = textReq.results ?? []
                    let sorted = observations.sorted {
                        let a = $0.boundingBox, b = $1.boundingBox
                        if abs(a.midY - b.midY) > 0.01 { return a.midY > b.midY }
                        return a.minX < b.minX
                    }
                    let lines = sorted.compactMap { $0.topCandidates(1).first?.string }
                    var text = lines.joined(separator: "\n")
                    let truncated = text.count > maxChars
                    if truncated { text = String(text.prefix(maxChars)) }

                    let faceObs = faceReq.results ?? []
                    let faceCount = faceObs.count
                    var expression = faceCount > 0 ? "Calm / Neutral" : "No face in frame"
                    var eyes = faceCount > 0 ? "open" : "unknown"
                    var headPose: [String: Int]?
                    if let primary = faceObs.first {
                        let analysed = analyzeFace(primary)
                        expression = analysed.expression
                        eyes = analysed.eyes
                        headPose = ["yaw": analysed.yaw, "pitch": analysed.pitch, "roll": analysed.roll]
                    }

                    let hands = (handReq.results ?? []).compactMap(classifyHand)
                    let humanCount = humanReq.results?.count ?? 0
                    let barcodes: [[String: String]] = (barcodeReq.results ?? []).compactMap { b in
                        guard let payload = b.payloadStringValue, !payload.isEmpty else { return nil }
                        return [
                            "symbology": b.symbology.rawValue,
                            "payload": String(payload.prefix(512)),
                        ]
                    }

                    var out: [String: Any] = [
                        "type": "cameraDetect",
                        "text": text,
                        "lines": lines.count,
                        "truncated": truncated,
                        "faces": faceCount,
                        "humans": humanCount,
                        "expression": expression,
                        "eyes": eyes,
                        "hands": hands,
                        "barcodes": barcodes,
                        "luma": meanLuma(image),
                        "preview": preview(image) ?? "",
                    ]
                    if let headPose { out["headPose"] = headPose }
                    emit(out)
                    exit(0)
                } catch {
                    fail("Camera detection failed: \(error.localizedDescription)", code: "camera")
                }
            }
            cameraGrab = grab
            DispatchQueue.main.asyncAfter(deadline: .now() + 15) {
                fail("The camera did not deliver a picture.", code: "camera")
            }
        }
    }
    dispatchMain()
}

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

func needAccessibility() throws {
    let prompt = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
    guard AXIsProcessTrustedWithOptions(prompt) else {
        throw HelperError(message: "Allow Nexonic AI in System Settings → Privacy & Security → Accessibility, then try again.", code: "axDenied")
    }
}

/// The app that has the keyboard now.
func focusedPid() -> pid_t? {
    var v: CFTypeRef?
    guard AXUIElementCopyAttributeValue(AXUIElementCreateSystemWide(), kAXFocusedApplicationAttribute as CFString, &v) == .success,
          let app = v, CFGetTypeID(app) == AXUIElementGetTypeID() else { return nil }
    var pid: pid_t = 0
    return AXUIElementGetPid(app as! AXUIElement, &pid) == .success ? pid : nil
}

/// Brings the app the user was working in to the front and returns it. Waits only until it is there.
func activateTarget(excludePid: pid_t) throws -> Target {
    guard let target = frontWindow(excluding: excludePid),
          let app = NSRunningApplication(processIdentifier: target.pid)
    else { throw HelperError(message: "There is no other app on screen to act in.", code: "noWindow") }
    if focusedPid() == target.pid { return target }
    app.activate(options: [.activateIgnoringOtherApps])
    for _ in 0..<20 {
        usleep(25_000)
        if focusedPid() == target.pid { break }
    }
    usleep(40_000)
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
        usleep(3_000)
    }
}

func axString(_ el: AXUIElement, _ attr: String) -> String? {
    var v: CFTypeRef?
    guard AXUIElementCopyAttributeValue(el, attr as CFString, &v) == .success else { return nil }
    return v as? String
}

/// Where an element is on screen (points, top-left origin).
func axFrame(_ el: AXUIElement) -> CGRect? {
    var p: CFTypeRef?, z: CFTypeRef?
    guard AXUIElementCopyAttributeValue(el, kAXPositionAttribute as CFString, &p) == .success,
          AXUIElementCopyAttributeValue(el, kAXSizeAttribute as CFString, &z) == .success,
          let at = p, let big = z, CFGetTypeID(at) == AXValueGetTypeID(), CFGetTypeID(big) == AXValueGetTypeID() else { return nil }
    var origin = CGPoint.zero, size = CGSize.zero
    guard AXValueGetValue(at as! AXValue, .cgPoint, &origin), AXValueGetValue(big as! AXValue, .cgSize, &size),
          size.width > 0, size.height > 0 else { return nil }
    return CGRect(origin: origin, size: size)
}

let pressableRoles: Set<String> = ["AXButton", "AXMenuItem", "AXMenuBarItem", "AXCheckBox", "AXRadioButton",
                                   "AXLink", "AXPopUpButton", "AXMenuButton", "AXTab", "AXDisclosureTriangle"]

/// The element called `name` in the app's windows and menu bar, searched breadth-first: the exact
/// name first, else the only one whose name contains it. `pressable` looks at controls only.
func findElement(in app: AXUIElement, named name: String, pressable: Bool) -> AXUIElement? {
    let want = name.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
    guard !want.isEmpty else { return nil }
    var queue: [AXUIElement] = []
    for attr in [kAXFocusedWindowAttribute, kAXMainWindowAttribute, kAXMenuBarAttribute] {
        var v: CFTypeRef?
        if AXUIElementCopyAttributeValue(app, attr as CFString, &v) == .success, let v, CFGetTypeID(v) == AXUIElementGetTypeID() {
            queue.append(v as! AXUIElement)
        }
    }
    var next = 0
    var partial: [(name: String, el: AXUIElement)] = []
    while next < queue.count && next < 4000 {
        let el = queue[next]
        next += 1
        let role = axString(el, kAXRoleAttribute) ?? ""
        if !pressable || pressableRoles.contains(role) {
            for attr in [kAXTitleAttribute, kAXDescriptionAttribute, kAXValueAttribute, "AXIdentifier"] {
                guard let t = axString(el, attr)?.lowercased().trimmingCharacters(in: .whitespacesAndNewlines), !t.isEmpty else { continue }
                if t == want { return el }
                if t.contains(want), t.count <= want.count + 40, attr != "AXIdentifier" {
                    partial.append((t, el))
                    break
                }
            }
        }
        var kids: CFTypeRef?
        if AXUIElementCopyAttributeValue(el, kAXChildrenAttribute as CFString, &kids) == .success,
           let arr = kids as? [AXUIElement] { queue.append(contentsOf: arr) }
    }
    return Set(partial.map { $0.name }).count == 1 ? partial[0].el : nil
}

/// Where `name` is written in the last picture of the target window: the exact line, else the only one with it.
func findText(_ name: String, in target: Target) -> CGRect? {
    guard let last = Kept.look, last.windowID == target.windowID else { return nil }
    let want = name.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
    guard !want.isEmpty else { return nil }
    let texts = last.lines.map { $0.text.lowercased().trimmingCharacters(in: .whitespacesAndNewlines) }
    var hit = texts.firstIndex(of: want)
    if hit == nil {
        let with = texts.indices.filter { texts[$0].contains(want) }
        if with.count == 1 { hit = with[0] }
    }
    guard let line = hit else { return nil }
    let b = last.lines[line].box, f = last.frame
    return CGRect(x: f.minX + b.minX * f.width, y: f.minY + (1 - b.maxY) * f.height, width: b.width * f.width, height: b.height * f.height)
}

/// Where a control or a piece of text is, for pointing at it.
func locate(excludePid: pid_t, name: String) async throws -> [String: Any] {
    guard let target = frontWindow(excluding: excludePid) else {
        throw HelperError(message: "There is no other app on screen to point in.", code: "noWindow")
    }
    var spot: CGRect?
    if AXIsProcessTrusted() {
        spot = findElement(in: AXUIElementCreateApplication(target.pid), named: name, pressable: false).flatMap(axFrame)
    }
    if spot == nil {
        if Kept.look?.windowID != target.windowID { _ = try? await look(excludePid: excludePid) }
        spot = findText(name, in: target)
    }
    guard let r = spot else {
        throw HelperError(message: "I cannot see \"\(name)\" in \(target.app).", code: "notFound")
    }
    return ["type": "spot", "app": target.app, "x": r.minX, "y": r.minY, "w": r.width, "h": r.height]
}

/// Real mouse clicks at a screen point (global, top-left origin). The user's pointer goes back where it was.
func mouseClick(at p: CGPoint, button: CGMouseButton = .left, count: Int = 1) {
    let src = CGEventSource(stateID: .combinedSessionState)
    let back = CGEvent(source: nil)?.location
    let (down, up): (CGEventType, CGEventType) = button == .right ? (.rightMouseDown, .rightMouseUp) : (.leftMouseDown, .leftMouseUp)
    CGEvent(mouseEventSource: src, mouseType: .mouseMoved, mouseCursorPosition: p, mouseButton: button)?.post(tap: .cghidEventTap)
    usleep(30_000)
    for n in 1...max(1, count) {
        for type in [down, up] {
            let e = CGEvent(mouseEventSource: src, mouseType: type, mouseCursorPosition: p, mouseButton: button)
            e?.setIntegerValueField(.mouseEventClickState, value: Int64(n))
            e?.post(tap: .cghidEventTap)
            usleep(25_000)
        }
    }
    if let back {
        usleep(30_000)
        CGWarpMouseCursorPosition(back)
        CGAssociateMouseAndMouseCursorPosition(1)
    }
}

func act(excludePid: pid_t, kind: String, value: String) throws -> [String: Any] {
    try needAccessibility()
    func did(_ target: Target, _ what: String, at p: CGPoint? = nil) -> [String: Any] {
        var out: [String: Any] = ["type": "act", "app": target.app, "did": what]
        if let p { out["x"] = p.x; out["y"] = p.y }
        return out
    }
    switch kind {
    case "type":
        guard !value.isEmpty, value.count <= 2000 else {
            throw HelperError(message: "Nothing to type, or too much (2,000 characters at most).", code: "bad")
        }
        let target = try activateTarget(excludePid: excludePid)
        typeText(value)
        return did(target, "Typed \(value.count) characters in \(target.app)")
    case "keys":
        guard let (code, flags) = parseCombo(value) else {
            throw HelperError(message: "\(value) is not a key combination I know.", code: "bad")
        }
        let target = try activateTarget(excludePid: excludePid)
        post(code, flags)
        return did(target, "Pressed \(value) in \(target.app)")
    case "scroll":
        // "down 3" / "up": lines of a mouse wheel over the middle of the window.
        let parts = value.lowercased().split(separator: " ")
        let amount = Int32(parts.count > 1 ? (Int(parts[1]) ?? 3) : 3)
        let target = try activateTarget(excludePid: excludePid)
        let back = CGEvent(source: nil)?.location
        let middle = CGPoint(x: target.bounds.midX, y: target.bounds.midY)
        let src = CGEventSource(stateID: .combinedSessionState)
        CGEvent(mouseEventSource: src, mouseType: .mouseMoved, mouseCursorPosition: middle, mouseButton: .left)?.post(tap: .cghidEventTap)
        usleep(20_000)
        let step: Int32 = parts.first == "up" ? 5 : -5
        for _ in 0..<max(1, min(amount, 20)) {
            CGEvent(scrollWheelEvent2Source: src, units: .line, wheelCount: 1, wheel1: step, wheel2: 0, wheel3: 0)?.post(tap: .cghidEventTap)
            usleep(15_000)
        }
        if let back {
            CGWarpMouseCursorPosition(back)
            CGAssociateMouseAndMouseCursorPosition(1)
        }
        return did(target, "Scrolled \(parts.first == "up" ? "up" : "down") in \(target.app)", at: middle)
    case "click", "double", "right":
        let target = try activateTarget(excludePid: excludePid)
        let app = AXUIElementCreateApplication(target.pid)
        let el = findElement(in: app, named: value, pressable: true)
        let frame = el.flatMap(axFrame)
        let middle = frame.map { CGPoint(x: $0.midX, y: $0.midY) }
        if kind == "click", let el, AXUIElementPerformAction(el, kAXPressAction as CFString) == .success {
            return did(target, "Clicked \"\(value)\" in \(target.app)", at: middle)
        }
        // Not a control the app describes: the text itself, where it was seen on screen.
        guard let p = middle ?? findText(value, in: target).map({ CGPoint(x: $0.midX, y: $0.midY) }) else {
            throw HelperError(message: "There is no button, menu item or text called \"\(value)\" in \(target.app).", code: "notFound")
        }
        mouseClick(at: p, button: kind == "right" ? .right : .left, count: kind == "double" ? 2 : 1)
        let word = kind == "double" ? "Double-clicked" : kind == "right" ? "Right-clicked" : "Clicked"
        return did(target, "\(word) \"\(value)\" in \(target.app)", at: p)
    case "clickat", "doubleat", "rightat":
        // M106: a screen point (global, top-left origin, in points).
        let parts = value.split(separator: ",").compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }
        guard parts.count == 2 else { throw HelperError(message: "\(value) is not a screen point (x,y).", code: "bad") }
        let target = try activateTarget(excludePid: excludePid)
        let p = CGPoint(x: parts[0], y: parts[1])
        mouseClick(at: p, button: kind == "rightat" ? .right : .left, count: kind == "doubleat" ? 2 : 1)
        return did(target, "Clicked at \(Int(p.x)),\(Int(p.y)) in \(target.app)", at: p)
    default:
        throw HelperError(message: "unknown action \(kind)", code: "bad")
    }
}

func screenUi(excludePid: pid_t) throws -> [String: Any] {
    try needAccessibility()
    guard let target = frontWindow(excluding: excludePid) else {
        throw HelperError(message: "There is no other window on screen to read UI elements from.", code: "noWindow")
    }
    let app = AXUIElementCreateApplication(target.pid)
    var queue: [AXUIElement] = []
    for attr in [kAXFocusedWindowAttribute, kAXMainWindowAttribute] {
        var v: CFTypeRef?
        if AXUIElementCopyAttributeValue(app, attr as CFString, &v) == .success, let v, CFGetTypeID(v) == AXUIElementGetTypeID() {
            queue.append(v as! AXUIElement)
            break
        }
    }
    let readableRoles: Set<String> = [
        "AXStaticText", "AXHeading", "AXButton", "AXLink", "AXMenuItem",
        "AXTextField", "AXTextArea", "AXCheckBox", "AXRadioButton", "AXTab",
        "AXPopUpButton", "AXCell"
    ]
    var items: [[String: String]] = []
    var lines: [String] = []
    var totalChars = 0
    var seen = 0
    var idx = 0
    while idx < queue.count && seen < 1500 && items.count < 160 && totalChars < maxChars {
        let el = queue[idx]
        idx += 1
        seen += 1
        let role = axString(el, kAXRoleAttribute) ?? ""
        if readableRoles.contains(role) {
            let label = (axString(el, kAXTitleAttribute) ?? axString(el, kAXDescriptionAttribute) ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            let value: String
            var v: CFTypeRef?
            if AXUIElementCopyAttributeValue(el, kAXValueAttribute as CFString, &v) == .success, let str = v as? String {
                value = str.trimmingCharacters(in: .whitespacesAndNewlines)
            } else {
                value = ""
            }
            if !label.isEmpty || !value.isEmpty {
                let shortRole = role.hasPrefix("AX") ? String(role.dropFirst(2)) : role
                let clippedLabel = String(label.prefix(160))
                let clippedValue = String(value.prefix(240))
                let textLine = [clippedLabel, clippedValue].filter { !$0.isEmpty }.joined(separator: ": ")
                items.append(["role": shortRole, "label": clippedLabel, "value": clippedValue])
                if !textLine.isEmpty && lines.last != textLine {
                    lines.append("\(shortRole): \(textLine)")
                    totalChars += textLine.count + shortRole.count + 3
                }
            }
        }
        var kids: CFTypeRef?
        if AXUIElementCopyAttributeValue(el, kAXChildrenAttribute as CFString, &kids) == .success,
           let arr = kids as? [AXUIElement] {
            queue.append(contentsOf: arr.prefix(64))
        }
    }
    var summary = lines.joined(separator: "\n")
    let truncated = summary.count > maxChars || seen >= 1500 || items.count >= 160
    if summary.count > maxChars { summary = String(summary.prefix(maxChars)) }
    return [
        "type": "screenUi",
        "app": target.app,
        "title": target.title,
        "elementCount": items.count,
        "elements": items,
        "summary": summary,
        "truncated": truncated,
    ]
}

/// Answers requests until stdin closes (the app quit or no longer needs it).
/// In:  {"id":7,"args":["act","click","Save"]}   Out: the usual answer plus "id".
func serve(excludePid: pid_t) async {
    while let line = readLine(strippingNewline: true) {
        guard let data = line.data(using: .utf8),
              let req = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let id = req["id"] as? Int, let args = req["args"] as? [String], let cmd = args.first
        else { continue }
        var out: [String: Any]
        do {
            switch cmd {
            case "look": out = try await look(excludePid: excludePid)
            case "screen_ui": out = try screenUi(excludePid: excludePid)
            case "locate" where args.count > 1: out = try await locate(excludePid: excludePid, name: args[1])
            case "act" where args.count > 2: out = try act(excludePid: excludePid, kind: args[1], value: args[2])
            default: throw HelperError(message: "unknown request \(cmd)", code: "bad")
            }
        } catch let e as HelperError {
            out = ["type": "error", "message": e.message, "code": e.code]
        } catch {
            out = ["type": "error", "message": error.localizedDescription, "code": "failed"]
        }
        out["id"] = id
        emit(out)
    }
}

let args = CommandLine.arguments
switch args.count > 1 ? args[1] : "" {
case "look":
    let pid = pid_t(args.count > 2 ? args[2] : "") ?? -1
    Task {
        do {
            emit(try await look(excludePid: pid))
            exit(0)
        } catch let e as HelperError {
            fail(e.message, code: e.code)
        } catch {
            fail(error.localizedDescription, code: "failed")
        }
    }
    dispatchMain()
case "serve":
    let pid = pid_t(args.count > 2 ? args[2] : "") ?? -1
    Task {
        await serve(excludePid: pid)
        exit(0)
    }
    dispatchMain()
case "screen_ui":
    finish { try screenUi(excludePid: pid_t(args.count > 2 ? args[2] : "") ?? -1) }
case "selection":
    selection(excludePid: pid_t(args.count > 2 ? args[2] : "") ?? -1)
case "camera":
    camera()
case "cameras":
    listCameras()
case "camera_detect":
    let deviceId = args.count > 2 ? args[2] : nil
    cameraDetect(deviceId: deviceId)
case "read" where args.count > 2:
    readFile(args[2])
case "act" where args.count > 4:
    finish { try act(excludePid: pid_t(args[2]) ?? -1, kind: args[3], value: args[4...].joined(separator: " ")) }
case "check":
    // Used by CI: the frameworks load and permission state can be read.
    emit(["type": "check", "screen": CGPreflightScreenCaptureAccess()])
default:
    FileHandle.standardError.write("usage: nexonic-see look|screen_ui|selection|serve <exclude-pid> | act <exclude-pid> type|keys|scroll|click|double|right|clickat <value> | read <file> | camera|cameras|camera_detect [id] | check\n".data(using: .utf8)!)
    exit(2)
}
