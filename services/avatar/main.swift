// Nexonic AI avatar helper: turns the user's own clip of a character into an
// app-ready transparent video, on the Mac.
//
//   nexonic-avatar prepare <in.mp4|mov> <out.mp4>
//
// Checks the clip (length, one face looking at the camera, start and end close
// enough to loop), cuts the person out with Apple Vision person segmentation,
// and writes the same format as the bundled clips (services/presence/
// process_clip.py): H.264, twice as wide as the picture, colour on the left and
// the alpha matte on the right; 720 px wide per half, the top 80% of the frame.
// The face is measured from the first matte the same way as face_boxes.py, so
// the app places it on the stage like the default clips. One JSON object per
// line: progress, then done (or error).

import AVFoundation
import CoreImage
import Foundation
import Vision

let halfWidth = 720
let keep = 0.8
let minSeconds = 3.0
let maxSeconds = 15.0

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

let ci = CIContext(options: [.cacheIntermediates: false])

/// Face check on one frame: exactly one face, roughly facing the camera.
func faceProblem(_ image: CIImage) -> String? {
    let request = VNDetectFaceRectanglesRequest()
    request.revision = VNDetectFaceRectanglesRequestRevision3
    do {
        try VNImageRequestHandler(ciImage: image, options: [:]).perform([request])
    } catch {
        return nil
    }
    let faces = (request.results ?? []).filter { $0.confidence > 0.5 }
    if faces.isEmpty { return "No face was found. Use a clip where the character faces the camera." }
    if faces.count > 1 { return "More than one face is in the clip. Use a clip with only the character." }
    if let yaw = faces[0].yaw?.doubleValue, abs(yaw) > 0.45 {
        return "The face is turned away. Use a clip where the character looks at the camera at the start."
    }
    return nil
}

/// Person matte for one frame, as a CIImage the size of `size` (grey, white = person).
/// Vision's mask is refined against the full-resolution frame (edge-preserving
/// upsampling), so hair and shoulders follow the real edges in the picture.
func matte(_ buffer: CVPixelBuffer, size: CGSize) -> CIImage? {
    let request = VNGeneratePersonSegmentationRequest()
    request.qualityLevel = .accurate
    request.outputPixelFormat = kCVPixelFormatType_OneComponent8
    do {
        try VNImageRequestHandler(cvPixelBuffer: buffer, options: [:]).perform([request])
    } catch {
        return nil
    }
    guard let mask = request.results?.first?.pixelBuffer else { return nil }
    // One-channel masks read as red; copy it to green and blue so the matte is grey
    // (clean through H.264's colour subsampling; the app reads the red channel).
    let grey = CIImage(cvPixelBuffer: mask).applyingFilter("CIColorMatrix", parameters: [
        "inputGVector": CIVector(x: 1, y: 0, z: 0, w: 0),
        "inputBVector": CIVector(x: 1, y: 0, z: 0, w: 0),
    ])
    let guide = CIImage(cvPixelBuffer: buffer)
    var m = grey.transformed(by: CGAffineTransform(scaleX: size.width / grey.extent.width, y: size.height / grey.extent.height))
    if let refined = CIFilter(name: "CIEdgePreserveUpsampleFilter", parameters: [
        kCIInputImageKey: guide,
        "inputSmallImage": grey,
        "inputSpatialSigma": 2.0,
        "inputLumaSigma": 0.12,
    ])?.outputImage?.cropped(to: guide.extent) {
        // The filter keeps the guide's colour channels shape; collapse back to grey from red.
        m = refined.applyingFilter("CIColorMatrix", parameters: [
            "inputRVector": CIVector(x: 1, y: 0, z: 0, w: 0),
            "inputGVector": CIVector(x: 1, y: 0, z: 0, w: 0),
            "inputBVector": CIVector(x: 1, y: 0, z: 0, w: 0),
        ])
    }
    // A slightly steeper edge: crisper hair without a hard cut-out line.
    return m.applyingFilter("CIColorMatrix", parameters: [
        "inputRVector": CIVector(x: 1.18, y: 0, z: 0, w: 0),
        "inputGVector": CIVector(x: 0, y: 1.18, z: 0, w: 0),
        "inputBVector": CIVector(x: 0, y: 0, z: 1.18, w: 0),
        "inputBiasVector": CIVector(x: -0.09, y: -0.09, z: -0.09, w: 0),
    ]).applyingFilter("CIColorClamp")
}

/// face_boxes.py: head top from the matte, head width just above the ears.
func faceBox(alpha: [UInt8], width w: Int, height h: Int) -> [String: Double]? {
    var top = -1
    for y in 0..<h where alpha[(y * w)..<(y * w + w)].contains(where: { $0 > 128 }) {
        top = y
        break
    }
    guard top >= 0 else { return nil }
    var widths: [Double] = [], centres: [Double] = []
    for y in (top + Int(0.06 * Double(h)))..<min(h, top + Int(0.12 * Double(h))) {
        let row = alpha[(y * w)..<(y * w + w)]
        guard let first = row.firstIndex(where: { $0 > 128 }), let last = row.lastIndex(where: { $0 > 128 }) else { continue }
        widths.append(Double(last - first))
        centres.append(Double(first + last - 2 * y * w) / 2)
    }
    guard !widths.isEmpty else { return nil }
    let median: ([Double]) -> Double = { v in let s = v.sorted(); return s[s.count / 2] }
    let hw = median(widths)
    let round4: (Double) -> Double = { ($0 * 10_000).rounded() / 10_000 }
    return ["cx": round4(median(centres) / Double(w)), "cy": round4((Double(top) + 0.62 * hw) / Double(h)), "w": round4(hw / Double(w))]
}

func prepare(input: URL, output: URL) async {
    let asset = AVURLAsset(url: input)
    guard let track = try? await asset.loadTracks(withMediaType: .video).first else {
        fail("This file has no video.", code: "noVideo")
    }
    let duration = try? await asset.load(.duration)
    let seconds = duration?.seconds ?? 0
    guard seconds >= minSeconds, seconds <= maxSeconds else {
        fail(String(format: "The clip is %.1f seconds long. Use a clip of %.0f–%.0f seconds (8 seconds works best).", seconds, minSeconds, maxSeconds),
             code: "length")
    }
    let natural = (try? await track.load(.naturalSize)) ?? .zero
    let transform = (try? await track.load(.preferredTransform)) ?? .identity
    let fps = Double((try? await track.load(.nominalFrameRate)) ?? 24)
    let upright = CGRect(origin: .zero, size: natural).applying(transform)
    let srcW = abs(upright.width), srcH = abs(upright.height)
    guard srcW > 0, srcH > srcW * 0.9 else {
        fail("Use a portrait (vertical) clip, like 9:16.", code: "orientation")
    }

    let w = halfWidth
    let scale = Double(w) / srcW
    let fullH = srcH * scale
    let h = Int(fullH * keep) / 2 * 2

    guard let reader = try? AVAssetReader(asset: asset) else { fail("The clip could not be read.", code: "read") }
    let out = AVAssetReaderTrackOutput(track: track, outputSettings: [kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA])
    out.alwaysCopiesSampleData = false
    reader.add(out)

    try? FileManager.default.removeItem(at: output)
    guard let writer = try? AVAssetWriter(outputURL: output, fileType: .mp4) else { fail("The prepared clip could not be written.", code: "write") }
    let input = AVAssetWriterInput(mediaType: .video, outputSettings: [
        AVVideoCodecKey: AVVideoCodecType.h264,
        AVVideoWidthKey: w * 2,
        AVVideoHeightKey: h,
        AVVideoCompressionPropertiesKey: [AVVideoAverageBitRateKey: 8_000_000, AVVideoProfileLevelKey: AVVideoProfileLevelH264HighAutoLevel],
    ])
    input.expectsMediaDataInRealTime = false
    let adaptor = AVAssetWriterInputPixelBufferAdaptor(assetWriterInput: input, sourcePixelBufferAttributes: [
        kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
        kCVPixelBufferWidthKey as String: w * 2,
        kCVPixelBufferHeightKey as String: h,
    ])
    writer.add(input)
    guard reader.startReading(), writer.startWriting() else { fail("The clip could not be processed.", code: "read") }
    writer.startSession(atSourceTime: .zero)

    let total = max(1, Int(seconds * fps))
    var index = 0
    var previous: CIImage?
    var firstColour: CIImage?, lastColour: CIImage?
    var face: [String: Double]?
    var warnings: [String] = []
    // Crop keeps the top of the picture (CIImage's origin is bottom-left).
    let crop = CGRect(x: 0, y: fullH - Double(h), width: Double(w), height: Double(h))
    let toOrigin = CGAffineTransform(translationX: 0, y: -(fullH - Double(h)))

    while let sample = out.copyNextSampleBuffer() {
        guard let buffer = CMSampleBufferGetImageBuffer(sample) else { continue }
        let time = CMSampleBufferGetPresentationTimeStamp(sample)
        var frame = CIImage(cvPixelBuffer: buffer).transformed(by: transform)
        frame = frame.transformed(by: CGAffineTransform(translationX: -frame.extent.minX, y: -frame.extent.minY))
        let scaled = frame.transformed(by: CGAffineTransform(scaleX: scale, y: scale))
        let colour = scaled.cropped(to: crop).transformed(by: toOrigin)

        guard var mask = matte(buffer, size: CGSize(width: natural.width, height: natural.height)) else {
            fail("The person could not be cut out of this clip.", code: "segmentation")
        }
        mask = mask.transformed(by: transform)
        mask = mask.transformed(by: CGAffineTransform(translationX: -mask.extent.minX, y: -mask.extent.minY))
        mask = mask.transformed(by: CGAffineTransform(scaleX: scale, y: scale)).cropped(to: crop).transformed(by: toOrigin)
        // Steadier edges: blend with the previous frame's matte.
        if let prev = previous, let blend = CIFilter(name: "CIDissolveTransition", parameters: [
            kCIInputImageKey: mask, kCIInputTargetImageKey: prev, kCIInputTimeKey: 0.2,
        ])?.outputImage {
            mask = blend.cropped(to: CGRect(x: 0, y: 0, width: w, height: h))
        }
        previous = mask

        if index == 0 {
            if let problem = faceProblem(colour) { fail(problem, code: "face") }
            firstColour = colour
            var bytes = [UInt8](repeating: 0, count: w * h)
            ci.render(mask, toBitmap: &bytes, rowBytes: w, bounds: CGRect(x: 0, y: 0, width: w, height: h),
                      format: .L8, colorSpace: CGColorSpaceCreateDeviceGray())
            // The torso always reaches the bottom edge (the frame is cut at 80%); make row 0 the top.
            let rowCount: (Int) -> Int = { y in bytes[(y * w)..<(y * w + w)].filter { $0 > 128 }.count }
            if rowCount(0) > rowCount(h - 1) {
                bytes = (0..<h).reversed().flatMap { y in bytes[(y * w)..<(y * w + w)] }
            }
            face = faceBox(alpha: bytes, width: w, height: h)
            if face == nil { fail("No person was found in the first frame.", code: "segmentation") }
        }
        lastColour = colour

        let packed = mask.transformed(by: CGAffineTransform(translationX: Double(w), y: 0)).composited(over: colour)
        while !input.isReadyForMoreMediaData { usleep(2_000) }
        guard let pool = adaptor.pixelBufferPool else { fail("The prepared clip could not be written.", code: "write") }
        var outBuffer: CVPixelBuffer?
        CVPixelBufferPoolCreatePixelBuffer(nil, pool, &outBuffer)
        guard let ob = outBuffer else { fail("The prepared clip could not be written.", code: "write") }
        ci.render(packed, to: ob, bounds: CGRect(x: 0, y: 0, width: w * 2, height: h), colorSpace: CGColorSpaceCreateDeviceRGB())
        _ = adaptor.append(ob, withPresentationTime: time)
        index += 1
        if index % 12 == 0 { emit(["type": "progress", "value": min(0.99, Double(index) / Double(total))]) }
    }
    guard reader.status == .completed else { fail("The clip could not be read to the end.", code: "read") }
    input.markAsFinished()
    await writer.finishWriting()
    guard writer.status == .completed else { fail("The prepared clip could not be written.", code: "write") }

    // Loop check: the first and last frames should match so the loop does not jump.
    if let a = firstColour, let b = lastColour,
       let diff = CIFilter(name: "CIDifferenceBlendMode", parameters: [kCIInputImageKey: a, kCIInputBackgroundImageKey: b])?.outputImage,
       let avg = CIFilter(name: "CIAreaAverage", parameters: [kCIInputImageKey: diff, kCIInputExtentKey: CIVector(cgRect: a.extent)])?.outputImage {
        var px = [UInt8](repeating: 0, count: 4)
        ci.render(avg, toBitmap: &px, rowBytes: 4, bounds: CGRect(x: 0, y: 0, width: 1, height: 1), format: .RGBA8, colorSpace: nil)
        let change = Double(Int(px[0]) + Int(px[1]) + Int(px[2])) / (3 * 255)
        if change > 0.06 {
            warnings.append("The first and last frames differ, so the loop may jump. In Google Flow, use the same image as the start and the end frame.")
        }
    }
    emit(["type": "done", "face": face ?? [:], "frames": index, "seconds": seconds, "warnings": warnings])
    exit(0)
}

let args = CommandLine.arguments
switch args.count > 1 ? args[1] : "" {
case "prepare" where args.count == 4:
    let input = URL(fileURLWithPath: args[2]), output = URL(fileURLWithPath: args[3])
    Task { await prepare(input: input, output: output) }
    dispatchMain()
case "check":
    emit(["type": "check", "segmentation": true])
default:
    FileHandle.standardError.write("usage: nexonic-avatar prepare <in> <out> | check\n".data(using: .utf8)!)
    exit(2)
}
