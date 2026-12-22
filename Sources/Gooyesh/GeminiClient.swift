import Foundation

struct TranscriptWord: Codable {
    var text: String
    var start: Double?
    var end: Double?
}

struct TranscriptSegment: Codable {
    var text: String
    var speaker: String?
    var start: Double?
    var end: Double?
    var words: [TranscriptWord]
}

struct Transcript: Codable {
    var segments: [TranscriptSegment]

    var plainText: String {
        segments.map { $0.text.trimmingCharacters(in: .whitespacesAndNewlines) }
            .filter { !$0.isEmpty }
            .joined(separator: " ")
    }
}

struct TranscriptionOptions {
    var languageCodes: [String]
    var vocabulary: [String]
    var wordTimestamps: Bool
    var diarization: Bool
    var smart: Bool

    var configJSON: [String: Any] {
        var c: [String: Any] = [:]
        if !languageCodes.isEmpty { c["languageCodes"] = languageCodes }
        if !vocabulary.isEmpty { c["customVocabulary"] = vocabulary }
        if smart {
            c["mode"] = "SMART"
        } else {
            if wordTimestamps { c["wordTimestamp"] = true }
            if diarization { c["diarization"] = true }
        }
        return c
    }
}

enum AudioInput {
    case inline(Data, mime: String)
    case remote(uri: String, mime: String)
}

struct RemoteFile {
    var name: String
    var uri: String
    var mimeType: String
    var state: String
}

struct GeminiError: LocalizedError {
    var status: Int
    var message: String
    var retryAfter: Double?

    /// Google is overloaded; long audio is refused first, so splitting the chunk helps.
    var isOverloaded: Bool { status == 503 || status == 500 || status == 504 }

    /// A daily quota is exhausted: retrying today is pointless.
    var isDailyQuota: Bool {
        guard status == 429 else { return false }
        let l = message.lowercased()
        return l.contains("per day") || l.contains("perday") || l.contains("daily")
    }

    var isRetryable: Bool { [408, 429, 500, 502, 503, 504].contains(status) && !isDailyQuota }

    /// One short line for progress messages.
    var shortReason: String {
        switch status {
        case 503, 500, 504: return "سرور گوگل شلوغ است (\(status))"
        case 429: return isDailyQuota ? "سهمیهٔ روزانه تمام شده (۴۲۹)" : "سقف دقیقه‌ای پر شده (۴۲۹)"
        case 408: return "مهلت پاسخ سرور تمام شد (۴۰۸)"
        case 502: return "خطای موقت سرور گوگل (۵۰۲)"
        default: return "خطای \(status)"
        }
    }

    var errorDescription: String? {
        let lower = message.lowercased()
        if lower.contains("location is not supported") || lower.contains("user location") {
            return "گوگل این سرویس را از موقعیت فعلی شما ارائه نمی‌کند. در تنظیمات، پراکسی یا VPN خارج از ایران را فعال کنید.\n(\(message))"
        }
        if lower.contains("api key not valid") || lower.contains("api_key_invalid") {
            return "کلید API نامعتبر است. کلید را در تنظیمات بررسی کنید."
        }
        switch status {
        case 0: return message
        case 400: return "درخواست نامعتبر بود (۴۰۰): \(message)"
        case 401, 403:
            if message.contains("<html") || message.isEmpty {
                return "دسترسی رد شد (\(status)). احتمالاً سرور گوگل از این شبکه باز نمی‌شود؛ پراکسی یا VPN را بررسی کنید."
            }
            return "دسترسی رد شد (\(status)): \(message)"
        case 404: return "مدل یا فایل پیدا نشد (۴۰۴). نام مدل را در تنظیمات بررسی کنید: \(message)"
        case 429:
            if isDailyQuota {
                return "سهمیهٔ روزانهٔ نسخهٔ رایگان تمام شده است (۴۲۹). فردا (پس از نیمه‌شب به وقت کالیفرنیا، حدود ۱۱:۳۰ صبح تهران) دوباره شروع کنید تا کار از همان‌جا ادامه یابد، یا نسخهٔ پولی را فعال کنید."
            }
            return "سقف استفاده پر شده است (۴۲۹). کمی صبر کنید یا نسخهٔ پولی را فعال کنید.\n(\(message))"
        case 500, 503, 504:
            return "سرور گوگل در حال حاضر شلوغ است (\(status)) و درخواست را نپذیرفت. چند دقیقهٔ دیگر دوباره «شروع تبدیل» را بزنید؛ کار از همان‌جا ادامه می‌یابد."
        default: return "خطای سرور (\(status)): \(message)"
        }
    }
}

final class GeminiClient {
    static let shared = GeminiClient()
    private let base = "https://generativelanguage.googleapis.com"
    private var cachedSession: URLSession?
    private var cachedProxy: Settings.ProxySnapshot?
    private let lock = NSLock()

    private var settings: Settings { Settings.shared }

    private func session() throws -> URLSession {
        lock.lock(); defer { lock.unlock() }
        let proxy = settings.proxy
        if proxy.mode == .http || proxy.mode == .socks {
            if proxy.host.isEmpty {
                throw GeminiError(status: 0, message: "آدرس پراکسی وارد نشده است. در تنظیمات آدرس و پورت پراکسی را وارد کنید یا «تنظیمات سیستم» را انتخاب کنید.")
            }
            if proxy.port == nil {
                throw GeminiError(status: 0, message: "پورت پراکسی وارد نشده یا نامعتبر است (مثلاً 10808). در تنظیمات آن را درست کنید.")
            }
        }
        if let s = cachedSession, cachedProxy == proxy { return s }
        let config = URLSessionConfiguration.ephemeral
        config.timeoutIntervalForRequest = 900
        config.timeoutIntervalForResource = 3600
        switch proxy.mode {
        case .system:
            break
        case .none:
            config.connectionProxyDictionary = [:]
        case .http:
            if let port = proxy.port, !proxy.host.isEmpty {
                config.connectionProxyDictionary = [
                    kCFNetworkProxiesHTTPEnable as String: 1,
                    kCFNetworkProxiesHTTPProxy as String: proxy.host,
                    kCFNetworkProxiesHTTPPort as String: port,
                    kCFNetworkProxiesHTTPSEnable as String: 1,
                    kCFNetworkProxiesHTTPSProxy as String: proxy.host,
                    kCFNetworkProxiesHTTPSPort as String: port,
                ]
            }
        case .socks:
            if let port = proxy.port, !proxy.host.isEmpty {
                config.connectionProxyDictionary = [
                    kCFNetworkProxiesSOCKSEnable as String: 1,
                    kCFNetworkProxiesSOCKSProxy as String: proxy.host,
                    kCFNetworkProxiesSOCKSPort as String: port,
                ]
            }
        }
        cachedSession?.finishTasksAndInvalidate()
        let s = URLSession(configuration: config)
        cachedSession = s
        cachedProxy = proxy
        return s
    }

    private func apiKey() throws -> String {
        var key = settings.apiKey
        if key.isEmpty, let env = ProcessInfo.processInfo.environment["GOOYESH_API_KEY"] { key = env }
        if key.isEmpty { throw GeminiError(status: 0, message: "کلید API وارد نشده است. ابتدا در بخش تنظیمات کلید را ذخیره کنید.") }
        return key
    }

    private func check(_ data: Data, _ response: URLResponse) throws -> HTTPURLResponse {
        guard let http = response as? HTTPURLResponse else {
            throw GeminiError(status: 0, message: "پاسخ نامعتبر از سرور")
        }
        if (200..<300).contains(http.statusCode) {
            if http.url?.path.hasSuffix(":generateContent") == true { settings.countRequest() }
            return http
        }
        var message = String(data: data, encoding: .utf8) ?? ""
        if let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let err = obj["error"] as? [String: Any], let m = err["message"] as? String {
            message = m
        }
        if message.count > 600 { message = String(message.prefix(600)) }
        var retryAfter = (http.value(forHTTPHeaderField: "Retry-After")).flatMap(Double.init)
        if retryAfter == nil, let obj = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
           let details = (obj["error"] as? [String: Any])?["details"] as? [[String: Any]] {
            for d in details {
                if let delay = d["retryDelay"] as? String, let secs = Double(delay.trimmingCharacters(in: CharacterSet(charactersIn: "s"))) {
                    retryAfter = secs
                }
                if let violations = d["violations"] as? [[String: Any]] {
                    let ids = violations.compactMap { $0["quotaId"] as? String }.joined(separator: " ")
                    if !ids.isEmpty { message += " [\(ids)]" }
                }
            }
        }
        if http.statusCode < 500, http.url?.path.hasSuffix(":generateContent") == true { settings.countRequest() }
        Log.write("HTTP \(http.statusCode): \(message)")
        throw GeminiError(status: http.statusCode, message: message, retryAfter: retryAfter)
    }

    static func isRetryableNetwork(_ error: Error) -> Bool {
        guard let u = error as? URLError else { return false }
        return [.timedOut, .networkConnectionLost, .notConnectedToInternet, .cannotConnectToHost, .dnsLookupFailed, .cannotFindHost, .secureConnectionFailed].contains(u.code)
    }

    /// A short Persian reason for any error, for progress lines.
    static func reason(_ error: Error) -> String {
        if let g = error as? GeminiError { return g.shortReason }
        if let u = error as? URLError {
            switch u.code {
            case .timedOut: return "مهلت اتصال تمام شد"
            case .cannotConnectToHost, .cannotFindHost, .dnsLookupFailed: return "اتصال به گوگل برقرار نشد (پراکسی/VPN را بررسی کنید)"
            case .networkConnectionLost: return "اتصال قطع شد"
            case .notConnectedToInternet: return "اینترنت وصل نیست"
            case .secureConnectionFailed: return "اتصال امن برقرار نشد (پراکسی/VPN را بررسی کنید)"
            default: return "خطای شبکه (\(u.code.rawValue))"
            }
        }
        return error.localizedDescription
    }

    /// Retries on rate limits, server errors and dropped connections with exponential back-off.
    func withRetry<T>(attempts: Int = 6, onRetry: ((String) -> Void)? = nil, _ op: () async throws -> T) async throws -> T {
        var delay: Double = 5
        var attempt = 1
        while true {
            do {
                return try await op()
            } catch {
                try Task.checkCancellation()
                var wait = delay
                let retryable: Bool
                if let g = error as? GeminiError {
                    retryable = g.isRetryable
                    if let ra = g.retryAfter { wait = max(wait, min(ra, 120)) }
                } else {
                    retryable = Self.isRetryableNetwork(error)
                }
                Log.write("attempt \(attempt) failed: \(Self.reason(error)) — \(error.localizedDescription)")
                if !retryable || attempt >= attempts { throw error }
                onRetry?("\(Self.reason(error))؛ تلاش دوباره تا \(Int(wait)) ثانیهٔ دیگر (\(attempt)/\(attempts - 1))")
                try await Task.sleep(nanoseconds: UInt64(wait * 1_000_000_000))
                delay = min(delay * 2, 60)
                attempt += 1
            }
        }
    }

    // MARK: - Transcription

    func transcribe(_ audio: AudioInput, options: TranscriptionOptions) async throws -> Transcript {
        let key = try apiKey()
        let model = settings.modelID.trimmingCharacters(in: .whitespaces)
        guard let url = URL(string: "\(base)/v1beta/models/\(model):generateContent") else {
            throw GeminiError(status: 0, message: "نام مدل نامعتبر است")
        }
        let part: [String: Any]
        switch audio {
        case let .inline(data, mime):
            part = ["inlineData": ["mimeType": mime, "data": data.base64EncodedString()]]
        case let .remote(uri, mime):
            part = ["fileData": ["mimeType": mime, "fileUri": uri]]
        }
        var generationConfig: [String: Any] = [:]
        let tc = options.configJSON
        generationConfig["audioTranscriptionConfig"] = tc
        let body: [String: Any] = [
            "contents": [["role": "user", "parts": [part]]],
            "generationConfig": generationConfig,
        ]
        var req = URLRequest(url: url)
        req.httpMethod = "POST"
        req.setValue("application/json", forHTTPHeaderField: "Content-Type")
        req.setValue(key, forHTTPHeaderField: "x-goog-api-key")
        req.httpBody = try JSONSerialization.data(withJSONObject: body)
        let (data, response) = try await (try session()).data(for: req)
        _ = try check(data, response)
        return try Self.parseTranscript(data)
    }

    static func parseOffset(_ v: Any?) -> Double? {
        if let s = v as? String {
            return Double(s.trimmingCharacters(in: CharacterSet(charactersIn: "s")))
        }
        if let n = v as? NSNumber { return n.doubleValue }
        if let o = v as? [String: Any] {
            let sec = (o["seconds"] as? NSNumber)?.doubleValue ?? Double(o["seconds"] as? String ?? "") ?? 0
            let nanos = (o["nanos"] as? NSNumber)?.doubleValue ?? 0
            return sec + nanos / 1e9
        }
        return nil
    }

    static func parseTranscript(_ data: Data) throws -> Transcript {
        guard let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw GeminiError(status: 0, message: "پاسخ سرور قابل خواندن نبود")
        }
        guard let candidates = obj["candidates"] as? [[String: Any]], let first = candidates.first else {
            if let fb = obj["promptFeedback"] as? [String: Any], let reason = fb["blockReason"] as? String {
                throw GeminiError(status: 0, message: "درخواست توسط گوگل رد شد: \(reason)")
            }
            return Transcript(segments: [])
        }
        let parts = ((first["content"] as? [String: Any])?["parts"] as? [[String: Any]]) ?? []
        var segments: [TranscriptSegment] = []
        for part in parts {
            if part["thought"] as? Bool == true { continue }
            let at = part["audioTranscription"] as? [String: Any]
            let text = (at?["text"] as? String) ?? (part["text"] as? String) ?? ""
            var words: [TranscriptWord] = []
            for w in (at?["words"] as? [[String: Any]]) ?? [] {
                let wt = (w["word"] as? String) ?? (w["text"] as? String) ?? ""
                if wt.isEmpty { continue }
                words.append(TranscriptWord(text: wt, start: parseOffset(w["startOffset"]), end: parseOffset(w["endOffset"])))
            }
            if text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty && words.isEmpty { continue }
            segments.append(TranscriptSegment(
                text: text.isEmpty ? words.map(\.text).joined(separator: " ") : text,
                speaker: at?["speakerLabel"] as? String,
                start: parseOffset(at?["startOffset"]) ?? words.first?.start,
                end: parseOffset(at?["endOffset"]) ?? words.last?.end,
                words: words
            ))
        }
        return Transcript(segments: segments)
    }

    // MARK: - Files API

    func upload(fileURL: URL, mime: String) async throws -> RemoteFile {
        let key = try apiKey()
        let size = (try FileManager.default.attributesOfItem(atPath: fileURL.path)[.size] as? NSNumber)?.intValue ?? 0
        var start = URLRequest(url: URL(string: "\(base)/upload/v1beta/files")!)
        start.httpMethod = "POST"
        start.setValue(key, forHTTPHeaderField: "x-goog-api-key")
        start.setValue("resumable", forHTTPHeaderField: "X-Goog-Upload-Protocol")
        start.setValue("start", forHTTPHeaderField: "X-Goog-Upload-Command")
        start.setValue(String(size), forHTTPHeaderField: "X-Goog-Upload-Header-Content-Length")
        start.setValue(mime, forHTTPHeaderField: "X-Goog-Upload-Header-Content-Type")
        start.setValue("application/json", forHTTPHeaderField: "Content-Type")
        start.httpBody = try JSONSerialization.data(withJSONObject: ["file": ["display_name": fileURL.lastPathComponent]])
        let (d1, r1) = try await (try session()).data(for: start)
        let http = try check(d1, r1)
        guard let uploadURLString = http.value(forHTTPHeaderField: "X-Goog-Upload-URL"),
              let uploadURL = URL(string: uploadURLString) else {
            throw GeminiError(status: 0, message: "سرور آدرس آپلود را برنگرداند")
        }
        var up = URLRequest(url: uploadURL)
        up.httpMethod = "POST"
        up.setValue(String(size), forHTTPHeaderField: "Content-Length")
        up.setValue("0", forHTTPHeaderField: "X-Goog-Upload-Offset")
        up.setValue("upload, finalize", forHTTPHeaderField: "X-Goog-Upload-Command")
        let (d2, r2) = try await (try session()).upload(for: up, fromFile: fileURL)
        _ = try check(d2, r2)
        return try parseFile(d2)
    }

    private func parseFile(_ data: Data) throws -> RemoteFile {
        guard let obj = try JSONSerialization.jsonObject(with: data) as? [String: Any] else {
            throw GeminiError(status: 0, message: "پاسخ آپلود قابل خواندن نبود")
        }
        let f = (obj["file"] as? [String: Any]) ?? obj
        guard let name = f["name"] as? String, let uri = f["uri"] as? String else {
            throw GeminiError(status: 0, message: "پاسخ آپلود ناقص بود")
        }
        return RemoteFile(name: name, uri: uri, mimeType: f["mimeType"] as? String ?? "", state: f["state"] as? String ?? "ACTIVE")
    }

    func waitUntilActive(_ file: RemoteFile) async throws -> RemoteFile {
        var current = file
        let key = try apiKey()
        var waited = 0.0
        while current.state == "PROCESSING" || current.state == "STATE_UNSPECIFIED" {
            if waited > 600 { throw GeminiError(status: 0, message: "پردازش فایل در سرور گوگل بیش از حد طول کشید") }
            try await Task.sleep(nanoseconds: 2_000_000_000)
            waited += 2
            var req = URLRequest(url: URL(string: "\(base)/v1beta/\(current.name)")!)
            req.setValue(key, forHTTPHeaderField: "x-goog-api-key")
            let (d, r) = try await (try session()).data(for: req)
            _ = try check(d, r)
            current = try parseFile(d)
        }
        if current.state == "FAILED" { throw GeminiError(status: 0, message: "گوگل نتوانست فایل آپلودشده را پردازش کند") }
        return current
    }

    func delete(_ file: RemoteFile) async {
        guard let key = try? apiKey(), let url = URL(string: "\(base)/v1beta/\(file.name)") else { return }
        var req = URLRequest(url: url)
        req.httpMethod = "DELETE"
        req.setValue(key, forHTTPHeaderField: "x-goog-api-key")
        _ = try? await (try session()).data(for: req)
    }

    /// Checks the key, the network path and that the model exists.
    func testConnection() async throws -> String {
        let key = try apiKey()
        let model = settings.modelID.trimmingCharacters(in: .whitespaces)
        var req = URLRequest(url: URL(string: "\(base)/v1beta/models/\(model)")!)
        req.setValue(key, forHTTPHeaderField: "x-goog-api-key")
        req.timeoutInterval = 30
        let (d, r) = try await (try session()).data(for: req)
        _ = try check(d, r)
        let obj = try? JSONSerialization.jsonObject(with: d) as? [String: Any]
        let name = obj?["displayName"] as? String ?? model
        return "اتصال برقرار است. مدل «\(name)» در دسترس است."
    }
}
