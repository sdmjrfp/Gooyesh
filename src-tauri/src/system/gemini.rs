use std::time::Instant;

use base64::Engine as _;
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::updater::build_https_agent;

pub const GEMINI_SETTINGS_KEY: &str = "gemini_settings";
pub const EXECUTION_MODE_KEY: &str = "execution_mode";
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-3.8-flash";
pub const ADVANCED_GEMINI_MODEL: &str = "gemini-3.1-pro-preview";

const RETIRED_GEMINI_MODELS: &[&str] = &[
    "gemini-2.5-flash",
    "gemini-2.5-flash-lite",
    "gemini-2.5-pro",
    "gemini-2.0-flash",
    "gemini-2.0-flash-lite",
    "gemini-1.5-flash",
    "gemini-1.5-pro",
];

/// Migrates known retired Gemini model IDs to `DEFAULT_GEMINI_MODEL` while
/// preserving active standard models and unknown custom model identifiers.
pub fn migrate_legacy_model_id(raw: &str) -> (String, bool) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return (DEFAULT_GEMINI_MODEL.to_string(), true);
    }
    if RETIRED_GEMINI_MODELS.contains(&trimmed) {
        return (DEFAULT_GEMINI_MODEL.to_string(), true);
    }
    (trimmed.to_string(), false)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ExecutionMode {
    Offline,
    Online,
}

impl Default for ExecutionMode {
    fn default() -> Self {
        Self::Offline
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GeminiPromptPreset {
    Grammar,
    Formal,
    Summarize,
    TranslateFaEn,
    Custom,
}

impl Default for GeminiPromptPreset {
    fn default() -> Self {
        Self::Grammar
    }
}

impl GeminiPromptPreset {
    pub fn instruction(self, custom_prompt: &str) -> String {
        match self {
            Self::Grammar => "Correct punctuation, half-spaces (ZWNJ in Persian), spelling, and obvious ASR recognition errors in the following Persian/English transcript without inventing words or facts. Preserve the original meaning, the speaker's language (including mixed Persian and English in the same sentence), medical/scientific/technical terms, names, numbers, identifiers, and English abbreviations. Return ONLY the corrected transcript without commentary.".to_string(),
            Self::Formal => "Rewrite the following dictated transcript into clear, polite, formal business prose in the same language. Fix grammar and punctuation without inventing facts. Return ONLY the rewritten text.".to_string(),
            Self::Summarize => "Summarize the key points of the following transcript concisely as clean bullet points in the original language. Return ONLY the summary.".to_string(),
            Self::TranslateFaEn => "If the transcript is mainly Persian, translate it into natural fluent English. If it is mainly English, translate it into natural fluent Persian with proper half-spaces (ZWNJ). Return ONLY the translation.".to_string(),
            Self::Custom => {
                let trimmed = custom_prompt.trim();
                if trimmed.is_empty() {
                    Self::Grammar.instruction("")
                } else {
                    trimmed.to_string()
                }
            }
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeminiSettings {
    #[serde(default)]
    pub api_key: String,
    #[serde(default = "default_gemini_model")]
    pub model: String,
    #[serde(default)]
    pub preset: GeminiPromptPreset,
    #[serde(default = "default_custom_prompt")]
    pub custom_prompt: String,
    #[serde(default = "default_true")]
    pub auto_refine_dictation: bool,
}

fn default_gemini_model() -> String {
    DEFAULT_GEMINI_MODEL.to_string()
}

fn default_custom_prompt() -> String {
    GeminiPromptPreset::Grammar.instruction("")
}

fn default_true() -> bool {
    true
}

impl Default for GeminiSettings {
    fn default() -> Self {
        Self {
            api_key: String::new(),
            model: default_gemini_model(),
            preset: GeminiPromptPreset::Grammar,
            custom_prompt: default_custom_prompt(),
            auto_refine_dictation: true,
        }
    }
}

impl GeminiSettings {
    pub fn from_persisted_json(raw: &str) -> Self {
        Self::from_persisted_json_with_migration(raw).0
    }

    pub fn from_persisted_json_with_migration(raw: &str) -> (Self, bool) {
        match serde_json::from_str::<GeminiSettings>(raw) {
            Ok(mut parsed) => {
                let (migrated_model, changed) = migrate_legacy_model_id(&parsed.model);
                parsed.model = migrated_model;
                parsed.api_key = parsed.api_key.trim().to_string();
                (parsed, changed)
            }
            Err(err) => {
                log::warn!("Corrupt Gemini settings JSON ({err}); using safe defaults.");
                (Self::default(), false)
            }
        }
    }

    pub fn to_public(&self) -> GeminiSettingsPublic {
        let trimmed = self.api_key.trim();
        GeminiSettingsPublic {
            has_api_key: !trimmed.is_empty(),
            masked_api_key: mask_api_key(trimmed),
            model: self.model.clone(),
            preset: self.preset,
            custom_prompt: self.custom_prompt.clone(),
            auto_refine_dictation: self.auto_refine_dictation,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeminiSettingsPublic {
    pub has_api_key: bool,
    pub masked_api_key: String,
    pub model: String,
    pub preset: GeminiPromptPreset,
    pub custom_prompt: String,
    pub auto_refine_dictation: bool,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeminiSettingsUpdate {
    pub api_key: Option<String>,
    pub model: String,
    pub preset: GeminiPromptPreset,
    pub custom_prompt: String,
    pub auto_refine_dictation: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExecutionModePayload {
    pub mode: ExecutionMode,
    pub has_api_key: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GeminiTestResult {
    pub ok: bool,
    pub latency_ms: u64,
    pub model: String,
    pub message: String,
    pub reply_preview: Option<String>,
}

pub struct GeminiState {
    settings: RwLock<GeminiSettings>,
    execution_mode: RwLock<ExecutionMode>,
}

impl GeminiState {
    pub fn new() -> Self {
        Self {
            settings: RwLock::new(GeminiSettings::default()),
            execution_mode: RwLock::new(ExecutionMode::Offline),
        }
    }

    pub fn hydrate(&self, settings: GeminiSettings, mode: ExecutionMode) {
        let effective_mode = if settings.api_key.trim().is_empty() {
            ExecutionMode::Offline
        } else {
            mode
        };
        *self.settings.write() = settings;
        *self.execution_mode.write() = effective_mode;
    }

    pub fn public_settings(&self) -> GeminiSettingsPublic {
        self.settings.read().to_public()
    }

    pub fn settings_snapshot(&self) -> GeminiSettings {
        self.settings.read().clone()
    }

    pub fn has_api_key(&self) -> bool {
        !self.settings.read().api_key.trim().is_empty()
    }

    pub fn execution_mode(&self) -> ExecutionMode {
        *self.execution_mode.read()
    }

    pub fn execution_mode_payload(&self) -> ExecutionModePayload {
        ExecutionModePayload {
            mode: self.execution_mode(),
            has_api_key: self.has_api_key(),
        }
    }

    pub fn apply_update(&self, update: GeminiSettingsUpdate) -> Result<GeminiSettings, String> {
        let mut current = self.settings.read().clone();

        if let Some(new_key) = update.api_key {
            let trimmed = new_key.trim();
            if !trimmed.is_empty() {
                current.api_key = validate_api_key(trimmed)?;
            }
        }

        let model = sanitize_model_id(&update.model)?;
        current.model = model;
        current.preset = update.preset;
        current.custom_prompt = update.custom_prompt.trim().to_string();
        current.auto_refine_dictation = update.auto_refine_dictation;

        *self.settings.write() = current.clone();
        Ok(current)
    }

    pub fn clear_api_key(&self) -> GeminiSettings {
        let mut current = self.settings.write();
        current.api_key.clear();
        *self.execution_mode.write() = ExecutionMode::Offline;
        current.clone()
    }

    pub fn set_execution_mode(&self, mode: ExecutionMode) -> Result<ExecutionModePayload, String> {
        if mode == ExecutionMode::Online && !self.has_api_key() {
            return Err(
                "GEMINI_KEY_REQUIRED: Add and save a Gemini API key before switching to Online mode."
                    .to_string(),
            );
        }
        *self.execution_mode.write() = mode;
        Ok(self.execution_mode_payload())
    }
}

impl Default for GeminiState {
    fn default() -> Self {
        Self::new()
    }
}


/// Store the Gemini API key in the operating system credential store.
pub fn save_gemini_api_key(secret: &str) -> Result<(), String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let entry = keyring::Entry::new("ir.gooyesh.desktop", "gemini-api-key")
            .map_err(|_| "Could not access the operating system credential store.".to_string())?;
        entry.set_password(secret)
            .map_err(|_| "Could not store the Gemini API key in the operating system credential store.".to_string())
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let _ = secret;
        Err("Secure Gemini key storage is unavailable on this platform.".to_string())
    }
}

/// Read the Gemini API key from the operating system credential store.
pub fn load_gemini_api_key() -> Result<Option<String>, String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let entry = keyring::Entry::new("ir.gooyesh.desktop", "gemini-api-key")
            .map_err(|_| "Could not access the operating system credential store.".to_string())?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("Could not read the Gemini API key from the operating system credential store.".to_string()),
        }
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        Err("Secure Gemini key storage is unavailable on this platform.".to_string())
    }
}

/// Remove the Gemini API key from the operating system credential store.
pub fn clear_stored_gemini_api_key() -> Result<(), String> {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let entry = keyring::Entry::new("ir.gooyesh.desktop", "gemini-api-key")
            .map_err(|_| "Could not access the operating system credential store.".to_string())?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("Could not remove the Gemini API key from the operating system credential store.".to_string()),
        }
    }
    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        Ok(())
    }
}

pub fn mask_api_key(key: &str) -> String {
    let k = key.trim();
    if k.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = k.chars().collect();
    if chars.len() <= 8 {
        return "••••••••".to_string();
    }
    let prefix: String = chars[..4].iter().collect();
    let suffix: String = chars[chars.len() - 4..].iter().collect();
    format!("{prefix}••••{suffix}")
}

pub fn validate_api_key(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("Gemini API key cannot be empty.".to_string());
    }
    if trimmed.chars().any(char::is_whitespace) {
        return Err("Gemini API key must not contain spaces or newlines.".to_string());
    }
    if trimmed.len() < 16 {
        return Err(
            "Gemini API key looks too short. Expected a valid Google AI Studio key.".to_string(),
        );
    }
    Ok(trimmed.to_string())
}

pub fn sanitize_model_id(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Ok(DEFAULT_GEMINI_MODEL.to_string());
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_'))
    {
        return Err("Invalid Gemini model identifier.".to_string());
    }
    Ok(trimmed.to_string())
}

pub fn test_gemini_api(api_key: &str, model: &str) -> GeminiTestResult {
    let clean_key = match validate_api_key(api_key) {
        Ok(k) => k,
        Err(e) => {
            return GeminiTestResult {
                ok: false,
                latency_ms: 0,
                model: model.to_string(),
                message: e,
                reply_preview: None,
            }
        }
    };
    let clean_model = match sanitize_model_id(model) {
        Ok(m) => m,
        Err(e) => {
            return GeminiTestResult {
                ok: false,
                latency_ms: 0,
                model: model.to_string(),
                message: e,
                reply_preview: None,
            }
        }
    };

    let started = Instant::now();
    if let Err(err) = verify_model_availability(&clean_key, &clean_model) {
        return GeminiTestResult {
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            model: clean_model,
            message: err,
            reply_preview: None,
        };
    }

    match call_gemini_generate(
        &clean_key,
        &clean_model,
        "Reply with exactly the word: OK",
        "ping",
        512,
    ) {
        Ok(reply) => GeminiTestResult {
            ok: true,
            latency_ms: started.elapsed().as_millis() as u64,
            model: clean_model,
            message: "Connected to Gemini API successfully.".to_string(),
            reply_preview: Some(reply),
        },
        Err(err) => GeminiTestResult {
            ok: false,
            latency_ms: started.elapsed().as_millis() as u64,
            model: clean_model,
            message: err,
            reply_preview: None,
        },
    }
}

pub fn enhance_text_with_gemini(
    api_key: &str,
    model: &str,
    instruction: &str,
    transcript: &str,
) -> Result<String, String> {
    if transcript.trim().is_empty() {
        return Ok(transcript.to_string());
    }
    let clean_key = validate_api_key(api_key)?;
    let clean_model = sanitize_model_id(model)?;
    call_gemini_generate(&clean_key, &clean_model, instruction, transcript, 2048)
}

/// Encode raw 16-kHz mono f32 PCM samples to a minimal valid WAV byte buffer.
pub fn pcm_f32_to_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let num_samples = samples.len() as u32;
    // Convert f32 → i16
    let pcm_i16: Vec<i16> = samples
        .iter()
        .map(|&s| (s.clamp(-1.0, 1.0) * 32767.0) as i16)
        .collect();
    let data_bytes = num_samples * 2; // 2 bytes per i16 sample
    let chunk_size = 36 + data_bytes;

    let mut buf = Vec::with_capacity(44 + data_bytes as usize);
    // RIFF header
    buf.extend_from_slice(b"RIFF");
    buf.extend_from_slice(&chunk_size.to_le_bytes());
    buf.extend_from_slice(b"WAVE");
    // fmt chunk
    buf.extend_from_slice(b"fmt ");
    buf.extend_from_slice(&16u32.to_le_bytes()); // chunk size
    buf.extend_from_slice(&1u16.to_le_bytes()); // PCM
    buf.extend_from_slice(&1u16.to_le_bytes()); // mono
    buf.extend_from_slice(&sample_rate.to_le_bytes());
    buf.extend_from_slice(&(sample_rate * 2).to_le_bytes()); // byte rate
    buf.extend_from_slice(&2u16.to_le_bytes()); // block align
    buf.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
                                                 // data chunk
    buf.extend_from_slice(b"data");
    buf.extend_from_slice(&data_bytes.to_le_bytes());
    for s in &pcm_i16 {
        buf.extend_from_slice(&s.to_le_bytes());
    }
    buf
}

/// Transcribe raw audio (f32 PCM at any sample rate, mono) using the Gemini multimodal API.
/// The audio is resampled to 16 kHz internally only if the mime type is audio/wav.
/// For arbitrary file bytes (e.g. mp3, m4a, ogg), pass them as-is with the correct mime_type.
pub fn transcribe_audio_pcm_with_gemini(
    api_key: &str,
    model: &str,
    pcm_samples: &[f32],
    sample_rate: u32,
    language_hint: &str,
) -> Result<String, String> {
    let clean_key = validate_api_key(api_key)?;
    let clean_model = sanitize_model_id(model)?;

    let wav_bytes = pcm_f32_to_wav(pcm_samples, sample_rate);
    call_gemini_audio_generate(
        &clean_key,
        &clean_model,
        &wav_bytes,
        "audio/wav",
        language_hint,
        60,
    )
}

/// Transcribe an audio file by its raw bytes and MIME type using Gemini multimodal API.
/// Suitable for mp3, wav, ogg, m4a, flac, aac, etc.
pub fn transcribe_audio_file_with_gemini(
    api_key: &str,
    model: &str,
    file_bytes: &[u8],
    mime_type: &str,
    language_hint: &str,
) -> Result<String, String> {
    if file_bytes.len() > 20 * 1024 * 1024 {
        return Err(
            "Audio file is too large for inline Gemini transcription (max 20 MB). \
             Please use the offline mode for long recordings."
                .to_string(),
        );
    }

    let clean_key = validate_api_key(api_key)?;
    let clean_model = sanitize_model_id(model)?;

    call_gemini_audio_generate(
        &clean_key,
        &clean_model,
        file_bytes,
        mime_type,
        language_hint,
        90,
    )
}

/// Builds a Gemini 3.x-compatible `generationConfig` object.
/// Omits low `temperature` overrides because Gemini 3 models require default temperature (1.0)
/// and instead use `thinkingConfig.thinkingLevel = "low"` for low-latency STT workloads.
pub fn build_generation_config(model: &str, max_output_tokens: u32) -> Value {
    if model.starts_with("gemini-3") {
        json!({
            "maxOutputTokens": max_output_tokens,
            "thinkingConfig": {
                "thinkingLevel": "low"
            }
        })
    } else {
        json!({
            "maxOutputTokens": max_output_tokens
        })
    }
}

fn call_gemini_audio_generate(
    api_key: &str,
    model: &str,
    audio_bytes: &[u8],
    mime_type: &str,
    language_hint: &str,
    read_timeout_secs: u64,
) -> Result<String, String> {
    let b64 = base64::engine::general_purpose::STANDARD.encode(audio_bytes);
    let lang_instruction = if language_hint.starts_with("fa") {
        "The audio is in Persian (Farsi). Transcribe every spoken word exactly as said, with correct Persian spelling and half-spaces (نیم‌فاصله / ZWNJ). Return ONLY the transcribed text, nothing else."
    } else if language_hint.starts_with("en") {
        "Transcribe this audio in English exactly as spoken. Return ONLY the transcribed text."
    } else {
        "The audio may be in Persian, English, or a mix of both. Transcribe every word exactly as spoken, with correct Persian spelling/half-spaces where Persian is used. Return ONLY the transcribed text, nothing else."
    };

    let payload = json!({
        "contents": [{
            "parts": [
                { "text": lang_instruction },
                {
                    "inline_data": {
                        "mime_type": mime_type,
                        "data": b64
                    }
                }
            ]
        }],
        "generationConfig": build_generation_config(model, 8192)
    });

    send_gemini_generate_request(api_key, model, &payload, read_timeout_secs)
}

fn call_gemini_generate(
    api_key: &str,
    model: &str,
    instruction: &str,
    user_text: &str,
    max_output_tokens: u32,
) -> Result<String, String> {
    let payload = json!({
        "systemInstruction": {
            "parts": [{ "text": instruction }]
        },
        "contents": [{
            "role": "user",
            "parts": [{ "text": user_text }]
        }],
        "generationConfig": build_generation_config(model, max_output_tokens)
    });

    send_gemini_generate_request(api_key, model, &payload, 25)
}

pub fn format_gemini_http_error(status: u16, model: &str, err_body: &str) -> String {
    let detail = serde_json::from_str::<Value>(err_body)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(str::to_string))
        .unwrap_or_else(|| format!("HTTP {status}"));

    match status {
        400 => format!("Invalid Gemini request or unsupported parameter (400): {detail}"),
        401 => format!("Invalid Gemini API key or authentication failed (401): {detail}"),
        403 => format!("Gemini API access denied or permission error (403): {detail}"),
        404 => format!(
            "Gemini model '{model}' was not found or is unavailable for this API key (404): {detail}"
        ),
        429 => format!("Gemini API quota or rate limit exceeded (429): {detail}"),
        500 | 502 | 503 | 504 => {
            format!("Temporary Gemini provider failure ({status}): {detail}")
        }
        _ => format!("Gemini API error ({status}): {detail}"),
    }
}

fn verify_model_availability(api_key: &str, model: &str) -> Result<(), String> {
    let url = format!("https://generativelanguage.googleapis.com/v1beta/models/{model}");
    let agent = build_https_agent(10, 15)?;
    let resp = agent.get(&url).set("x-goog-api-key", api_key).call();

    match resp {
        Ok(ok_resp) => {
            let body: Value = ok_resp
                .into_json()
                .map_err(|e| format!("Failed to parse Gemini model metadata JSON: {e}"))?;
            if let Some(methods) = body["supportedGenerationMethods"].as_array() {
                let supports_generate = methods
                    .iter()
                    .filter_map(|m| m.as_str())
                    .any(|m| m == "generateContent");
                if !supports_generate {
                    return Err(format!(
                        "Gemini model '{model}' does not support generateContent."
                    ));
                }
            }
            Ok(())
        }
        Err(ureq::Error::Status(status, err_resp)) => {
            let err_body = err_resp.into_string().unwrap_or_default();
            Err(format_gemini_http_error(status, model, &err_body))
        }
        Err(ureq::Error::Transport(tr)) => Err(format!(
            "Network unreachable or timed out while checking Gemini model '{model}': {tr}"
        )),
    }
}

fn send_gemini_generate_request(
    api_key: &str,
    model: &str,
    payload: &Value,
    read_timeout_secs: u64,
) -> Result<String, String> {
    let url =
        format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent");
    let agent = build_https_agent(10, read_timeout_secs)?;

    let resp = agent
        .post(&url)
        .set("Content-Type", "application/json")
        .set("x-goog-api-key", api_key)
        .send_json(payload.clone());

    match resp {
        Ok(ok_resp) => {
            let body: Value = ok_resp
                .into_json()
                .map_err(|e| format!("Failed to parse Gemini JSON response: {e}"))?;
            extract_gemini_text(&body)
        }
        Err(ureq::Error::Status(status, err_resp)) => {
            let err_body = err_resp.into_string().unwrap_or_default();
            Err(format_gemini_http_error(status, model, &err_body))
        }
        Err(ureq::Error::Transport(tr)) => Err(format!(
            "Network unreachable or timed out while contacting Gemini API: {tr}"
        )),
    }
}

pub fn extract_gemini_text(body: &Value) -> Result<String, String> {
    let text = body["candidates"][0]["content"]["parts"][0]["text"]
        .as_str()
        .map(str::trim)
        .filter(|s| !s.is_empty());

    if let Some(t) = text {
        return Ok(t.to_string());
    }

    if let Some(reason) = body["candidates"][0]["finishReason"].as_str() {
        return Err(format!(
            "Gemini returned empty content (finishReason: {reason})."
        ));
    }

    Err("Gemini returned an empty or unexpected response.".to_string())
}
