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

    private struct DonePiece: Codable {
        var offset: Double
        var length: Double
        var transcript: Transcript
    }

    static let minPieceLength: Double = 90
    /// Shared across jobs: when Google is overloaded, shorter pieces get through.
    private var adaptiveLength: Double?

    private func maxPieceLength(diarization: Bool) -> Double { diarization ? 870 : 2700 }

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

    private func loadProgress(_ cache: URL, maxLength: Double, duration: Double) -> [DonePiece] {
        let file = cache.appendingPathComponent("progress.json")
        if let data = try? Data(contentsOf: file), let pieces = try? JSONDecoder().decode([DonePiece].self, from: data) {
            return pieces
        }
        // Version 1.0.0 stored fixed-size chunks as chunk-N.json.
        var pieces: [DonePiece] = []
        var i = 0
        while let data = try? Data(contentsOf: cache.appendingPathComponent("chunk-\(i).json")),
              let t = try? JSONDecoder().decode(Transcript.self, from: data) {
            let offset = Double(i) * maxLength
            pieces.append(DonePiece(offset: offset, length: min(maxLength, duration - offset), transcript: t))
            i += 1
        }
        return pieces
    }

    private func saveProgress(_ pieces: [DonePiece], cache: URL) {
        if let data = try? JSONEncoder().encode(pieces) {
            try? data.write(to: cache.appendingPathComponent("progress.json"), options: .atomic)
        }
    }

    private func minutes(_ seconds: Double) -> String {
        seconds >= 90 ? "\(Int((seconds / 60).rounded())) دقیقه" : "\(Int(seconds)) ثانیه"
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
        let maxLength = maxPieceLength(diarization: options.diarization)
        let cache = cacheDirectory(for: job, options: options)
        let tmp = FileManager.default.temporaryDirectory.appendingPathComponent("Gooyesh-\(job.id.uuidString)", isDirectory: true)
        try? FileManager.default.createDirectory(at: tmp, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: tmp) }

        job.status = .running
        job.outputs = []
        var pieces = loadProgress(cache, maxLength: maxLength, duration: duration)
        var cursor = pieces.last.map { $0.offset + $0.length } ?? 0
        job.progress = min(1, cursor / max(duration, 1))
        Log.write("job start: \(Int(duration))s, resume at \(Int(cursor))s, diarization \(options.diarization), smart \(options.smart)")

        do {
            var successesAtLength = 0
            while cursor < duration - 0.5 {
                try Task.checkCancellation()
                let target = min(adaptiveLength ?? maxLength, maxLength)
                var length = min(target, duration - cursor)
                let remaining = duration - (cursor + length)
                if remaining > 0 && remaining < 60 && length + remaining <= maxLength { length += remaining }

                let label = "\(SubtitleWriter.timestamp(cursor, srt: false)) تا \(SubtitleWriter.timestamp(cursor + length, srt: false))"
                do {
                    let transcript = try await transcribePiece(job: job, start: cursor, length: length, label: label, tmp: tmp, options: options, tier: tier)
                    pieces.append(DonePiece(offset: cursor, length: length, transcript: transcript))
                    saveProgress(pieces, cache: cache)
                    cursor += length
                    job.progress = min(1, cursor / max(duration, 1))
                    successesAtLength += 1
                    if let a = adaptiveLength, a < maxLength, successesAtLength >= 5 {
                        adaptiveLength = min(maxLength, a * 2)
                        successesAtLength = 0
                        Log.write("load eased; trying \(Int(adaptiveLength!))s pieces")
                    }
                } catch let error as GeminiError where error.isOverloaded && length > Self.minPieceLength + 1 {
                    let shorter = max(Self.minPieceLength, (length / 2).rounded())
                    adaptiveLength = shorter
                    successesAtLength = 0
                    Log.write("overloaded at \(Int(length))s; splitting to \(Int(shorter))s")
                    job.detail = "سرور گوگل شلوغ است؛ صدا به تکه‌های کوتاه‌تر (\(minutes(shorter))) بریده می‌شود…"
                    try await Task.sleep(nanoseconds: 3_000_000_000)
                }
            }

            job.detail = "در حال ذخیرهٔ خروجی…"
            let results = pieces.map { (offset: $0.offset, transcript: $0.transcript) }
            job.outputs = try writeOutputs(job: job, results: results, diarization: options.diarization, srt: wantSRT, multiChunk: pieces.count > 1)
            try? FileManager.default.removeItem(at: cache)
            job.status = .done
            job.progress = 1
            job.detail = "تمام شد" + (wantSRT && !job.outputs.contains(where: { $0.pathExtension == "srt" }) ? " (زمان‌بندی برای زیرنویس برنگشت)" : "")
            Log.write("job done: \(pieces.count) pieces")
        } catch {
            if error is CancellationError || Task.isCancelled {
                job.status = .cancelled
                job.detail = "متوقف شد؛ با شروع دوباره از همین‌جا ادامه می‌یابد"
            } else {
                let done = cursor > 0 ? " \(minutes(cursor)) اول تبدیل و نگه داشته شده است؛ با «شروع تبدیل» از همان‌جا ادامه می‌یابد." : ""
                let msg = error.localizedDescription + done
                job.status = .failed(msg)
                job.detail = msg
                Log.write("job failed at \(Int(cursor))s: \(error.localizedDescription)")
            }
        }
    }

    /// Sends one piece. Waits out per-minute limits and network hiccups; on overload it gives up
    /// quickly (so the caller can split) unless the piece is already as short as allowed,
    /// in which case it keeps waiting for up to about 20 minutes.
    private func transcribePiece(job: FileJob, start: Double, length: Double, label: String, tmp: URL, options: TranscriptionOptions, tier: Tier) async throws -> Transcript {
        var format = preferredFormat
        var triedFallback = false
        var attempt = 0
        var waited: Double = 0
        let isShortest = length <= Self.minPieceLength + 1
        while true {
            try Task.checkCancellation()
            job.detail = "\(label): آماده‌سازی صدا…"
            let chunkURL = tmp.appendingPathComponent("piece.\(format.ext)")
            try await AudioChunker.export(source: job.url, start: start, length: length, to: chunkURL, format: format)
            defer { try? FileManager.default.removeItem(at: chunkURL) }

            try await RateLimiter.shared.acquire(tokens: RateLimiter.estimateTokens(seconds: length), tier: tier) { seconds in
                Task { @MainActor in job.detail = "\(label): صبر برای سقف دقیقه‌ای نسخهٔ \(tier.title) (\(seconds) ثانیه)…" }
            }

            do {
                return try await send(chunkURL: chunkURL, format: format, label: label, job: job, options: options)
            } catch let error as GeminiError where error.status == 400 && format == .m4a && !triedFallback && !error.message.lowercased().contains("api key") {
                format = .wav
                preferredFormat = .wav
                triedFallback = true
                continue
            } catch {
                try Task.checkCancellation()
                attempt += 1
                let g = error as? GeminiError
                Log.write("piece \(Int(start))+\(Int(length))s attempt \(attempt): \(GeminiClient.reason(error)) — \(error.localizedDescription)")

                if let g, g.isOverloaded {
                    // A longer piece: one quick retry, then let the caller split it.
                    if !isShortest && attempt >= 2 { throw g }
                    let wait = isShortest ? min(180, 15 * pow(2, Double(min(attempt - 1, 4)))) : 8
                    if isShortest && waited + wait > 1200 { throw g }
                    try await countdown(job: job, label: label, reason: g.shortReason, seconds: wait)
                    waited += wait
                    continue
                }
                let retryable = g?.isRetryable ?? GeminiClient.isRetryableNetwork(error)
                if !retryable || attempt >= 6 { throw error }
                var wait = min(60, 5 * pow(2, Double(attempt - 1)))
                if let ra = g?.retryAfter { wait = max(wait, min(ra, 120)) }
                try await countdown(job: job, label: label, reason: GeminiClient.reason(error), seconds: wait)
            }
        }
    }

    private func countdown(job: FileJob, label: String, reason: String, seconds: Double) async throws {
        var left = Int(seconds.rounded())
        while left > 0 {
            job.detail = "\(label): \(reason)؛ تلاش دوباره تا \(left) ثانیهٔ دیگر…"
            try await Task.sleep(nanoseconds: 1_000_000_000)
            left -= 1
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
