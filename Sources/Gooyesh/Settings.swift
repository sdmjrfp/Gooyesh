import Foundation
import SwiftUI

enum ProxyMode: String, CaseIterable, Identifiable {
    case system, none, http, socks
    var id: String { rawValue }
    var title: String {
        switch self {
        case .system: return "تنظیمات سیستم (پیش‌فرض)"
        case .none: return "بدون پراکسی"
        case .http: return "HTTP / HTTPS"
        case .socks: return "SOCKS5"
        }
    }
}

enum Tier: String, CaseIterable, Identifiable {
    case free, paid
    var id: String { rawValue }
    var title: String { self == .free ? "رایگان" : "پولی" }
    var tokensPerMinute: Int { self == .free ? 90_000 : 900_000 }
    var requestsPerMinute: Int { self == .free ? 28 : 140 }
}

struct LanguageOption: Identifiable, Hashable {
    let code: String
    let title: String
    var id: String { code }

    static let all: [LanguageOption] = [
        .init(code: "fa-IR", title: "فارسی"),
        .init(code: "", title: "تشخیص خودکار"),
        .init(code: "en-US", title: "انگلیسی (آمریکا)"),
        .init(code: "en-GB", title: "انگلیسی (بریتانیا)"),
        .init(code: "ar-EG", title: "عربی"),
        .init(code: "tr-TR", title: "ترکی"),
        .init(code: "de-DE", title: "آلمانی"),
        .init(code: "fr-FR", title: "فرانسوی"),
    ]
}

final class Settings: ObservableObject {
    static let shared = Settings()
    private let d = UserDefaults.standard

    @Published private(set) var apiKey: String
    @Published var modelID: String { didSet { d.set(modelID, forKey: "modelID") } }
    @Published var languageCode: String { didSet { d.set(languageCode, forKey: "languageCode") } }
    @Published var vocabularyText: String { didSet { d.set(vocabularyText, forKey: "vocabulary") } }
    @Published var tier: Tier { didSet { d.set(tier.rawValue, forKey: "tier") } }

    @Published var proxyMode: ProxyMode { didSet { d.set(proxyMode.rawValue, forKey: "proxyMode") } }
    @Published var proxyHost: String { didSet { d.set(proxyHost, forKey: "proxyHost") } }
    @Published var proxyPort: String { didSet { d.set(proxyPort, forKey: "proxyPort") } }

    @Published var pttEnabled: Bool { didSet { d.set(pttEnabled, forKey: "pttEnabled") } }
    @Published var hotkey: Hotkey { didSet { d.set(try? JSONEncoder().encode(hotkey), forKey: "hotkey") } }
    @Published var micSmartMode: Bool { didSet { d.set(micSmartMode, forKey: "micSmartMode") } }
    @Published var playSounds: Bool { didSet { d.set(playSounds, forKey: "playSounds") } }
    @Published var restoreClipboard: Bool { didSet { d.set(restoreClipboard, forKey: "restoreClipboard") } }

    @Published var fileDiarization: Bool { didSet { d.set(fileDiarization, forKey: "fileDiarization") } }
    @Published var fileSRT: Bool { didSet { d.set(fileSRT, forKey: "fileSRT") } }
    @Published var fileSmartMode: Bool { didSet { d.set(fileSmartMode, forKey: "fileSmartMode") } }
    @Published var outputFolder: String { didSet { d.set(outputFolder, forKey: "outputFolder") } }

    @Published private(set) var requestsToday: Int

    private init() {
        apiKey = Keychain.load() ?? ""
        modelID = d.string(forKey: "modelID") ?? "gemini-transcribe-1"
        languageCode = d.string(forKey: "languageCode") ?? "fa-IR"
        vocabularyText = d.string(forKey: "vocabulary") ?? ""
        tier = Tier(rawValue: d.string(forKey: "tier") ?? "") ?? .free
        proxyMode = ProxyMode(rawValue: d.string(forKey: "proxyMode") ?? "") ?? .system
        proxyHost = d.string(forKey: "proxyHost") ?? "127.0.0.1"
        proxyPort = d.string(forKey: "proxyPort") ?? ""
        pttEnabled = d.object(forKey: "pttEnabled") as? Bool ?? true
        if let data = d.data(forKey: "hotkey"), let hk = try? JSONDecoder().decode(Hotkey.self, from: data) {
            hotkey = hk
        } else {
            hotkey = .default
        }
        micSmartMode = d.object(forKey: "micSmartMode") as? Bool ?? false
        playSounds = d.object(forKey: "playSounds") as? Bool ?? true
        restoreClipboard = d.object(forKey: "restoreClipboard") as? Bool ?? true
        fileDiarization = d.object(forKey: "fileDiarization") as? Bool ?? false
        fileSRT = d.object(forKey: "fileSRT") as? Bool ?? true
        fileSmartMode = d.object(forKey: "fileSmartMode") as? Bool ?? false
        outputFolder = d.string(forKey: "outputFolder") ?? ""

        let today = Settings.dayStamp()
        if d.string(forKey: "requestsDay") == today {
            requestsToday = d.integer(forKey: "requestsCount")
        } else {
            requestsToday = 0
        }
    }

    func setAPIKey(_ key: String) {
        let trimmed = key.trimmingCharacters(in: .whitespacesAndNewlines)
        Keychain.save(trimmed)
        apiKey = trimmed
    }

    var vocabulary: [String] {
        vocabularyText
            .split(whereSeparator: { $0 == "\n" || $0 == "،" || $0 == "," })
            .map { $0.trimmingCharacters(in: .whitespaces) }
            .filter { !$0.isEmpty }
            .prefix(1000)
            .map { String($0) }
    }

    var languageCodes: [String] { languageCode.isEmpty ? [] : [languageCode] }

    /// Requests per day are counted in Pacific time, like Google's quota reset.
    private static func dayStamp() -> String {
        let f = DateFormatter()
        f.timeZone = TimeZone(identifier: "America/Los_Angeles")
        f.dateFormat = "yyyy-MM-dd"
        return f.string(from: Date())
    }

    func countRequest() {
        let today = Settings.dayStamp()
        let run = {
            if self.d.string(forKey: "requestsDay") != today {
                self.d.set(today, forKey: "requestsDay")
                self.requestsToday = 0
            }
            self.requestsToday += 1
            self.d.set(self.requestsToday, forKey: "requestsCount")
        }
        if Thread.isMainThread { run() } else { DispatchQueue.main.async(execute: run) }
    }

    struct ProxySnapshot: Equatable {
        var mode: ProxyMode
        var host: String
        var port: Int?
    }

    var proxy: ProxySnapshot {
        ProxySnapshot(mode: proxyMode, host: proxyHost.trimmingCharacters(in: .whitespaces), port: Int(proxyPort.trimmingCharacters(in: .whitespaces)))
    }
}
