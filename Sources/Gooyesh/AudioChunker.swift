import AVFoundation
import Foundation

enum ChunkFormat {
    case m4a, wav

    var fileType: AVFileType { self == .m4a ? .m4a : .wav }
    var ext: String { self == .m4a ? "m4a" : "wav" }
    var mime: String { self == .m4a ? "audio/mp4" : "audio/wav" }
}

enum AudioChunkerError: LocalizedError {
    case noAudioTrack
    case failed(String)

    var errorDescription: String? {
        switch self {
        case .noAudioTrack: return "این فایل صدا ندارد یا قالبش پشتیبانی نمی‌شود."
        case let .failed(m): return "آماده‌سازی صدا ناموفق بود: \(m)"
        }
    }
}

/// Cuts a time range out of any audio or video file macOS can read and writes it as
/// 16 kHz mono audio, which is all the speech model needs and keeps uploads small.
enum AudioChunker {
    static func duration(of url: URL) async throws -> Double {
        let asset = AVURLAsset(url: url)
        guard try await !asset.loadTracks(withMediaType: .audio).isEmpty else { throw AudioChunkerError.noAudioTrack }
        let d = try await asset.load(.duration)
        return d.seconds.isFinite ? d.seconds : 0
    }

    static func export(source: URL, start: Double, length: Double, to out: URL, format: ChunkFormat) async throws {
        let asset = AVURLAsset(url: source)
        guard let track = try await asset.loadTracks(withMediaType: .audio).first else { throw AudioChunkerError.noAudioTrack }

        let reader = try AVAssetReader(asset: asset)
        reader.timeRange = CMTimeRange(
            start: CMTime(seconds: start, preferredTimescale: 1000),
            duration: CMTime(seconds: length, preferredTimescale: 1000)
        )
        let pcm: [String: Any] = [
            AVFormatIDKey: kAudioFormatLinearPCM,
            AVSampleRateKey: 16000,
            AVNumberOfChannelsKey: 1,
            AVLinearPCMBitDepthKey: 16,
            AVLinearPCMIsFloatKey: false,
            AVLinearPCMIsBigEndianKey: false,
            AVLinearPCMIsNonInterleaved: false,
        ]
        let output = AVAssetReaderTrackOutput(track: track, outputSettings: pcm)
        output.alwaysCopiesSampleData = false
        guard reader.canAdd(output) else { throw AudioChunkerError.failed("reader") }
        reader.add(output)

        try? FileManager.default.removeItem(at: out)
        let writer = try AVAssetWriter(outputURL: out, fileType: format.fileType)
        let settings: [String: Any] = format == .m4a
            ? [AVFormatIDKey: kAudioFormatMPEG4AAC, AVSampleRateKey: 16000, AVNumberOfChannelsKey: 1, AVEncoderBitRateKey: 32000]
            : pcm
        let input = AVAssetWriterInput(mediaType: .audio, outputSettings: settings)
        input.expectsMediaDataInRealTime = false
        guard writer.canAdd(input) else { throw AudioChunkerError.failed("writer") }
        writer.add(input)

        guard reader.startReading() else { throw AudioChunkerError.failed(reader.error?.localizedDescription ?? "read") }
        guard writer.startWriting() else { throw AudioChunkerError.failed(writer.error?.localizedDescription ?? "write") }
        writer.startSession(atSourceTime: reader.timeRange.start)

        let queue = DispatchQueue(label: "gooyesh.chunker")
        try await withCheckedThrowingContinuation { (cont: CheckedContinuation<Void, Error>) in
            var finished = false
            input.requestMediaDataWhenReady(on: queue) {
                guard !finished else { return }
                while input.isReadyForMoreMediaData {
                    if let buffer = output.copyNextSampleBuffer() {
                        if !input.append(buffer) {
                            finished = true
                            reader.cancelReading()
                            input.markAsFinished()
                            cont.resume(throwing: AudioChunkerError.failed(writer.error?.localizedDescription ?? "append"))
                            return
                        }
                    } else {
                        finished = true
                        input.markAsFinished()
                        if reader.status == .failed {
                            cont.resume(throwing: AudioChunkerError.failed(reader.error?.localizedDescription ?? "read"))
                        } else {
                            cont.resume()
                        }
                        return
                    }
                }
            }
        }
        await writer.finishWriting()
        if writer.status != .completed {
            throw AudioChunkerError.failed(writer.error?.localizedDescription ?? "finish")
        }
    }
}
