import AppKit
import AVFoundation
import Combine

struct DictationItem: Identifiable {
    let id = UUID()
    let date: Date
    let text: String
}

@MainActor
final class PushToTalk: ObservableObject {
    static let shared = PushToTalk()

    enum State { case idle, recording, processing }

    @Published private(set) var state: State = .idle
    @Published private(set) var history: [DictationItem] = []
    @Published private(set) var accessibilityGranted = Permissions.accessibility
    @Published private(set) var micStatus = Permissions.microphone
    @Published private(set) var listening = false
    @Published var capturingHotkey = false {
        didSet { monitor.suspended = capturingHotkey }
    }

    private let monitor = HotkeyMonitor()
    private let recorder = MicRecorder()
    private let settings = Settings.shared
    private var pollTimer: Timer?
    private var maxTimer: Timer?
    private var cancellables: Set<AnyCancellable> = []
    private let maxSeconds: Double = 300

    func bootstrap() {
        monitor.hotkey = settings.hotkey
        monitor.onPress = { [weak self] in self?.pressed() }
        monitor.onRelease = { [weak self] in self?.released() }
        monitor.onCancel = { [weak self] in self?.cancelled() }

        settings.$hotkey.sink { [weak self] hk in self?.monitor.hotkey = hk }.store(in: &cancellables)
        settings.$pttEnabled.sink { [weak self] _ in
            DispatchQueue.main.async { self?.refresh() }
        }.store(in: &cancellables)

        refresh()
        pollTimer = Timer.scheduledTimer(withTimeInterval: 2, repeats: true) { [weak self] _ in
            Task { @MainActor in self?.refresh() }
        }
    }

    /// Re-checks permissions and (re)installs the keyboard tap once Accessibility is granted.
    func refresh() {
        accessibilityGranted = Permissions.accessibility
        micStatus = Permissions.microphone
        if settings.pttEnabled && accessibilityGranted {
            if !monitor.isRunning { _ = monitor.start() }
        } else if monitor.isRunning {
            monitor.stop()
        }
        listening = monitor.isRunning
    }

    func requestMicrophone() {
        Task {
            _ = await Permissions.requestMicrophone()
            refresh()
        }
    }

    private func play(_ name: String) {
        guard settings.playSounds else { return }
        NSSound(named: NSSound.Name(name))?.play()
    }

    private func pressed() {
        guard state == .idle else { return }
        if settings.apiKey.isEmpty {
            HUDController.shared.show(.error("ابتدا کلید API را در تنظیمات گویش وارد کنید"), hideAfter: 3)
            return
        }
        switch Permissions.microphone {
        case .notDetermined:
            requestMicrophone()
            return
        case .denied, .restricted:
            HUDController.shared.show(.error("اجازهٔ میکروفون داده نشده است"), hideAfter: 3)
            return
        default:
            break
        }
        do {
            try recorder.start()
        } catch {
            HUDController.shared.show(.error(error.localizedDescription), hideAfter: 3)
            return
        }
        state = .recording
        play("Tink")
        HUDController.shared.show(.recording)
        maxTimer = Timer.scheduledTimer(withTimeInterval: maxSeconds, repeats: false) { [weak self] _ in
            Task { @MainActor in self?.released() }
        }
    }

    private func cancelled() {
        guard state == .recording else { return }
        maxTimer?.invalidate()
        recorder.cancel()
        state = .idle
        HUDController.shared.hide()
    }

    private func released() {
        guard state == .recording else { return }
        maxTimer?.invalidate()
        guard let result = recorder.stop() else {
            state = .idle
            HUDController.shared.hide()
            return
        }
        play("Pop")
        if result.seconds < 0.4 {
            try? FileManager.default.removeItem(at: result.url)
            state = .idle
            HUDController.shared.hide()
            return
        }
        state = .processing
        HUDController.shared.show(.processing)

        let options = TranscriptionOptions(
            languageCodes: settings.languageCodes,
            vocabulary: settings.vocabulary,
            wordTimestamps: false,
            diarization: false,
            smart: settings.micSmartMode
        )
        let tier = settings.tier
        let restore = settings.restoreClipboard
        Task {
            defer { try? FileManager.default.removeItem(at: result.url) }
            do {
                let data = try Data(contentsOf: result.url)
                try await RateLimiter.shared.acquire(tokens: RateLimiter.estimateTokens(seconds: result.seconds), tier: tier)
                let transcript = try await GeminiClient.shared.withRetry(attempts: 3) {
                    try await GeminiClient.shared.transcribe(.inline(data, mime: "audio/wav"), options: options)
                }
                let text = transcript.plainText.trimmingCharacters(in: .whitespacesAndNewlines)
                state = .idle
                if text.isEmpty {
                    HUDController.shared.show(.error("صدایی برای تبدیل شنیده نشد"), hideAfter: 2)
                    return
                }
                history.insert(DictationItem(date: Date(), text: text), at: 0)
                if history.count > 30 { history.removeLast(history.count - 30) }
                if Paster.paste(text, restore: restore) {
                    HUDController.shared.hide()
                } else {
                    HUDController.shared.show(.done("متن کپی شد؛ برای چسباندن خودکار اجازهٔ Accessibility لازم است"), hideAfter: 3.5)
                }
            } catch {
                state = .idle
                HUDController.shared.show(.error(error.localizedDescription), hideAfter: 5)
            }
        }
    }
}
