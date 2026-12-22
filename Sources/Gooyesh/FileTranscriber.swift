import AppKit
import CryptoKit
import Foundation

@MainActor
final class FileJob: ObservableObject, Identifiable {
    enum Status: Equatable {
        case queued, running, done, failed(String), cancelled
    }

    let id = UUID()
    let url: URL
    @Published var status: Status = .queued
    @Published var progress: Double = 0
    @Published var detail: String = "در صف"
    @Published var duration: Double?
    @Published var outputs: [URL] = []

    init(url: URL) { self.url = url }

    var name: String { url.lastPathComponent }
}

@MainActor
final class FileTranscriber: ObservableObject {
    static let shared = FileTranscriber()

    @Published var jobs: [FileJob] = []
    @Published var isRunning = false

    private var task: Task<Void, Never>?
    private var preferredFormat: ChunkFormat = .m4a
    private let settings = Settings.shared
    private let client = GeminiClient.shared

    static let inlineLimit = 14 * 1024 * 1024

    func add(_ urls: [URL]) {
        for url in urls where !jobs.contains(where: { $0.url == url && $0.status != .done }) {
            let job = FileJob(url: url)
            jobs.append(job)
            Task {
                job.duration = try? await AudioChunker.duration(of: url)
                if job.duration == nil, job.status == .queued {
                    job.status = .failed("صدا در این فایل پیدا نشد")
                    job.detail = "صدا در این فایل پیدا نشد یا قالبش پشتیبانی نمی‌شود"
                }
            }
        }
    }

    func remove(_ job: FileJob) {
        guard job.status != .running else { return }
        jobs.removeAll { $0.id == job.id }
    }

    func clearFinished() {
        jobs.removeAll { if case .done = $0.status { return true }; return false }
    }

    func start() {
        guard !isRunning else { return }
        isRunning = true
        task = Task {
            for job in jobs {
                if Task.isCancelled { break }
                switch job.status {
                case .queued, .failed, .cancelled:
                    if job.duration == nil { job.duration = try? await AudioChunker.duration(of: job.url) }
                    guard job.duration != nil else { continue }
                    await process(job)
                default:
                    continue
                }
            }
            isRunning = false
        }
    }

    func stop() {
        task?.cancel()
    }

    // MARK: - Processing

    private struct Plan {
        var chunkLength: Double
        var ranges: [(start: Double, length: Double)]
    }

    private func plan(duration: Double, diarization: Bool) -> Plan {
        let chunk: Double = diarization ? 870 : 2700
        var ranges: [(Double, Double)] = []
        var t = 0.0
        while t < duration - 0.5 {
            var len = min(chunk, duration - t)
            let remaining = duration - (t + len)
            if !diarization && remaining > 0 && remaining < 90 { len += remaining }
            ranges.append((t, len))
            t += len
        }
        if ranges.isEmpty { ranges = [(0, max(duration, 1))] }
        return Plan(chunkLength: chunk, ranges: ranges)
    }

    private func cacheDirectory(for job: FileJob, options: TranscriptionOptions) -> URL {
        let attrs = try? FileManager.default.attributesOfItem(atPath: job.url.path)
        let size = (attrs?[.size] as? NSNumber)?.int64Value ?? 0
        let mtime = (attrs?[.modificationDate] as? Date)?.timeIntervalSince1970 ?? 0
        let fingerprint = "\(job.url.path)|\(size)|\(mtime)|\(options.languageCodes)|\(options.vocabulary)|\(options.diarization)|\(options.smart)|\(options.wordTimestamps)|\(settings.modelID)"
        let hash = SHA256.hash(data: Data(fingerprint.utf8)).map { String(format: "%02x", $0) }.joined().prefix(24)
        let base = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        let dir = base.appendingPathComponent("Gooyesh/Jobs/\(hash)", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        return dir
    }

    private func process(_ job: FileJob) async {
        let smart = settings.fileSmartMode
        let options = TranscriptionOptions(
            languageCodes: settings.languageCodes,
            vocabulary: settings.vocabulary,
            wordTimestamps: !smart && settings.fileSRT,
            diarization: !smart && settings.fileDiarization,
            smart: smart
        )
        let wantSRT = !smart && settings.fileSRT
        let tier = settings.tier
        guard let duration = job.duration else { return }
        let plan = plan(duration: duration, diarization: options.diarization)
        let cache = cacheDirectory(for: job, options: options)
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("Gooyesh-\(job.id.uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        job.status = .running
        job.outputs = []
        job.progress = 0
        var results: [(offset: Double, transcript: Transcript)] = []
        let total = plan.ranges.count

        do {
            for (i, range) in plan.ranges.enumerated() {
                try Task.checkCancellation()
                let label = "بخش \(i + 1) از \(total)"
                let cacheFile = cache.appendingPathComponent("chunk-\(i).json")
                if let data = try? Data(contentsOf: cacheFile), let t = try? JSONDecoder().decode(Transcript.self, from: data) {
                    results.append((range.start, t))
                    job.progress = Double(i + 1) / Double(total)
                    continue
                }

                let transcript = try await transcribeChunk(job: job, index: i, range: range, label: label, tmp: tmp, options: options, tier: tier)
                if let data = try? JSONEncoder().encode(transcript) { try? data.write(to: cacheFile) }
                results.append((range.start, transcript))
                job.progress = Double(i + 1) / Double(total)
            }

            job.detail = "در حال ذخیرهٔ خروجی…"
            job.outputs = try writeOutputs(job: job, results: results, diarization: options.diarization, srt: wantSRT, multiChunk: total > 1)
            try? FileManager.default.removeItem(at: cache)
            job.status = .done
            job.detail = "تمام شد" + (wantSRT && !job.outputs.contains(where: { $0.pathExtension == "srt" }) ? " (زمان‌بندی برای زیرنویس برنگشت)" : "")
        } catch is CancellationError {
            job.status = .cancelled
            job.detail = "متوقف شد؛ با شروع دوباره از همین‌جا ادامه می‌یابد"
        } catch {
            if Task.isCancelled {
                job.status = .cancelled
                job.detail = "متوقف شد؛ با شروع دوباره از همین‌جا ادامه می‌یابد"
            } else {
                let msg = error.localizedDescription
                job.status = .failed(msg)
                job.detail = msg
            }
        }
    }

    private func transcribeChunk(job: FileJob, index: Int, range: (start: Double, length: Double), label: String, tmp: URL, options: TranscriptionOptions, tier: Tier) async throws -> Transcript {
        var format = preferredFormat
        var triedFallback = false
        while true {
            job.detail = "\(label): آماده‌سازی صدا…"
            let chunkURL = tmp.appendingPathComponent("chunk-\(index).\(format.ext)")
            try await AudioChunker.export(source: job.url, start: range.start, length: range.length, to: chunkURL, format: format)
            defer { try? FileManager.default.removeItem(at: chunkURL) }

            let tokens = RateLimiter.estimateTokens(seconds: range.length)
            try await RateLimiter.shared.acquire(tokens: tokens, tier: tier) { seconds in
                Task { @MainActor in job.detail = "\(label): صبر برای سقف دقیقه‌ای (\(seconds) ثانیه)…" }
            }

            do {
                return try await client.withRetry(onRetry: { msg in
                    Task { @MainActor in job.detail = "\(label): \(msg)" }
                }) {
                    try await self.send(chunkURL: chunkURL, format: format, label: label, job: job, options: options)
                }
            } catch let error as GeminiError where error.status == 400 && format == .m4a && !triedFallback && !error.message.lowercased().contains("api key") {
                // Some endpoints reject the M4A container; retry once as WAV and keep using it.
                format = .wav
                preferredFormat = .wav
                triedFallback = true
                continue
            }
        }
    }

    private func send(chunkURL: URL, format: ChunkFormat, label: String, job: FileJob, options: TranscriptionOptions) async throws -> Transcript {
        let size = (try? FileManager.default.attributesOfItem(atPath: chunkURL.path)[.size] as? NSNumber)?.intValue ?? 0
        if size <= Self.inlineLimit {
            job.detail = "\(label): در حال ارسال و تبدیل…"
            let data = try Data(contentsOf: chunkURL)
            return try await client.transcribe(.inline(data, mime: format.mime), options: options)
        }
        job.detail = "\(label): در حال آپلود (\(ByteCountFormatter.string(fromByteCount: Int64(size), countStyle: .file)))…"
        var remote = try await client.upload(fileURL: chunkURL, mime: format.mime)
        remote = try await client.waitUntilActive(remote)
        job.detail = "\(label): در حال تبدیل…"
        defer { Task { await self.client.delete(remote) } }
        return try await client.transcribe(.remote(uri: remote.uri, mime: format.mime), options: options)
    }

    private func uniqueURL(_ url: URL) -> URL {
        var candidate = url
        var n = 2
        let base = url.deletingPathExtension().lastPathComponent
        let ext = url.pathExtension
        while FileManager.default.fileExists(atPath: candidate.path) {
            candidate = url.deletingLastPathComponent().appendingPathComponent("\(base) (\(n)).\(ext)")
            n += 1
        }
        return candidate
    }

    private func speakerName(_ label: String?) -> String {
        guard let label, !label.isEmpty else { return "گوینده" }
        let digits = label.filter(\.isNumber)
        guard let n = Int(digits) else { return "گوینده \(label)" }
        return "گوینده \(n + 1)"
    }

    private func writeOutputs(job: FileJob, results: [(offset: Double, transcript: Transcript)], diarization: Bool, srt: Bool, multiChunk: Bool) throws -> [URL] {
        let folder = settings.outputFolder.isEmpty
            ? job.url.deletingLastPathComponent()
            : URL(fileURLWithPath: settings.outputFolder, isDirectory: true)
        let base = job.url.deletingPathExtension().lastPathComponent
        var written: [URL] = []

        var text = ""
        if diarization {
            for (i, r) in results.enumerated() {
                if multiChunk {
                    text += "——— بخش \(i + 1) (از \(SubtitleWriter.timestamp(r.offset, srt: false))) — شمارهٔ گوینده‌ها در هر بخش جداگانه است ———\n\n"
                }
                for seg in r.transcript.segments {
                    let t = seg.text.trimmingCharacters(in: .whitespacesAndNewlines)
                    if t.isEmpty { continue }
                    let time = seg.start.map { "[\(SubtitleWriter.timestamp(r.offset + $0, srt: false))] " } ?? ""
                    text += "\(time)\(speakerName(seg.speaker)): \(t)\n"
                }
                text += "\n"
            }
        } else {
            text = results.map { $0.transcript.plainText }.filter { !$0.isEmpty }.joined(separator: "\n\n")
        }
        let txtURL = uniqueURL(folder.appendingPathComponent("\(base).txt"))
        try text.trimmingCharacters(in: .whitespacesAndNewlines).appending("\n").write(to: txtURL, atomically: true, encoding: .utf8)
        written.append(txtURL)

        if srt {
            let cues = SubtitleWriter.cues(from: results)
            if !cues.isEmpty {
                let srtURL = uniqueURL(folder.appendingPathComponent("\(base).srt"))
                try SubtitleWriter.srt(cues).write(to: srtURL, atomically: true, encoding: .utf8)
                written.append(srtURL)
            }
        }
        return written
    }
}
