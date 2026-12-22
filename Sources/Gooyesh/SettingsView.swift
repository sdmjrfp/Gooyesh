import AppKit
import SwiftUI

struct SettingsView: View {
    @ObservedObject private var settings = Settings.shared
    @StateObject private var ui = SettingsViewState()

    private var version: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev"
    }

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 14) {
                GroupBox {
                    VStack(alignment: .leading, spacing: 10) {
                        HStack {
                            Group {
                                if ui.showKey {
                                    TextField("کلید API", text: $ui.keyDraft)
                                } else {
                                    SecureField("کلید API", text: $ui.keyDraft)
                                }
                            }
                            .textFieldStyle(.roundedBorder)
                            .environment(\.layoutDirection, .leftToRight)
                            Button { ui.showKey.toggle() } label: { Image(systemName: ui.showKey ? "eye.slash" : "eye") }
                                .buttonStyle(.borderless)
                            Button("ذخیره") {
                                settings.setAPIKey(ui.keyDraft)
                                ui.testResult = nil
                            }
                            .disabled(ui.keyDraft.trimmingCharacters(in: .whitespaces) == settings.apiKey)
                        }
                        HStack {
                            Text(settings.apiKey.isEmpty ? "کلیدی ذخیره نشده است." : "کلید در Keychain مک ذخیره شده است.")
                                .font(.caption).foregroundStyle(.secondary)
                            Spacer()
                            Link("دریافت کلید از Google AI Studio", destination: URL(string: "https://aistudio.google.com/apikey")!)
                                .font(.caption)
                        }
                        Picker("نسخه", selection: $settings.tier) {
                            ForEach(Tier.allCases) { Text($0.title).tag($0) }
                        }
                        .pickerStyle(.segmented)
                        .frame(maxWidth: 260)
                        Text(settings.tier == .free
                             ? "نسخهٔ رایگان: حدود یک ساعت صدا در هر دقیقه و ۳۰۰ درخواست در روز. گوگل ممکن است صداهای ارسالی را برای بهبود محصولاتش استفاده کند؛ برای صداهای محرمانه نسخهٔ پولی را فعال کنید."
                             : "نسخهٔ پولی: حدود ۰٫۱۹ دلار برای هر ساعت صدا. داده‌ها برای آموزش استفاده نمی‌شوند. سرعت ارسال بالاتر می‌رود.")
                            .font(.caption).foregroundStyle(.secondary)
                    }
                    .padding(4)
                } label: { Text("حساب گوگل جمینای").font(.headline) }

                GroupBox {
                    VStack(alignment: .leading, spacing: 10) {
                        Picker("روش اتصال", selection: $settings.proxyMode) {
                            ForEach(ProxyMode.allCases) { Text($0.title).tag($0) }
                        }
                        .frame(maxWidth: 360)
                        if settings.proxyMode == .http || settings.proxyMode == .socks {
                            HStack {
                                TextField("آدرس (مثلاً 127.0.0.1 یا socks5://127.0.0.1:10808)", text: $settings.proxyHost)
                                    .textFieldStyle(.roundedBorder)
                                    .environment(\.layoutDirection, .leftToRight)
                                    .onSubmit { settings.normalizeProxyFields() }
                                    .onChange(of: settings.proxyHost) { _, _ in
                                        if settings.proxyHost.contains("://") { settings.normalizeProxyFields() }
                                    }
                                TextField("پورت", text: $settings.proxyPort)
                                    .textFieldStyle(.roundedBorder)
                                    .frame(width: 90)
                                    .environment(\.layoutDirection, .leftToRight)
                            }
                        }
                        Text("API گوگل از ایران مستقیم باز نمی‌شود. اگر VPN شما کل سیستم را پوشش می‌دهد، «تنظیمات سیستم» کافی است؛ اگر برنامهٔ فیلترشکن یک پورت محلی می‌دهد (مثلاً v2rayN، Clash یا Hiddify)، نوع و پورت آن را اینجا وارد کنید.")
                            .font(.caption).foregroundStyle(.secondary)
                        HStack {
                            Button {
                                runTest()
                            } label: {
                                if ui.testing { ProgressView().controlSize(.small) } else { Text("آزمایش اتصال") }
                            }
                            .disabled(ui.testing || settings.apiKey.isEmpty)
                            if let r = ui.testResult {
                                Image(systemName: r.ok ? "checkmark.circle.fill" : "xmark.octagon.fill")
                                    .foregroundStyle(r.ok ? Color.green : Color.red)
                                Text(r.text).font(.caption).textSelection(.enabled)
                            }
                        }
                    }
                    .padding(4)
                } label: { Text("اتصال و پراکسی").font(.headline) }

                GroupBox {
                    VStack(alignment: .leading, spacing: 10) {
                        Picker("زبان گفتار", selection: $settings.languageCode) {
                            ForEach(LanguageOption.all) { Text($0.title).tag($0.code) }
                        }
                        .frame(maxWidth: 320)
                        VStack(alignment: .leading, spacing: 4) {
                            Text("فهرست اصطلاحات (هر خط یک مورد، حداکثر ۱٬۰۰۰)")
                            TextEditor(text: $settings.vocabularyText)
                                .font(.body)
                                .frame(minHeight: 90)
                                .overlay(RoundedRectangle(cornerRadius: 6).stroke(Color.secondary.opacity(0.3)))
                            Text("نام آدم‌ها، شرکت‌ها، داروها، اصطلاحات تخصصی و هر واژه‌ای که مدل ممکن است غلط بنویسد. واژه‌های معمولی را اضافه نکنید.")
                                .font(.caption).foregroundStyle(.secondary)
                        }
                        HStack {
                            Text("شناسهٔ مدل:")
                            TextField("gemini-transcribe-1", text: $settings.modelID)
                                .textFieldStyle(.roundedBorder)
                                .frame(maxWidth: 240)
                                .environment(\.layoutDirection, .leftToRight)
                            if settings.modelID != "gemini-transcribe-1" {
                                Button("پیش‌فرض") { settings.modelID = "gemini-transcribe-1" }
                            }
                        }
                    }
                    .padding(4)
                } label: { Text("تبدیل گفتار").font(.headline) }

                HStack {
                    Text("گویش \(version) — متن‌باز با لایسنس MIT")
                    Spacer()
                    Link("صفحهٔ پروژه در گیت‌هاب", destination: URL(string: "https://github.com/sdmjrfp/Gooyesh")!)
                }
                .font(.caption)
                .foregroundStyle(.secondary)
            }
            .padding(4)
        }
        .onAppear { ui.keyDraft = settings.apiKey }
    }

    private func runTest() {
        settings.normalizeProxyFields()
        ui.testing = true
        ui.testResult = nil
        Task {
            do {
                let msg = try await GeminiClient.shared.testConnection()
                ui.testResult = (true, msg)
            } catch {
                ui.testResult = (false, error.localizedDescription)
            }
            ui.testing = false
        }
    }
}
