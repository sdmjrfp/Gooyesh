import AppKit
import SwiftUI

struct MenuBarContent: View {
    @Environment(\.openWindow) private var openWindow
    @ObservedObject private var ptt = PushToTalk.shared
    @ObservedObject private var settings = Settings.shared
    @ObservedObject private var files = FileTranscriber.shared

    var body: some View {
        Button("باز کردن گویش") {
            openWindow(id: "main")
            NSApp.activate(ignoringOtherApps: true)
        }
        Divider()
        Toggle("گفتار به متن با نگه‌داشتن \(settings.hotkey.display)", isOn: $settings.pttEnabled)
        if !ptt.accessibilityGranted {
            Text("⚠︎ اجازهٔ Accessibility داده نشده")
        }
        if files.isRunning {
            Text("در حال تبدیل فایل‌ها…")
        }
        if let last = ptt.history.first {
            Button("کپی آخرین متن") {
                NSPasteboard.general.clearContents()
                NSPasteboard.general.setString(last.text, forType: .string)
            }
        }
        Divider()
        Button("خروج از گویش") { NSApp.terminate(nil) }
            .keyboardShortcut("q")
    }
}

struct ContentView: View {
    @ObservedObject private var settings = Settings.shared
    @StateObject private var tab = ViewState(0)

    var body: some View {
        VStack(spacing: 0) {
            if settings.apiKey.isEmpty {
                HStack {
                    Image(systemName: "key.fill")
                    Text("برای شروع، کلید API جمینای را در بخش «تنظیمات» وارد کنید.")
                    Spacer()
                    Button("رفتن به تنظیمات") { tab.value = 2 }
                }
                .padding(10)
                .background(Color.yellow.opacity(0.18))
            }
            TabView(selection: $tab.value) {
                FileView()
                    .tabItem { Label("تبدیل فایل", systemImage: "doc.text") }
                    .tag(0)
                MicView()
                    .tabItem { Label("گفتار با میکروفون", systemImage: "mic") }
                    .tag(1)
                SettingsView()
                    .tabItem { Label("تنظیمات", systemImage: "gearshape") }
                    .tag(2)
            }
            .padding(12)
        }
        .frame(minWidth: 680, minHeight: 560)
    }
}
