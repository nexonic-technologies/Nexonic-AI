// Nexonic AI listening helper: on-device speech recognition with Apple's
// Speech framework. The app starts it while the user talks to Core
// and reads one JSON object per line from its output.
//
//   nexonic-listen status              languages, permissions, on-device support
//   nexonic-listen listen <locale>     listens until it hears the end of what was said
//
// While listening it reads commands from its input: "stop" finishes the phrase
// (the final text follows), "cancel" or a closed input ends at once.
// Recognition runs on this Mac only (requiresOnDeviceRecognition); audio is
// never written to disk and never sent anywhere.

import AVFoundation
import Foundation
import Speech

let maxListenSeconds: TimeInterval = 60
private let stdoutQueue = DispatchQueue(label: "ai.nexonic.listen.stdout")

func emit(_ object: [String: Any]) {
    guard let data = try? JSONSerialization.data(withJSONObject: object),
          var line = String(data: data, encoding: .utf8),
          let bytes = ({ line += "\n"; return line.data(using: .utf8) })()
    else { return }
    stdoutQueue.sync {
        try? FileHandle.standardOutput.write(contentsOf: bytes)
    }
}

func fail(_ message: String, code: String) -> Never {
    emit(["type": "error", "message": message, "code": code])
    exit(1)
}

func speechStatus(_ s: SFSpeechRecognizerAuthorizationStatus) -> String {
    switch s {
    case .authorized: return "authorized"
    case .denied: return "denied"
    case .restricted: return "restricted"
    case .notDetermined: return "notDetermined"
    @unknown default: return "unknown"
    }
}

func micStatus(_ s: AVAuthorizationStatus) -> String {
    switch s {
    case .authorized: return "authorized"
    case .denied: return "denied"
    case .restricted: return "restricted"
    case .notDetermined: return "notDetermined"
    @unknown default: return "unknown"
    }
}

func status() {
    var locales: [[String: Any]] = []
    let sorted = SFSpeechRecognizer.supportedLocales().sorted { $0.identifier < $1.identifier }
    for locale in sorted {
        guard let recognizer = SFSpeechRecognizer(locale: locale) else { continue }
        locales.append([
            "id": locale.identifier,
            "name": Locale.current.localizedString(forIdentifier: locale.identifier) ?? locale.identifier,
            "onDevice": recognizer.supportsOnDeviceRecognition,
        ])
    }
    emit([
        "type": "status",
        "speech": speechStatus(SFSpeechRecognizer.authorizationStatus()),
        "microphone": micStatus(AVCaptureDevice.authorizationStatus(for: .audio)),
        "locales": locales,
        "preferred": Locale.preferredLanguages,
    ])
}

/// Asks macOS for speech recognition and microphone access (the system shows
/// its own prompts the first time).
func authorize(_ done: @escaping () -> Void) {
    SFSpeechRecognizer.requestAuthorization { speech in
        guard speech == .authorized else {
            fail("Speech recognition is \(speechStatus(speech)) for Nexonic AI. Allow it in System Settings → Privacy & Security → Speech Recognition.",
                 code: "speechDenied")
        }
        AVCaptureDevice.requestAccess(for: .audio) { granted in
            guard granted else {
                fail("Microphone access is off for Nexonic AI. Allow it in System Settings → Privacy & Security → Microphone.",
                     code: "micDenied")
            }
            DispatchQueue.main.async(execute: done)
        }
    }
}

final class Listener {
    let engine = AVAudioEngine()
    let recognizer: SFSpeechRecognizer
    let request = SFSpeechAudioBufferRecognitionRequest()
    var task: SFSpeechRecognitionTask?
    private let stateLock = NSLock()
    var lastLevel = Date.distantPast
    var lastText = ""
    var audioEnded = false

    init(localeId: String) {
        guard let r = SFSpeechRecognizer(locale: Locale(identifier: localeId)) else {
            fail("\(localeId) is not a language speech recognition supports.", code: "unsupportedLanguage")
        }
        guard r.supportsOnDeviceRecognition else {
            fail("\(Locale.current.localizedString(forIdentifier: localeId) ?? localeId) cannot be recognised on this Mac without sending audio to Apple, so Nexonic AI does not use it. Choose another language in Voice.",
                 code: "notOnDevice")
        }
        recognizer = r
    }

    func start() {
        request.shouldReportPartialResults = true
        request.requiresOnDeviceRecognition = true
        request.addsPunctuation = true

        let input = engine.inputNode
        let format = input.outputFormat(forBus: 0)
        guard format.sampleRate > 0, format.channelCount > 0 else {
            fail("No microphone is available.", code: "noMicrophone")
        }
        let request = self.request
        input.installTap(onBus: 0, bufferSize: 1024, format: format) { [weak self] buffer, _ in
            request.append(buffer)
            self?.level(buffer)
        }

        task = recognizer.recognitionTask(with: request) { [weak self] result, error in
            if let result {
                let text = result.bestTranscription.formattedString
                if result.isFinal {
                    emit(["type": "final", "text": text])
                    self?.end()
                } else if let self = self {
                    let changed: Bool = self.stateLock.withLock {
                        if text != self.lastText {
                            self.lastText = text
                            return true
                        }
                        return false
                    }
                    if changed {
                        emit(["type": "partial", "text": text])
                    }
                }
            }
            if let error = error as NSError? {
                // 1110: nothing was said. 216/301: the task was cancelled or finished early.
                if error.code == 1110 || error.code == 216 || error.code == 301 {
                    let tail = self?.stateLock.withLock { self?.lastText ?? "" } ?? ""
                    emit(["type": "final", "text": tail])
                } else {
                    emit(["type": "error", "message": error.localizedDescription, "code": "recognition"])
                }
                self?.end()
            }
        }

        engine.prepare()
        do {
            try engine.start()
        } catch {
            fail("The microphone could not start: \(error.localizedDescription)", code: "microphone")
        }
        emit(["type": "ready", "locale": recognizer.locale.identifier])

        DispatchQueue.main.asyncAfter(deadline: .now() + maxListenSeconds) { [weak self] in
            self?.finishAudio()
        }
    }

    /// Input level for the waveform: RMS of the newest buffer mapped from -55…-10 dBFS to 0…1.
    func level(_ buffer: AVAudioPCMBuffer) {
        let now = Date()
        let allowed: Bool = stateLock.withLock {
            guard now.timeIntervalSince(lastLevel) >= 1.0 / 15.0 else { return false }
            lastLevel = now
            return true
        }
        guard allowed, let samples = buffer.floatChannelData?[0], buffer.frameLength > 0 else { return }
        var sum: Float = 0
        let n = Int(buffer.frameLength)
        for i in 0..<n { sum += samples[i] * samples[i] }
        let rms = sqrt(sum / Float(n))
        let db = 20 * log10(max(rms, 1e-7))
        let value = min(1, max(0, (db + 55) / 45))
        emit(["type": "level", "value": (value * 100).rounded() / 100])
    }

    /// No more audio: the recogniser finishes the phrase and sends the final text.
    func finishAudio() {
        let shouldStop = stateLock.withLock {
            if audioEnded { return false }
            audioEnded = true
            return true
        }
        guard shouldStop else { return }
        engine.inputNode.removeTap(onBus: 0)
        engine.stop()
        request.endAudio()
    }

    func cancel() {
        finishAudio()
        task?.cancel()
        end()
    }

    func end() {
        let shouldStop = stateLock.withLock {
            if audioEnded { return false }
            audioEnded = true
            return true
        }
        if shouldStop {
            engine.inputNode.removeTap(onBus: 0)
            engine.stop()
        }
        emit(["type": "end"])
        exit(0)
    }
}

let args = CommandLine.arguments
switch args.count > 1 ? args[1] : "" {
case "status":
    status()
case "listen":
    let localeId = args.count > 2 ? args[2] : Locale.current.identifier
    var listener: Listener?
    authorize {
        listener = Listener(localeId: localeId)
        listener?.start()
    }
    // Commands from the app, one per line. A closed input means the app went away.
    Thread.detachNewThread {
        while let line = readLine() {
            let command = line.trimmingCharacters(in: .whitespaces)
            DispatchQueue.main.async {
                if command == "stop" { listener?.finishAudio() }
                if command == "cancel" { listener?.cancel(); exit(0) }
            }
        }
        DispatchQueue.main.async {
            listener?.cancel()
            exit(0)
        }
    }
    dispatchMain()
default:
    FileHandle.standardError.write("usage: nexonic-listen status | listen <locale>\n".data(using: .utf8)!)
    exit(2)
}
