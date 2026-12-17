import Foundation
import AVFoundation
import Speech

// Native macOS low-power on-device wake-word listener for J.A.R.V.I.S. / custom assistant name.
// Watches microphone input for "hej <name>", "hey <name>", "hallå <name>", or "ok <name>"
// and prints JSON lines: {"wake":true,"command":"<optional trailing speech>"}

var targetName = "jarvis"
let args = CommandLine.arguments
if let idx = args.firstIndex(of: "--name"), idx + 1 < args.count {
    let candidate = args[idx + 1].trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    if !candidate.isEmpty {
        targetName = candidate
    }
}

final class WakeListener: NSObject {
    private let audioEngine = AVAudioEngine()
    private var recognizer: SFSpeechRecognizer?
    private var request: SFSpeechAudioBufferRecognitionRequest?
    private var task: SFSpeechRecognitionTask?
    private var restartWorkItem: DispatchWorkItem?
    private var lastTriggerTime: Date = .distantPast
    private var tapInstalled = false
    private let queue = DispatchQueue(label: "com.starkindustries.jarvis.wake")

    func start() {
        recognizer = SFSpeechRecognizer(locale: Locale(identifier: "sv-SE"))
        if recognizer == nil || !(recognizer?.isAvailable ?? false) {
            recognizer = SFSpeechRecognizer(locale: Locale(identifier: "en-US"))
        }

        SFSpeechRecognizer.requestAuthorization { [weak self] status in
            guard status == .authorized else {
                fputs("{\"error\":\"speech_unauthorized\"}\n", stderr)
                exit(2)
            }
            AVCaptureDevice.requestAccess(for: .audio) { granted in
                guard granted else {
                    fputs("{\"error\":\"mic_unauthorized\"}\n", stderr)
                    exit(3)
                }
                self?.queue.async {
                    self?.beginSession()
                }
            }
        }
    }

    private func beginSession() {
        stopSessionOnly()
        guard let recognizer = recognizer, recognizer.isAvailable else {
            scheduleRestart(after: 3.0)
            return
        }

        let req = SFSpeechAudioBufferRecognitionRequest()
        req.shouldReportPartialResults = true
        if recognizer.supportsOnDeviceRecognition {
            req.requiresOnDeviceRecognition = true
        }
        self.request = req

        let inputNode = audioEngine.inputNode
        let format = inputNode.outputFormat(forBus: 0)
        if !tapInstalled && format.sampleRate > 0 && format.channelCount > 0 {
            inputNode.installTap(onBus: 0, bufferSize: 1024, format: format) { [weak self] buffer, _ in
                self?.request?.append(buffer)
            }
            tapInstalled = true
        }

        do {
            audioEngine.prepare()
            try audioEngine.start()
        } catch {
            scheduleRestart(after: 2.5)
            return
        }

        task = recognizer.recognitionTask(with: req) { [weak self] result, error in
            guard let self = self else { return }
            if let result = result {
                let text = result.bestTranscription.formattedString
                self.inspectTranscript(text)
                if result.isFinal {
                    self.queue.async { self.beginSession() }
                    return
                }
            }
            if error != nil {
                self.queue.async { self.scheduleRestart(after: 0.8) }
            }
        }

        // Apple speech sessions cap around ~60s; cleanly recycle every 48s
        scheduleRestart(after: 48.0)
    }

    private func stopSessionOnly() {
        restartWorkItem?.cancel()
        restartWorkItem = nil
        task?.cancel()
        task = nil
        request?.endAudio()
        request = nil
        if audioEngine.isRunning {
            audioEngine.stop()
        }
    }

    private func scheduleRestart(after delay: TimeInterval) {
        restartWorkItem?.cancel()
        let item = DispatchWorkItem { [weak self] in
            self?.beginSession()
        }
        restartWorkItem = item
        queue.asyncAfter(deadline: .now() + delay, execute: item)
    }

    private func inspectTranscript(_ raw: String) {
        let lower = raw.lowercased()
        let prefixes = [
            "hej \(targetName)",
            "hey \(targetName)",
            "hallå \(targetName)",
            "ok \(targetName)",
            "okei \(targetName)"
        ]
        for p in prefixes {
            if let range = lower.range(of: p) {
                let now = Date()
                if now.timeIntervalSince(lastTriggerTime) < 2.8 {
                    return
                }
                lastTriggerTime = now
                let tailStart = range.upperBound
                let remainder = String(raw[tailStart...])
                    .trimmingCharacters(in: CharacterSet(charactersIn: " ,.:;-!?"))
                if let data = try? JSONSerialization.data(withJSONObject: ["wake": true, "command": remainder]),
                   let json = String(data: data, encoding: .utf8) {
                    print(json)
                    fflush(stdout)
                }
                // Reset session right after wake detection so buffer clears cleanly
                queue.asyncAfter(deadline: .now() + 0.35) { [weak self] in
                    self?.beginSession()
                }
                return
            }
        }
    }
}

let listener = WakeListener()
listener.start()
RunLoop.main.run()
