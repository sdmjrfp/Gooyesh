import AppKit
import SwiftUI

/// View-local state held in an ObservableObject.
/// (`@State` is a macro in recent SDKs and needs Xcode's plugins, which the command line tools lack.)
final class ViewState<T>: ObservableObject {
    @Published var value: T
    init(_ value: T) { self.value = value }
}

final class HotkeyCaptureState: ObservableObject {
    var monitor: Any?
    var pendingModifier: UInt16?
}

final class SettingsViewState: ObservableObject {
    @Published var keyDraft = ""
    @Published var showKey = false
    @Published var testing = false
    @Published var testResult: (ok: Bool, text: String)?
}
