import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct FileView: View {
    @ObservedObject private var files = FileTranscriber.shared
    @ObservedObject private var settings = Settings.shared
    @StateObject private var ui = ViewState(false)

    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            dropZone
            optionsBox
            if files.jobs.isEmpty {
                Spacer()
            } else {
                List {
                    ForEach(files.jobs) { job in
                        JobRow(job: job)
                    }
                }
                .listStyle(.inset(alternatesRowBackgrounds: true))
            }
            HStack {
                if files.isRunning {
                    Button(role: .destructive) { files.stop() } label: { Label("توقف", systemImage: "stop.fill") }
                } else {
                    Button { files.start() } label: { Label("شروع تبدیل", systemImage: "play.fill") }
                        .keyboardShortcut(.defaultAction)
                        .disabled(files.jobs.isEmpty || settings.apiKey.isEmpty)
                }
                Button("پاک کردن کارهای تمام‌شده") { files.clearFinished() }
                    .disabled(files.isRunning)
                Spacer()
                Text("درخواست‌های امروز: \(settings.requestsToday)" + (settings.tier == .free ? " از ۳۰۰" : ""))
                    .font(.caption)
                    .foregroundStyle(.secondary)
            }
        }
    }

    private var dropZone: some View {
        VStack(spacing: 8) {
            Image(systemName: "square.and.arrow.down.on.square").font(.system(size: 30))
            Text("فایل‌های صوتی یا ویدیویی را اینجا رها کنید").font(.headline)
            Text("MP3، M4A، WAV، AAC، FLAC، MP4، MOV و هر قالبی که مک باز می‌کند. فایل‌های طولانی خودکار تکه‌تکه می‌شوند.")
                .font(.caption).foregroundStyle(.secondary)
            Button("انتخاب فایل…") { pickFiles() }
        }
        .frame(maxWidth: .infinity)
        .padding(18)
        .background(
            RoundedRectangle(cornerRadius: 12)
                .strokeBorder(style: StrokeStyle(lineWidth: 2, dash: [6]))
                .foregroundStyle(ui.value ? Color.accentColor : Color.secondary.opacity(0.5))
        )
        .onDrop(of: [.fileURL], isTargeted: $ui.value) { providers in
            for p in providers {
                _ = p.loadObject(ofClass: URL.self) { url, _ in
                    if let url { DispatchQueue.main.async { files.add([url]) } }
                }
            }
            return true
        }
    }

    private var optionsBox: some View {
        GroupBox {
            VStack(alignment: .leading, spacing: 8) {
                HStack(spacing: 18) {
                    Toggle("جدا کردن گوینده‌ها", isOn: $settings.fileDiarization)
                        .disabled(settings.fileSmartMode)
                        .help("صدا به تکه‌های کمتر از ۱۵ دقیقه بریده می‌شود؛ شمارهٔ گوینده‌ها در هر تکه جداست.")
                    Toggle("ساخت زیرنویس SRT", isOn: $settings.fileSRT)
                        .disabled(settings.fileSmartMode)
                    Toggle("حالت هوشمند (حذف اِ و اوم)", isOn: $settings.fileSmartMode)
                        .help("آزمایشی. متن تمیزتر می‌دهد ولی زمان‌بندی و جدا کردن گوینده‌ها را ندارد.")
                }
                HStack {
                    Text("محل ذخیره:")
                    Text(settings.outputFolder.isEmpty ? "کنار فایل اصلی" : settings.outputFolder)
                        .foregroundStyle(.secondary)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Spacer()
                    Button("انتخاب پوشه…") { pickFolder() }
                    if !settings.outputFolder.isEmpty {
                        Button("کنار فایل اصلی") { settings.outputFolder = "" }
                    }
                }
            }
            .padding(4)
        }
    }

    private func pickFiles() {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = true
        panel.canChooseDirectories = false
        panel.allowedContentTypes = [.audio, .movie, .audiovisualContent]
        if panel.runModal() == .OK { files.add(panel.urls) }
    }

    private func pickFolder() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.canCreateDirectories = true
        if panel.runModal() == .OK, let url = panel.url { settings.outputFolder = url.path }
    }
}

struct JobRow: View {
    @ObservedObject var job: FileJob
    @ObservedObject private var files = FileTranscriber.shared

    private var durationText: String {
        guard let d = job.duration else { return "" }
        return SubtitleWriter.timestamp(d, srt: false)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                icon
                Text(job.name).font(.body.weight(.medium)).lineLimit(1).truncationMode(.middle)
                if !durationText.isEmpty {
                    Text(durationText).font(.caption.monospacedDigit()).foregroundStyle(.secondary)
                }
                Spacer()
                if case .done = job.status {
                    ForEach(job.outputs, id: \.self) { url in
                        Button(url.pathExtension.uppercased()) { NSWorkspace.shared.open(url) }
                    }
                    Button { NSWorkspace.shared.activateFileViewerSelecting(job.outputs) } label: { Image(systemName: "folder") }
                        .help("نمایش در Finder")
                }
                if job.status != .running {
                    Button { files.remove(job) } label: { Image(systemName: "xmark") }
                        .buttonStyle(.borderless)
                        .disabled(files.isRunning)
                }
            }
            if job.status == .running {
                ProgressView(value: job.progress)
            }
            Text(job.detail)
                .font(.caption)
                .foregroundStyle(isFailed ? Color.red : Color.secondary)
                .textSelection(.enabled)
        }
        .padding(.vertical, 4)
    }

    private var isFailed: Bool {
        if case .failed = job.status { return true }
        return false
    }

    @ViewBuilder private var icon: some View {
        switch job.status {
        case .queued: Image(systemName: "clock").foregroundStyle(.secondary)
        case .running: Image(systemName: "waveform").foregroundStyle(Color.accentColor)
        case .done: Image(systemName: "checkmark.circle.fill").foregroundStyle(.green)
        case .failed: Image(systemName: "exclamationmark.triangle.fill").foregroundStyle(.red)
        case .cancelled: Image(systemName: "pause.circle").foregroundStyle(.orange)
        }
    }
}
