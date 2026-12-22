import AppKit
import ApplicationServices
import AVFoundation

enum Permissions {
    static var accessibility: Bool { AXIsProcessTrusted() }

    static func promptAccessibility() {
        let key = kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String
        _ = AXIsProcessTrustedWithOptions([key: true] as CFDictionary)
    }

    static var microphone: AVAuthorizationStatus { AVCaptureDevice.authorizationStatus(for: .audio) }

    static func requestMicrophone() async -> Bool {
        await AVCaptureDevice.requestAccess(for: .audio)
    }

    static func openPane(_ anchor: String) {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?\(anchor)") {
            NSWorkspace.shared.open(url)
        }
    }
}

final class MicRecorder {
    private var recorder: AVAudioRecorder?
    private var url: URL?

    var isRecording: Bool { recorder?.isRecording ?? false }

    func start() throws {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("gooyesh-mic-\(UUID().uuidString).wav")
        let settings: [String: Any] = [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: 16000,
            AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false,
        ]
        let r = try AVAudioRecorder(url: url, settings: settings)
        guard r.prepareToRecord(), r.record() else {
            throw NSError(domain: "Gooyesh", code: 1, userInfo: [NSLocalizedDescriptionKey: "ضبط صدا شروع نشد. اجازهٔ میکروفون را بررسی کنید."])
        }
        recorder = r
        self.url = url
    }

    /// Stops recording and returns the file and its length in seconds.
    func stop() -> (url: URL, seconds: Double)? {
        guard let r = recorder, let url else { return nil }
        let seconds = r.currentTime
        r.stop()
        recorder = nil
        self.url = nil
        return (url, seconds)
    }

    func cancel() {
        if let r = stop() { try? FileManager.default.removeItem(at: r.url) }
    }
}

enum Paster {
    /// Puts text on the clipboard and presses ⌘V in the frontmost app, then restores the clipboard.
    /// Returns false when the Accessibility permission is missing, leaving the text on the clipboard.
    @discardableResult
    static func paste(_ text: String, restore: Bool) -> Bool {
        let pb = NSPasteboard.general
        let saved: [[NSPasteboard.PasteboardType: Data]] = (pb.pasteboardItems ?? []).map { item in
            var dict: [NSPasteboard.PasteboardType: Data] = [:]
            for type in item.types {
                if let data = item.data(forType: type) { dict[type] = data }
            }
            return dict
        }
        pb.clearContents()
        pb.setString(text, forType: .string)

        guard AXIsProcessTrusted() else { return false }

        let src = CGEventSource(stateID: .combinedSessionState)
        let vKey: CGKeyCode = 9
        let down = CGEvent(keyboardEventSource: src, virtualKey: vKey, keyDown: true)
        down?.flags = .maskCommand
        let up = CGEvent(keyboardEventSource: src, virtualKey: vKey, keyDown: false)
        up?.flags = .maskCommand
        down?.post(tap: .cghidEventTap)
        up?.post(tap: .cghidEventTap)

        if restore {
            let changeCount = pb.changeCount
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.8) {
                guard pb.changeCount == changeCount else { return }
                pb.clearContents()
                if saved.isEmpty { return }
                let items: [NSPasteboardItem] = saved.map { dict in
                    let item = NSPasteboardItem()
                    for (type, data) in dict { item.setData(data, forType: type) }
                    return item
                }
                pb.writeObjects(items)
            }
        }
        return true
    }
}
