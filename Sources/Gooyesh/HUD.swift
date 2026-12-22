import AppKit
import SwiftUI

enum HUDState: Equatable {
    case hidden
    case recording
    case processing
    case done(String)
    case error(String)
}

final class HUDModel: ObservableObject {
    @Published var state: HUDState = .hidden
}

struct HUDView: View {
    @ObservedObject var model: HUDModel

    var body: some View {
        HStack(spacing: 10) {
            switch model.state {
            case .recording:
                Circle().fill(Color.red).frame(width: 10, height: 10)
                Text("در حال ضبط… کلید را رها کنید")
            case .processing:
                ProgressView().controlSize(.small)
                Text("در حال تبدیل به متن…")
            case let .done(msg):
                Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
                Text(msg).lineLimit(1)
            case let .error(msg):
                Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.orange)
                Text(msg).lineLimit(2)
            case .hidden:
                EmptyView()
            }
        }
        .font(.system(size: 13, weight: .medium))
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .background(.regularMaterial, in: Capsule())
        .environment(\.layoutDirection, .rightToLeft)
        .fixedSize()
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

@MainActor
final class HUDController {
    static let shared = HUDController()
    private let model = HUDModel()
    private var panel: NSPanel?
    private var hideWork: DispatchWorkItem?

    private func ensurePanel() -> NSPanel {
        if let panel { return panel }
        let p = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 420, height: 64),
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: false
        )
        p.level = .statusBar
        p.isOpaque = false
        p.backgroundColor = .clear
        p.hasShadow = false
        p.ignoresMouseEvents = true
        p.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        p.contentView = NSHostingView(rootView: HUDView(model: model))
        panel = p
        return p
    }

    func show(_ state: HUDState, hideAfter: Double? = nil) {
        hideWork?.cancel()
        let p = ensurePanel()
        model.state = state
        if let screen = NSScreen.main {
            let f = screen.visibleFrame
            p.setFrameOrigin(NSPoint(x: f.midX - p.frame.width / 2, y: f.maxY - p.frame.height - 12))
        }
        p.orderFrontRegardless()
        if let hideAfter {
            let work = DispatchWorkItem { [weak self] in self?.hide() }
            hideWork = work
            DispatchQueue.main.asyncAfter(deadline: .now() + hideAfter, execute: work)
        }
    }

    func hide() {
        hideWork?.cancel()
        model.state = .hidden
        panel?.orderOut(nil)
    }
}
