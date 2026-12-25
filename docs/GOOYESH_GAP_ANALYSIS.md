# Gooyesh — تحلیل اختلاف با معماری مصوب

مرجع‌ها:

- `Gooyesh_Technical_Architecture_FA.html` (نسخه ۱.۱، داخل همین شاخه)
- `gooyesh-architecture-recommendations.json` (پیشنهادهای اصلاح سند، ۲۰۲۶-۱۲-۲۵؛ خارج از مخزن)
- رفتار نسخهٔ Swift روی `main` (مرجع رفتار فعلی Gemini، Chunking و Resume)

این سند وضعیت پیاده‌سازی شاخهٔ مهاجرت را در برابر این مرجع‌ها نگه می‌دارد. فایل‌های مرجع نیازمندی‌اند؛ هر تغییر خارج از آن‌ها جداگانه در بخش «تغییرهای خارج از محدودهٔ مرجع» ثبت می‌شود.

## وضعیت

| محور | هدف مرجع | وضعیت |
|---|---|---|
| ساختار crateها | `gooyesh-core`، `gooyesh-platform` و اپ Tauri | Workspace ساخته شد. کد جدید در core نوشته می‌شود؛ انتقال کد واردشده از VoxaLocal مرحله‌ای است (پایین را ببینید). |
| ذخیرهٔ امن کلید | Keychain / Credential Manager / Secret Service | در `gooyesh-platform::credentials`. featureهای بومی `keyring` فعال شدند (قبلاً فعال نبودند و کلید فقط در حافظه می‌ماند). نسخهٔ قدیمی SQLite تنها پس از خواندن موفق از مخزن امن پاک می‌شود. |
| چرخهٔ عمر TinyASR | بارگذاری تنبل، تخلیه پس از ۵ دقیقه بیکاری (قابل تنظیم، صفر = فوری)، سقف Thread پیش‌فرض ۴ | در دست انجام |
| Gemini Transcribe 1 | مدل اختصاصی رونویسی، Diarization، Smart، زمان‌بندی کلمه | در دست انجام |
| فایل‌های بلند | Chunk، Files API، Resume، Rate limiter، کوتاه‌شدن تطبیقی هنگام ۵۰۳، Proxy | در دست انجام |
| نقش موتورها | Push-to-Talk محلی، فایل با Gemini | در دست انجام |
| مدیریت مدل | مانیفست Gooyesh، SHA-256، دانلود قابل ادامه، جابه‌جایی اتمی، rollback | در دست انجام |

## محدودیت‌های شناخته‌شده

- **کلید Linux:** اگر Secret Service در دسترس نباشد، ذخیرهٔ کلید با خطای روشن شکست می‌خورد. fallback با هشدار هنوز پیاده نشده است.

## تغییرهای خارج از محدودهٔ مرجع

- **CI:** `Cargo.lock` از `src-tauri/` به ریشهٔ workspace منتقل شد و اجرای CI نسخهٔ resolve‌شدهٔ آن را به‌صورت artifact ذخیره می‌کند.

## خارج از این دور (ثبت‌شده، پیاده‌نشده)

- رابط Svelte/Preact (رابط فعلی React از VoxaLocal است).
- میانبر کلید تکی (مثل Option راست) با hook سطح پایین؛ `tauri-plugin-global-shortcut` آن را پشتیبانی نمی‌کند.
- destroy کامل WebView هنگام بستن پنجره و ساخت overlay فقط هنگام ضبط.
- CI روی macOS و Windows، امضای کد، `tauri-plugin-updater` و `latest.json`.
- قابلیت‌های VoxaLocal خارج از سند Gooyesh (wake word «Hey Voxa» با `sherpa-onnx`) دست‌نخورده مانده‌اند.
