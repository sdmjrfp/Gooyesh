import AppKit
import SwiftUI

@main
struct GooyeshApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate
    @StateObject private var ptt = PushToTalk.shared

    var body: some Scene {
        Window("گویش", id: "main") {
            ContentView()
                .environment(\.layoutDirection, .rightToLeft)
                .environment(\.locale, Locale(identifier: "fa_IR"))
        }
        .defaultSize(width: 780, height: 640)

        MenuBarExtra {
            MenuBarContent()
        } label: {
            Image(systemName: ptt.state == .recording ? "mic.fill" : (ptt.state == .processing ? "ellipsis.circle" : "waveform"))
        }
    }
}

final class AppDelegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) {
        Settings.shared.normalizeProxyFields()
        Log.write("Gooyesh \(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev") started")
        Task { @MainActor in PushToTalk.shared.bootstrap() }
    }

    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }
}
