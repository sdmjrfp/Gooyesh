import AppKit
import SwiftUI

struct MicView: View {
    @ObservedObject private var ptt = PushToTalk.shared
    @ObservedObject private var settings = Settings.shared

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                GroupBox {
                    VStack(alignment: .leading, spacing: 10) {
                        Toggle("فعال باشد", isOn: $settings.pttEnabled)
                        HStack {
                            Text("کلید ضبط:")
                            HotkeyRecorder()
                        }
                        if settings.hotkey.isRiskyPlainKey {
                            Label("این کلید بدون Command/Option/Control است و تا وقتی گویش فعال است، دیگر تایپ نمی‌شود. کلیدی مثل Option راست، F13 یا ⌥Space بهتر است.", systemImage: "exclamationmark.triangle")
                                .font(.caption).foregroundStyle(.orange)
                        }
                        Text("کلید را نگه دارید و صحبت کنید. با رها کردن، صدا به Gemini Transcribe فرستاده می‌شود و متن در جای مکان‌نما، در هر برنامه‌ای، نوشته می‌شود.")
                            .font(.caption).foregroundStyle(.secondary)
                        Toggle("حالت هوشمند (حذف اِ و اوم و تپق‌ها؛ آزمایشی)", isOn: $settings.micSmartMode)
                        Toggle("پخش صدای شروع و پایان ضبط", isOn: $settings.playSounds)
                        Toggle("بازگرداندن محتوای قبلی کلیپ‌بورد پس از چسباندن", isOn: $settings.restoreClipboard)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(4)
                } label: { Text("گفتار به متن با نگه‌داشتن کلید").font(.headline) }

                PermissionsBox()

                GroupBox {
                    if ptt.history.isEmpty {
                        Text("هنوز متنی ضبط نشده است.")
                            .foregroundStyle(.secondary)
                            .frame(maxWidth: .infinity, alignment: .leading)
                            .padding(4)
                    } else {
                        VStack(alignment: .leading, spacing: 8) {
                            ForEach(ptt.history) { item in
                                HStack(alignment: .top) {
                                    Text(item.text).textSelection(.enabled)
                                    Spacer()
                                    Button {
                                        NSPasteboard.general.clearContents()
                                        NSPasteboard.general.setString(item.text, forType: .string)
                                    } label: { Image(systemName: "doc.on.doc") }
                                        .buttonStyle(.borderless)
                                        .help("کپی")
                                }
                                Divider()
                            }
                        }
                        .padding(4)
                    }
                } label: { Text("متن‌های اخیر").font(.headline) }
            }
            .padding(4)
        }
    }
}

struct PermissionsBox: View {
    @ObservedObject private var ptt = PushToTalk.shared

    var body: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 10) {
                row(
                    ok: ptt.micStatus == .authorized,
                    title: "میکروفون",
                    detail: "برای ضبط صدای شما.",
                    action: {
                        if ptt.micStatus == .notDetermined { ptt.requestMicrophone() } else { Permissions.openPane("Privacy_Microphone") }
                    }
                )
                row(
                    ok: ptt.accessibilityGranted,
                    title: "Accessibility (دسترسی‌پذیری)",
                    detail: "برای تشخیص کلید ضبط در همهٔ برنامه‌ها و چسباندن متن.",
                    action: {
                        Permissions.promptAccessibility()
                        Permissions.openPane("Privacy_Accessibility")
                    }
                )
                HStack {
                    Circle().fill(ptt.listening ? Color.green : Color.secondary).frame(width: 8, height: 8)
                    Text(ptt.listening ? "گویش آمادهٔ شنیدن کلید است." : "گویش هنوز به کلید گوش نمی‌دهد.")
                        .font(.caption)
                }
                Text("پس از نصب هر نسخهٔ تازه، اگر کلید کار نکرد، گویش را در Accessibility یک بار خاموش و روشن کنید (یا با «−» حذف و دوباره اضافه کنید).")
                    .font(.caption).foregroundStyle(.secondary)
            }
            .padding(4)
        } label: { Text("اجازه‌های لازم").font(.headline) }
    }

    private func row(ok: Bool, title: String, detail: String, action: @escaping () -> Void) -> some View {
        HStack {
            Image(systemName: ok ? "checkmark.circle.fill" : "xmark.circle.fill")
                .foregroundStyle(ok ? Color.green : Color.red)
            VStack(alignment: .leading) {
                Text(title)
                Text(detail).font(.caption).foregroundStyle(.secondary)
            }
            Spacer()
            if !ok { Button("دادن اجازه…", action: action) }
        }
    }
}

struct HotkeyRecorder: View {
    @ObservedObject private var settings = Settings.shared
    @ObservedObject private var ptt = PushToTalk.shared
    @StateObject private var capture = HotkeyCaptureState()

    var body: some View {
        HStack {
            Button {
                ptt.capturingHotkey ? stop() : start()
            } label: {
                Text(ptt.capturingHotkey ? "کلید یا ترکیب دلخواه را بزنید… (Esc برای لغو)" : settings.hotkey.display)
                    .frame(minWidth: 180)
            }
            .buttonStyle(.bordered)
            .tint(ptt.capturingHotkey ? .accentColor : nil)
            if !ptt.capturingHotkey {
                Button("تغییر") { start() }
                if settings.hotkey != .default {
                    Button("پیش‌فرض") { settings.hotkey = .default }
                }
            }
        }
        .onDisappear { stop() }
    }

    private func start() {
        stop()
        ptt.capturingHotkey = true
        capture.pendingModifier = nil
        capture.monitor = NSEvent.addLocalMonitorForEvents(matching: [.keyDown, .flagsChanged]) { event in
            handle(event)
            return nil
        }
    }

    private func stop() {
        if let m = capture.monitor { NSEvent.removeMonitor(m) }
        capture.monitor = nil
        capture.pendingModifier = nil
        ptt.capturingHotkey = false
    }

    private func handle(_ event: NSEvent) {
        let code = event.keyCode
        if event.type == .keyDown {
            let mods = Hotkey.cgFlags(from: event.modifierFlags)
            if code == 53 && mods == 0 { stop(); return }
            let name = Hotkey.keyName(code, characters: event.charactersIgnoringModifiers)
            settings.hotkey = Hotkey(keyCode: code, modifiers: mods, isModifierOnly: false, display: Hotkey.modifierSymbols(mods) + name)
            stop()
            return
        }
        guard Hotkey.isModifierKey(code) else { return }
        let flags = CGEventFlags(rawValue: UInt64(event.modifierFlags.rawValue))
        if Hotkey.isModifierDown(code, flags: flags) {
            capture.pendingModifier = code
        } else if capture.pendingModifier == code {
            settings.hotkey = Hotkey(keyCode: code, modifiers: 0, isModifierOnly: true, display: Hotkey.modifierName(code))
            stop()
        }
    }
}
