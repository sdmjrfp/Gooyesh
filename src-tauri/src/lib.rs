pub mod asr;
pub mod audio;
pub mod commands;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod overlay;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod shortcuts;
pub mod storage;
pub mod system;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod tray;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub mod wake_word;

use std::sync::Arc;
#[allow(unused_imports)]
use tauri::{Emitter, Manager, RunEvent, WindowEvent};

use crate::asr::{AsrEngine, ModelManager};
use crate::audio::AudioCapture;
use crate::commands::*;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::shortcuts::manager::{QuickDictationSettings, ShortcutManager};
use crate::storage::{Database, HistoryRepository, SettingsRepository};
use crate::system::gemini::{
    load_gemini_api_key, save_gemini_api_key, ExecutionMode, GeminiSettings, GeminiState, EXECUTION_MODE_KEY, GEMINI_SETTINGS_KEY,
};
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::tray::manager::TrayManager;
#[cfg(not(any(target_os = "android", target_os = "ios")))]
use crate::wake_word::{VoiceActivationSettings, WakeWordService, VOICE_ACTIVATION_SETTINGS_KEY};

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    env_logger::init();
    log::info!("Starting Gooyesh backend initialization...");

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let shortcut_manager = Arc::new(ShortcutManager::new());

    let builder = tauri::Builder::default()
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init());

    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    let builder = {
        let shortcut_mgr_handler = Arc::clone(&shortcut_manager);
        builder.plugin(
            tauri_plugin_global_shortcut::Builder::new()
                .with_handler(move |app, _shortcut, event| {
                    shortcut_mgr_handler.handle_shortcut_event(app, event.state());
                })
                .build(),
        )
    };

    builder
        .setup({
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            let shortcut_manager = Arc::clone(&shortcut_manager);
            move |app| {
                let app_data_dir = app
                    .path()
                    .app_local_data_dir()
                    .map_err(|e| format!("Failed to get app local data dir: {e}"))?;

                std::fs::create_dir_all(&app_data_dir)
                    .map_err(|e| format!("Failed to create app data directory: {e}"))?;

                log::info!("Gooyesh app local data directory: {:?}", app_data_dir);

                // Initialize storage
                let database = Database::new(&app_data_dir)
                    .map_err(|e| format!("Database initialization failed: {e}"))?;
                let history_repo = Arc::new(HistoryRepository::new(database.conn()));
                let settings_repo = Arc::new(SettingsRepository::new(database.conn()));

                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                {
                    // Load persisted quick dictation settings if available
                    if let Ok(Some(saved_qd_str)) = settings_repo.get("quick_dictation_settings") {
                        if let Ok(mut saved_qd) = serde_json::from_str::<QuickDictationSettings>(&saved_qd_str) {
                            saved_qd.mode = crate::shortcuts::state_machine::PttMode::Toggle;
                            log::info!("Restored persisted Quick Dictation settings: {:?}", saved_qd);
                            let _ = shortcut_manager.update_settings(&app.handle(), saved_qd);
                        }
                    } else {
                        let default_settings = shortcut_manager.settings();
                        let _ = shortcut_manager.register_shortcut(
                            &app.handle(),
                            &default_settings.shortcut,
                            default_settings.enabled,
                        );
                    }
                }

                // Initialize ASR and Audio subsystems
                let model_manager = Arc::new(ModelManager::new(&app_data_dir));

                #[cfg(any(target_os = "android", target_os = "ios"))]
                {
                    model_manager.auto_unpack_embedded_models();
                }

                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                {
                    // Auto-unpack pre-packaged AI models from bundled resources if not yet in AppData
                    let mut model_search_dirs = Vec::new();
                    if let Ok(res_dir) = app.path().resource_dir() {
                        model_search_dirs.push(res_dir.join("models"));
                        model_search_dirs.push(res_dir.join("_up_").join("models"));
                        model_search_dirs.push(res_dir);
                    }
                    if let Ok(exe_path) = std::env::current_exe() {
                        if let Some(exe_dir) = exe_path.parent() {
                            model_search_dirs.push(exe_dir.join("models"));
                            model_search_dirs.push(exe_dir.join("resources").join("models"));
                            model_search_dirs.push(exe_dir.to_path_buf());
                        }
                    }
                    model_search_dirs.push(std::path::PathBuf::from("src-tauri/models"));
                    model_search_dirs.push(std::path::PathBuf::from("vendor/tinyasr/models"));
                    model_search_dirs.push(std::path::PathBuf::from("models"));

                    model_manager.auto_unpack_bundled_models(&model_search_dirs);
                }
                if let Ok(Some(saved_model)) = settings_repo.get("active_asr_model") {
                    model_manager.set_active_filename(&saved_model);
                }

                let asr_engine = Arc::new(AsrEngine::new(Arc::clone(&model_manager)));
                if let Ok(Some(raw_rec)) = settings_repo.get("recognition_settings") {
                    if let Ok(saved_rec) = serde_json::from_str::<crate::asr::RecognitionSettings>(&raw_rec) {
                        let _ = asr_engine.update_settings(saved_rec);
                    }
                }
                if let Ok(Some(raw_dict)) = settings_repo.get("custom_dictionary") {
                    asr_engine.update_custom_dictionary(crate::asr::parse_dictionary_json(&raw_dict));
                }
                if let Ok(Some(raw_vocal)) = settings_repo.get("vocal_mode_config") {
                    asr_engine.update_vocal_mode_config(crate::asr::VocalModeConfig::from_persisted_json(&raw_vocal));
                }
                let audio_capture = Arc::new(AudioCapture::new());
                let file_transcription_manager = Arc::new(crate::commands::file_commands::FileTranscriptionManager::default());
                let updater_state = Arc::new(crate::system::updater::UpdaterState::new(app_data_dir.clone()));
                let gemini_state = Arc::new(GeminiState::new());
                let (mut saved_gemini, gemini_migrated) = match settings_repo.get(GEMINI_SETTINGS_KEY) {
                    Ok(Some(raw)) => GeminiSettings::from_persisted_json_with_migration(&raw),
                    _ => (GeminiSettings::default(), false),
                };
                let legacy_key = saved_gemini.api_key.clone();
                // The legacy SQLite copy is only discarded once the OS credential store
                // has verifiably persisted the key; otherwise it is kept so it is not lost.
                let mut key_secured = false;
                match load_gemini_api_key() {
                    Ok(Some(secret)) => {
                        saved_gemini.api_key = secret;
                        key_secured = true;
                    }
                    Ok(None) if !legacy_key.trim().is_empty() => {
                        match save_gemini_api_key(&legacy_key) {
                            Ok(()) => {
                                key_secured = true;
                                log::info!("Migrated Gemini API key to the OS credential store.");
                            }
                            Err(_) => log::warn!("Could not migrate Gemini API key to the OS credential store; the legacy copy is kept until migration succeeds."),
                        }
                    }
                    Ok(None) => saved_gemini.api_key.clear(),
                    Err(_) => {
                        log::warn!("Could not read Gemini API key from the OS credential store.");
                        if legacy_key.trim().is_empty() {
                            saved_gemini.api_key.clear();
                        }
                    }
                }
                let saved_exec_mode = match settings_repo.get(EXECUTION_MODE_KEY) {
                    Ok(Some(raw)) => serde_json::from_str::<ExecutionMode>(&raw).unwrap_or_default(),
                    _ => ExecutionMode::Offline,
                };
                let legacy_key_present = !legacy_key.trim().is_empty();
                if gemini_migrated || (legacy_key_present && key_secured) {
                    let mut persisted_gemini = saved_gemini.clone();
                    persisted_gemini.api_key = if key_secured { String::new() } else { legacy_key.clone() };
                    if let Ok(serialized) = serde_json::to_string(&persisted_gemini) {
                        let _ = settings_repo.set(GEMINI_SETTINGS_KEY, &serialized);
                        if gemini_migrated {
                            log::info!("Migrated legacy Gemini model selection to '{}'.", saved_gemini.model);
                        }
                    }
                }
                gemini_state.hydrate(saved_gemini, saved_exec_mode);

                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                let wake_word_service = {
                    let ww = WakeWordService::new();
                    let saved_voice_activation = match settings_repo.get(VOICE_ACTIVATION_SETTINGS_KEY) {
                        Ok(Some(raw)) => VoiceActivationSettings::from_persisted_json(&raw),
                        _ => VoiceActivationSettings::default(),
                    };
                    ww.hydrate_settings(saved_voice_activation.clone());

                    let app_handle_status = app.handle().clone();
                    let app_handle_wake = app.handle().clone();
                    let shortcut_mgr_wake = Arc::clone(&shortcut_manager);
                    ww.configure_runtime(
                        Some(Arc::new(move |payload| {
                            let _ = app_handle_status.emit(
                                crate::wake_word::VOICE_ACTIVATION_STATUS_EVENT,
                                payload,
                            );
                        })),
                        Some(app_data_dir.clone()),
                        app.path().resource_dir().ok(),
                        Some(Arc::new(move || {
                            shortcut_mgr_wake.trigger_start_from_wake_word(&app_handle_wake);
                        })),
                    );

                    // Setup system tray
                    if let Err(e) = TrayManager::setup(&app.handle()) {
                        log::warn!("System tray setup warning: {e}");
                    }

                    app.manage(Arc::clone(&shortcut_manager));
                    app.manage(Arc::clone(&ww));

                    if saved_voice_activation.enabled {
                        let ww_boot = Arc::clone(&ww);
                        let asr_boot = Arc::clone(&asr_engine);
                        let sm_boot = Arc::clone(&shortcut_manager);
                        std::thread::spawn(move || {
                            if !crate::commands::voice_activation_commands::is_voice_activation_paused_for_recording(&asr_boot, &sm_boot) {
                                if let Err(e) = ww_boot.start_listening() {
                                    log::warn!("Voice Activation startup warning: {e}");
                                }
                            }
                        });
                    }
                    ww
                };
                #[cfg(not(any(target_os = "android", target_os = "ios")))]
                let _ = wake_word_service;

                // Register shared state with Tauri
                app.manage(model_manager);
                app.manage(Arc::clone(&asr_engine));
                app.manage(audio_capture);
                app.manage(file_transcription_manager);
                app.manage(history_repo.clone());
                app.manage(settings_repo.clone());
                app.manage(Arc::clone(&updater_state));
                app.manage(Arc::clone(&gemini_state));

                // Pre-load ASR models in RAM in background for zero-latency dictation
                let asr_engine_preload = Arc::clone(&asr_engine);
                std::thread::spawn(move || {
                    if let Err(e) = asr_engine_preload.ensure_models_loaded() {
                        log::warn!("Background ASR model pre-load: {e}");
                    } else {
                        log::info!("ASR models successfully pre-loaded into RAM for zero-latency dictation.");
                    }
                });

                // Silent background GitHub Releases update check (only downloads if online & newer version exists)
                let app_handle_upd = app.handle().clone();
                let updater_clone = Arc::clone(&updater_state);
                let settings_clone = settings_repo.clone();
                std::thread::spawn(move || {
                    std::thread::sleep(std::time::Duration::from_secs(5));
                    let enabled = match settings_clone.get("auto_check_updates") {
                        Ok(Some(v)) => v != "false",
                        _ => true,
                    };
                    if enabled {
                        let _ = crate::system::updater::check_and_download_update(
                            &app_handle_upd,
                            &updater_clone,
                            true,
                        );
                    }
                });

                log::info!("Gooyesh backend services successfully registered.");
                Ok(())
            }
        })
        .on_window_event(|window, event| {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            if let WindowEvent::CloseRequested { api, .. } = event {
                // If the main studio window is closed, hide it to keep global push-to-talk alive
                if window.label() == "main" {
                    log::info!("Main studio window close intercepted: hiding window instead of exiting.");
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let _ = (window, event);
        })
        .invoke_handler(tauri::generate_handler![
            get_app_status,
            list_input_devices,
            select_input_device,
            get_audio_device_config,
            load_asr_models,
            unload_asr_models,
            get_model_status,
            import_model_files,
            list_installed_models,
            set_active_model,
            delete_installed_model,
            fetch_remote_models,
            download_and_install_model,
            cancel_model_download,
            start_recording,
            stop_recording,
            cancel_recording,
            get_recognition_settings,
            update_recognition_settings,
            transcribe_audio_file,
            get_audio_file_waveform,
            start_file_transcription,
            cancel_file_transcription,
            get_history,
            save_transcript,
            delete_history_item,
            clear_history,
            get_quick_dictation_settings,
            update_quick_dictation_settings,
            get_voice_activation_settings,
            update_voice_activation_settings,
            get_voice_activation_status,
            trigger_quick_dictation_paste,
            dismiss_quick_dictation,
            open_in_studio,
            get_quick_dictation_state,
            start_quick_dictation_session,
            stop_quick_dictation_session,
            cancel_quick_dictation_session,
            get_app_setting,
            set_app_setting,
            get_autostart_enabled,
            set_autostart_enabled,
            get_auto_update_enabled,
            set_auto_update_enabled,
            check_for_updates,
            get_pending_update,
            install_and_restart_update,
            get_gemini_settings,
            save_gemini_settings,
            delete_gemini_api_key,
            test_gemini_connection,
            get_execution_mode,
            set_execution_mode,
            enhance_transcript_with_gemini,
            transcribe_pcm_with_gemini,
            start_file_transcription_online,
        ])
        .build(tauri::generate_context!())
        .expect("error while building Gooyesh application")
        .run(|app_handle, event| {
            #[cfg(not(any(target_os = "android", target_os = "ios")))]
            if let RunEvent::Exit = event {
                if let Some(wake_word) = app_handle.try_state::<Arc<WakeWordService>>() {
                    wake_word.shutdown();
                }
            }
            #[cfg(any(target_os = "android", target_os = "ios"))]
            let _ = (app_handle, event);
        });
}
