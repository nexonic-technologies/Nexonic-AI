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
        // M106: where the picture sits on screen, so Nexo can click a point in it.
        let shot = preview(image) ?? ""
        let pw = min(previewWidth, Double(image.width))
        let ph = Double(image.height) * (pw / Double(image.width))
        emit([
            "type": "seen",
            "app": target.app,
            "title": target.title,
            "text": text,
            "lines": lines.count,
            "truncated": truncated,
            "preview": shot,
            "frame": ["x": window.frame.minX, "y": window.frame.minY, "w": window.frame.width, "h": window.frame.height,
                      "imageW": Int(pw), "imageH": Int(ph)],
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
    case "clickat":
        // M106: a real mouse click at a screen point (global, top-left origin, in points).
        let parts = value.split(separator: ",").compactMap { Double($0.trimmingCharacters(in: .whitespaces)) }
        guard parts.count == 2 else { fail("\(value) is not a screen point (x,y).", code: "bad") }
        let target = activateTarget(excludePid: excludePid)
        usleep(120_000)
        let p = CGPoint(x: parts[0], y: parts[1])
        let src = CGEventSource(stateID: .combinedSessionState)
        for type in [CGEventType.mouseMoved, .leftMouseDown, .leftMouseUp] {
            CGEvent(mouseEventSource: src, mouseType: type, mouseCursorPosition: p, mouseButton: .left)?.post(tap: .cghidEventTap)
            usleep(40_000)
        }
        emit(["type": "act", "app": target.app, "did": "Clicked at \(Int(p.x)),\(Int(p.y)) in \(target.app)"])
    default:
        fail("unknown action \(kind)", code: "bad")
    }
    exit(0)
}

func screenUi(excludePid: pid_t) -> Never {
    let prompt = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
    guard AXIsProcessTrustedWithOptions(prompt) else {
        fail("Allow Nexonic AI in System Settings → Privacy & Security → Accessibility, then try again.", code: "axDenied")
    }
    guard let target = frontWindow(excluding: excludePid) else {
        fail("There is no other window on screen to read UI elements from.", code: "noWindow")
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
    emit([
        "type": "screenUi",
        "app": target.app,
        "title": target.title,
        "elementCount": items.count,
        "elements": items,
        "summary": summary,
        "truncated": truncated,
    ])
    exit(0)
}

let args = CommandLine.arguments
switch args.count > 1 ? args[1] : "" {
case "look":
    let pid = pid_t(args.count > 2 ? args[2] : "") ?? -1
    Task { await look(excludePid: pid) }
    dispatchMain()
case "screen_ui":
    screenUi(excludePid: pid_t(args.count > 2 ? args[2] : "") ?? -1)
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
    act(excludePid: pid_t(args[2]) ?? -1, kind: args[3], value: args[4...].joined(separator: " "))
case "check":
    // Used by CI: the frameworks load and permission state can be read.
    emit(["type": "check", "screen": CGPreflightScreenCaptureAccess()])
default:
    FileHandle.standardError.write("usage: nexonic-see look|screen_ui|selection <exclude-pid> | act <exclude-pid> type|keys|click|clickat <value> | read <file> | camera|cameras|camera_detect [id] | check\n".data(using: .utf8)!)
    exit(2)
}
