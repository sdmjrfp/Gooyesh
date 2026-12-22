import Foundation

enum SubtitleWriter {
    struct Cue {
        var start: Double
        var end: Double
        var text: String
    }

    static func timestamp(_ t: Double, srt: Bool = true) -> String {
        let ms = Int((max(0, t) * 1000).rounded())
        let h = ms / 3_600_000
        let m = (ms / 60000) % 60
        let s = (ms / 1000) % 60
        let r = ms % 1000
        return srt
            ? String(format: "%02d:%02d:%02d,%03d", h, m, s, r)
            : String(format: "%02d:%02d:%02d", h, m, s)
    }

    /// Builds subtitle cues from word timings (preferred) or segment timings.
    /// `chunks` pairs each chunk's transcript with its start time in the original file.
    static func cues(from chunks: [(offset: Double, transcript: Transcript)]) -> [Cue] {
        var cues: [Cue] = []
        for (offset, transcript) in chunks {
            for seg in transcript.segments {
                let timedWords = seg.words.filter { $0.start != nil }
                if !timedWords.isEmpty {
                    var current: [TranscriptWord] = []
                    func flush() {
                        guard let first = current.first, let s = first.start else { return }
                        let last = current.last!
                        let e = last.end ?? last.start ?? s
                        cues.append(Cue(start: offset + s, end: offset + max(e, s + 0.5), text: current.map(\.text).joined(separator: " ")))
                        current = []
                    }
                    for w in timedWords {
                        if let first = current.first?.start, let prevEnd = current.last?.end ?? current.last?.start, let ws = w.start {
                            let tooLong = (w.end ?? ws) - first > 5.5
                            let gap = ws - prevEnd > 0.9
                            if tooLong || gap || current.count >= 12 { flush() }
                        }
                        current.append(w)
                        if let ch = w.text.last, ".!?؟…".contains(ch), current.count >= 3 { flush() }
                    }
                    flush()
                } else if let s = seg.start {
                    let e = seg.end ?? s + 3
                    cues.append(Cue(start: offset + s, end: offset + max(e, s + 0.5), text: seg.text.trimmingCharacters(in: .whitespacesAndNewlines)))
                }
            }
        }
        return cues.filter { !$0.text.isEmpty }
    }

    static func srt(_ cues: [Cue]) -> String {
        cues.enumerated().map { i, c in
            "\(i + 1)\n\(timestamp(c.start)) --> \(timestamp(c.end))\n\(c.text)\n"
        }.joined(separator: "\n")
    }
}
