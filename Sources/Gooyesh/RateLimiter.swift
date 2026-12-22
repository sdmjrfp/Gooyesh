import Foundation

/// Keeps requests under the per-minute token and request limits of the chosen tier.
actor RateLimiter {
    static let shared = RateLimiter()
    private var events: [(date: Date, tokens: Int)] = []

    static func estimateTokens(seconds: Double) -> Int {
        Int(seconds * 25 + seconds / 60 * 220 + 600)
    }

    func acquire(tokens: Int, tier: Tier, onWait: (@Sendable (Int) -> Void)? = nil) async throws {
        while true {
            try Task.checkCancellation()
            let now = Date()
            events.removeAll { now.timeIntervalSince($0.date) > 60 }
            let used = events.reduce(0) { $0 + $1.tokens }
            let fitsTokens = used + tokens <= tier.tokensPerMinute || events.isEmpty
            let fitsRequests = events.count < tier.requestsPerMinute
            if fitsTokens && fitsRequests {
                events.append((now, tokens))
                return
            }
            let oldest = events.first?.date ?? now
            let wait = max(1, 61 - now.timeIntervalSince(oldest))
            onWait?(Int(wait.rounded(.up)))
            try await Task.sleep(nanoseconds: UInt64(min(wait, 5) * 1_000_000_000))
        }
    }
}
