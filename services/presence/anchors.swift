// Face anchors for lip sync: for every frame of a packed clip (colour | alpha
// side by side), the centre of the eyes and the centre of the lips, found by
// Apple Vision on this Mac. Prints JSON:
//   {"width": W, "height": H, "fps": F, "anchors": [[ex, ey, lx, ly] | null, ...]}
// in pixels of the colour half, top-left origin.
//
//   swiftc -O anchors.swift -o anchors && ./anchors clip.mp4 > anchors.json

import AVFoundation
import CoreImage
import Foundation
import Vision

func fail(_ msg: String) -> Never {
    FileHandle.standardError.write((msg + "\n").data(using: .utf8)!)
    exit(1)
}

func centre(_ r: VNFaceLandmarkRegion2D?, _ size: CGSize) -> CGPoint? {
    guard let r, r.pointCount > 0 else { return nil }
    let pts = r.pointsInImage(imageSize: size)
    var x: CGFloat = 0, y: CGFloat = 0
    for p in pts { x += p.x; y += p.y }
    let n = CGFloat(pts.count)
    // Vision's image points have a bottom-left origin.
    return CGPoint(x: x / n, y: size.height - y / n)
}

guard CommandLine.arguments.count == 2 else { fail("usage: anchors clip.mp4") }
let asset = AVURLAsset(url: URL(fileURLWithPath: CommandLine.arguments[1]))
guard let track = asset.tracks(withMediaType: .video).first else { fail("no video track") }
let full = track.naturalSize
let colour = CGSize(width: full.width / 2, height: full.height)
let fps = Double(track.nominalFrameRate)

guard let reader = try? AVAssetReader(asset: asset) else { fail("cannot read the clip") }
let output = AVAssetReaderTrackOutput(track: track, outputSettings: [
    kCVPixelBufferPixelFormatTypeKey as String: kCVPixelFormatType_32BGRA,
])
reader.add(output)
reader.startReading()

var rows: [String] = []
while let sample = output.copyNextSampleBuffer(), let buf = CMSampleBufferGetImageBuffer(sample) {
    // Only the colour half: crop the left side.
    let image = CIImage(cvPixelBuffer: buf).cropped(to: CGRect(origin: .zero, size: colour))
    let request = VNDetectFaceLandmarksRequest()
    let handler = VNImageRequestHandler(ciImage: image, options: [:])
    try? handler.perform([request])
    // The largest face (there is one person in each clip).
    let face = (request.results ?? []).max { $0.boundingBox.width < $1.boundingBox.width }
    if let face, let lm = face.landmarks,
       let le = centre(lm.leftEye, colour), let re = centre(lm.rightEye, colour),
       let lips = centre(lm.outerLips, colour) {
        let ex = (le.x + re.x) / 2, ey = (le.y + re.y) / 2
        rows.append(String(format: "[%.2f,%.2f,%.2f,%.2f]", ex, ey, lips.x, lips.y))
    } else {
        rows.append("null")
    }
}
if reader.status == .failed { fail("reading failed: \(reader.error?.localizedDescription ?? "?")") }
print("{\"width\":\(Int(colour.width)),\"height\":\(Int(colour.height)),\"fps\":\(fps),\"anchors\":[\(rows.joined(separator: ","))]}")
