# Gooyesh — Model Installation & Management

This guide explains how model assets are imported, validated, and managed within **Gooyesh**.

---

## 1. Required Model Assets

Gooyesh requires two model files to operate:

1. **ASR Recognizer Models**:
   - **Default (`en-fa.tzf` / `en-fa.tzf.gz`)**: Multilingual Persian-English Zipformer2 model (~60M parameters, int4 weights, ~28.7 MiB compressed / ~34.6 MiB uncompressed, `TZF3`/`TZF4`).
   - **Shenava Rizeh v1.6 (`shenava-rizeh-v1.6.tzf`)**: Native TinyASR `TZF3` Zipformer2 RNN-T Persian-English model from [Reza2kn/Shenava-Rizeh-v1.6](https://huggingface.co/Reza2kn/Shenava-Rizeh-v1.6) on Hugging Face. Installed independently alongside `en-fa.tzf` and shares the existing `silero_vad.onnx`.

2. **Silero VAD Model**:
   - Official file: `silero_vad.onnx.gz` or `silero_vad.onnx`
   - Description: Silero Voice Activity Detector v5 (16,000 Hz branch).
   - Size: ~1.9 MiB (compressed `.gz`), ~2.3 MiB (uncompressed `.onnx`).
   - Format: Standard ONNX graph containing STFT convolutions and LSTM cell.

---

## 2. Automated vs. Manual Import

### Option A: Local Bundled Import (One-Click)
In the Gooyesh UI, go to **مدیریت مدل‌ها (Model Manager)** and click:
**«نصب خودکار مدل‌های داخلی پروژه»**

The application will read the bundled models from `vendor/tinyasr/models/`, decompress them if gzipped, validate their internal headers, and copy them to the local application data directory.

### Option B: Remote Model Hub (GitHub Repository)
1. Open the **Model Manager (مدیریت مدل‌ها)** tab.
2. Refresh the **Language Model Hub** to discover all models in the project's `models/` GitHub directory, including **Shenava Rizeh v1.6** (`shenava-rizeh-v1.6.tzf`).
3. Click **Download** to stream, verify (`TZF1`-`TZF5` + `tinyasr::Models::load`), and install the model under its own filename without overwriting `en-fa.tzf`.
4. Click **Activate** (when no recognition session is running) to switch models; your active choice persists across restarts.

### Option C: Manual Import
1. In the **مدیریت مدل‌ها** tab, click **انتخاب فایل...** next to the ASR model field and select a `.tzf` or `.tzf.gz` file (such as `shenava-rizeh-v1.6.tzf` or `en-fa.tzf.gz`).
2. Click **انتخاب فایل...** next to the VAD model field and select `silero_vad.onnx` or `silero_vad.onnx.gz`.
3. Click **«بررسی و نصب مدل‌های انتخابی»**. Manual import preserves the original ASR filename (stripping only a trailing `.gz` suffix) and never overwrites unrelated installed models.

---

## 3. Validation Logic

The backend validation performs the following checks before accepting model files:

1. **Gzip Decompression**: If the file starts with magic bytes `[0x1f, 0x8b]`, it is decompressed in memory using `flate2`.
2. **ASR Header Verification**: The uncompressed recognizer must begin with `b"TZF1"`, `b"TZF2"`, `b"TZF3"`, or `b"TZF4"`.
3. **VAD ONNX Structure**: The VAD file is parsed via `tinyasr::Vad::from_onnx`, ensuring the 16 kHz weights (`stft.forward_basis_buffer`, `decoder.rnn`) are present.
4. **End-to-End Test Load**: `tinyasr::Models::load` is invoked to verify that language codes match (`["en", "fa"]`).
5. **Storage**: Once verified, the uncompressed files are written to `%LOCALAPPDATA%\com.gooyesh.app\models\` for fast future loading.

---

## 4. Model Replacement & Removal

- **Unload**: Click **«تخلیه مدل از RAM»** to free memory without deleting files from disk.
- **Switch & Coexist**: Multiple `.tzf` models (e.g., `en-fa.tzf` and `shenava-rizeh-v1.6.tzf`) can remain installed simultaneously. Inactive models can be deleted individually.
- **Persistence**: Installed models and the active model selection (`active_asr_model`) persist across application restarts and updates.
