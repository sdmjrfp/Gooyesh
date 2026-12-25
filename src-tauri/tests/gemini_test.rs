use serde_json::json;
use gooyesh_lib::system::gemini::{
    build_generation_config, extract_gemini_text, format_gemini_http_error, mask_api_key,
    migrate_legacy_model_id, pcm_f32_to_wav, sanitize_model_id, transcribe_audio_file_with_gemini,
    validate_api_key, ExecutionMode, GeminiPromptPreset, GeminiSettings, GeminiSettingsUpdate,
    GeminiState, ADVANCED_GEMINI_MODEL, DEFAULT_GEMINI_MODEL,
};

#[test]
fn gemini_state_defaults_to_offline_without_key() {
    let state = GeminiState::new();
    assert_eq!(state.execution_mode(), ExecutionMode::Offline);
    assert!(!state.has_api_key());

    let pub_settings = state.public_settings();
    assert!(!pub_settings.has_api_key);
    assert!(pub_settings.masked_api_key.is_empty());
    assert_eq!(pub_settings.model, DEFAULT_GEMINI_MODEL);
    assert_eq!(pub_settings.preset, GeminiPromptPreset::Grammar);
    assert!(pub_settings.auto_refine_dictation);
}

#[test]
fn switching_to_online_requires_api_key_and_reverts_when_deleted() {
    let state = GeminiState::new();

    let err = state
        .set_execution_mode(ExecutionMode::Online)
        .expect_err("Online mode must fail without a saved API key");
    assert!(
        err.contains("GEMINI_KEY_REQUIRED"),
        "Unexpected error message: {err}"
    );
    assert_eq!(state.execution_mode(), ExecutionMode::Offline);

    state
        .apply_update(GeminiSettingsUpdate {
            api_key: Some("AIzaSyTestKeyExample1234567890".to_string()),
            model: DEFAULT_GEMINI_MODEL.to_string(),
            preset: GeminiPromptPreset::Formal,
            custom_prompt: String::new(),
            auto_refine_dictation: true,
        })
        .expect("Valid key should save cleanly");

    let payload = state
        .set_execution_mode(ExecutionMode::Online)
        .expect("Online mode should succeed after key is saved");
    assert_eq!(payload.mode, ExecutionMode::Online);
    assert!(payload.has_api_key);

    // Clearing the API key must force execution mode back to Offline.
    let cleared = state.clear_api_key();
    assert!(cleared.api_key.is_empty());
    assert!(!state.has_api_key());
    assert_eq!(state.execution_mode(), ExecutionMode::Offline);
}

#[test]
fn apply_update_preserves_existing_key_when_omitted_and_masks_public_output() {
    let state = GeminiState::new();
    let sample_key = "AIzaSyAbCdEfGhIjKlMnOpQrStUvWxYz9876";

    state
        .apply_update(GeminiSettingsUpdate {
            api_key: Some(sample_key.to_string()),
            model: ADVANCED_GEMINI_MODEL.to_string(),
            preset: GeminiPromptPreset::Grammar,
            custom_prompt: "  custom instructions  ".to_string(),
            auto_refine_dictation: false,
        })
        .expect("Initial save should succeed");

    // Updating model/preset with None preserves existing secret key.
    let updated = state
        .apply_update(GeminiSettingsUpdate {
            api_key: None,
            model: DEFAULT_GEMINI_MODEL.to_string(),
            preset: GeminiPromptPreset::Custom,
            custom_prompt: "Fix only punctuation".to_string(),
            auto_refine_dictation: true,
        })
        .expect("Update without api_key should preserve existing key");

    assert_eq!(updated.api_key, sample_key);
    assert_eq!(updated.model, DEFAULT_GEMINI_MODEL);
    assert_eq!(updated.preset, GeminiPromptPreset::Custom);
    assert!(updated.auto_refine_dictation);

    let pub_settings = state.public_settings();
    assert!(pub_settings.has_api_key);
    assert_eq!(pub_settings.masked_api_key, "AIza••••9876");
    assert!(!pub_settings.masked_api_key.contains("AbCdEfGh"));
}

#[test]
fn key_masking_and_validation_rejects_invalid_inputs() {
    assert_eq!(mask_api_key(""), "");
    assert_eq!(mask_api_key("short"), "••••••••");
    assert_eq!(mask_api_key("AIza1234567890wxyz"), "AIza••••wxyz");

    assert!(validate_api_key("").is_err());
    assert!(validate_api_key("tiny").is_err());
    assert!(validate_api_key("AIzaSyInvalid key with spaces 12345").is_err());
    assert!(validate_api_key("  AIzaSyValidKeyWithoutSpaces1234  ").is_ok());

    assert_eq!(sanitize_model_id("").unwrap(), DEFAULT_GEMINI_MODEL);
    assert_eq!(
        sanitize_model_id("  gemini-3.8-flash  ").unwrap(),
        "gemini-3.8-flash"
    );
    assert_eq!(
        sanitize_model_id("gemini-3.1-pro-preview").unwrap(),
        "gemini-3.1-pro-preview"
    );
    assert!(sanitize_model_id("gemini/bad?model").is_err());
}

#[test]
fn hydrate_never_enters_online_mode_if_persisted_key_is_empty() {
    let state = GeminiState::new();
    let settings = GeminiSettings::from_persisted_json(
        r#"{"apiKey":"","model":"","preset":"summarize","customPrompt":"","autoRefineDictation":false}"#,
    );
    assert_eq!(settings.model, DEFAULT_GEMINI_MODEL);
    assert_eq!(settings.preset, GeminiPromptPreset::Summarize);

    state.hydrate(settings, ExecutionMode::Online);
    assert_eq!(state.execution_mode(), ExecutionMode::Offline);
}

#[test]
fn prompt_presets_and_response_extractor_behave_as_expected() {
    for preset in [
        GeminiPromptPreset::Grammar,
        GeminiPromptPreset::Formal,
        GeminiPromptPreset::Summarize,
        GeminiPromptPreset::TranslateFaEn,
    ] {
        assert!(!preset.instruction("").is_empty());
    }
    assert_eq!(
        GeminiPromptPreset::Custom.instruction("Make this concise."),
        "Make this concise."
    );
    assert_eq!(
        GeminiPromptPreset::Custom.instruction("   "),
        GeminiPromptPreset::Grammar.instruction("")
    );

    let ok_payload = json!({
        "candidates": [{
            "content": {
                "parts": [{ "text": "  سلام دنیا، متن اصلاح شد.  " }]
            },
            "finishReason": "STOP"
        }]
    });
    assert_eq!(
        extract_gemini_text(&ok_payload).unwrap(),
        "سلام دنیا، متن اصلاح شد."
    );

    let blocked_payload = json!({
        "candidates": [{
            "finishReason": "SAFETY"
        }]
    });
    let err = extract_gemini_text(&blocked_payload).unwrap_err();
    assert!(err.contains("SAFETY"));

    assert!(extract_gemini_text(&json!({})).is_err());
}

#[test]
fn pcm_f32_to_wav_produces_valid_16k_mono_header_and_size() {
    let samples = vec![0.0_f32, 0.5, -0.5, 1.0, -1.0];
    let wav = pcm_f32_to_wav(&samples, 16_000);
    assert_eq!(wav.len(), 44 + samples.len() * 2);
    assert_eq!(&wav[0..4], b"RIFF");
    assert_eq!(&wav[8..12], b"WAVE");
    assert_eq!(&wav[12..16], b"fmt ");
    assert_eq!(&wav[36..40], b"data");
    let sr = u32::from_le_bytes([wav[24], wav[25], wav[26], wav[27]]);
    assert_eq!(sr, 16_000);
}

#[test]
fn online_file_transcription_rejects_oversized_files_before_network() {
    let oversized = vec![0_u8; 20 * 1024 * 1024 + 1];
    let err = transcribe_audio_file_with_gemini(
        "AIzaSyTestKeyExample1234567890",
        DEFAULT_GEMINI_MODEL,
        &oversized,
        "audio/wav",
        "fa",
    )
    .expect_err("Files > 20MB should be rejected locally");
    assert!(err.contains("20 MB"));
}

#[test]
fn legacy_gemini_models_migrate_without_losing_api_key_or_preferences() {
    assert_eq!(DEFAULT_GEMINI_MODEL, "gemini-3.8-flash");
    assert_eq!(ADVANCED_GEMINI_MODEL, "gemini-3.1-pro-preview");

    for retired in [
        "gemini-2.5-flash",
        "gemini-2.5-flash-lite",
        "gemini-2.5-pro",
        "gemini-2.0-flash",
    ] {
        let raw = json!({
            "apiKey": "AIzaSyPersistedSecretKey99999999",
            "model": retired,
            "preset": "translate_fa_en",
            "customPrompt": "Keep technical terms intact",
            "autoRefineDictation": false
        })
        .to_string();

        let (migrated, changed) = GeminiSettings::from_persisted_json_with_migration(&raw);
        assert!(changed, "Expected {retired} to be marked as migrated");
        assert_eq!(migrated.model, "gemini-3.8-flash");
        assert_eq!(migrated.api_key, "AIzaSyPersistedSecretKey99999999");
        assert_eq!(migrated.preset, GeminiPromptPreset::TranslateFaEn);
        assert_eq!(migrated.custom_prompt, "Keep technical terms intact");
        assert!(!migrated.auto_refine_dictation);
    }

    // Advanced preview model and unknown custom models must NOT be overwritten.
    assert_eq!(
        migrate_legacy_model_id("gemini-3.1-pro-preview"),
        ("gemini-3.1-pro-preview".to_string(), false)
    );
    assert_eq!(
        migrate_legacy_model_id("my-custom-gemini-endpoint"),
        ("my-custom-gemini-endpoint".to_string(), false)
    );
}

#[test]
fn gemini_3_generation_config_and_http_error_diagnostics() {
    let cfg_flash = build_generation_config("gemini-3.8-flash", 2048);
    assert!(cfg_flash.get("temperature").is_none());
    assert_eq!(cfg_flash["maxOutputTokens"], 2048);
    assert_eq!(cfg_flash["thinkingConfig"]["thinkingLevel"], "low");

    let cfg_pro = build_generation_config("gemini-3.1-pro-preview", 8192);
    assert!(cfg_pro.get("temperature").is_none());
    assert_eq!(cfg_pro["thinkingConfig"]["thinkingLevel"], "low");

    let err_404 = format_gemini_http_error(
        404,
        "gemini-3.1-pro-preview",
        r#"{"error":{"message":"models/gemini-3.1-pro-preview is not found"}}"#,
    );
    assert!(err_404.contains("gemini-3.1-pro-preview"));
    assert!(err_404.contains("404"));
    assert!(!err_404.to_lowercase().contains("invalid api key"));

    let err_401 = format_gemini_http_error(401, "gemini-3.8-flash", "{}");
    assert!(err_401.contains("401"));

    let err_429 = format_gemini_http_error(429, "gemini-3.8-flash", "{}");
    assert!(err_429.contains("429"));
}
