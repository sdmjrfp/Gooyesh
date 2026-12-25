use crate::asr::AsrEngine;
use crate::commands::file_commands::{
    cancel_file_transcription_job, get_waveform_info, start_file_transcription_job,
    transcribe_file, FileTranscriptionManager, FileTranscriptionResult, FileWaveformInfo,
};
use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, State};

#[tauri::command]
pub fn get_audio_file_waveform(
    file_path: String,
    num_bars: Option<usize>,
) -> Result<FileWaveformInfo, String> {
    let path = PathBuf::from(file_path);
    let bars = num_bars.unwrap_or(72).clamp(20, 160);
    get_waveform_info(&path, bars)
}

#[tauri::command]
pub fn start_file_transcription(
    app: AppHandle,
    file_path: String,
    language_mode: Option<String>,
    beam_width: Option<usize>,
    file_manager: State<'_, Arc<FileTranscriptionManager>>,
    asr_engine: State<'_, Arc<AsrEngine>>,
) -> Result<String, String> {
    let path = PathBuf::from(file_path);
    let lang = language_mode.unwrap_or_else(|| "fa".to_string());
    let beam = beam_width.unwrap_or(4);

    let local_work = asr_engine.local_work_guard();
    let models = asr_engine.ensure_models_loaded()?;
    start_file_transcription_job(
        app,
        models,
        local_work,
        Arc::clone(&file_manager),
        asr_engine.custom_dictionary(),
        &path,
        &lang,
        beam,
    )
}

#[tauri::command]
pub fn cancel_file_transcription(
    file_manager: State<'_, Arc<FileTranscriptionManager>>,
) -> Result<(), String> {
    cancel_file_transcription_job(Arc::clone(&file_manager))
}

#[tauri::command]
pub fn transcribe_audio_file(
    file_path: String,
    language_mode: Option<String>,
    beam_width: Option<usize>,
    asr_engine: State<'_, Arc<AsrEngine>>,
) -> Result<FileTranscriptionResult, String> {
    let path = PathBuf::from(file_path);
    let lang = language_mode.unwrap_or_else(|| "fa".to_string());
    let beam = beam_width.unwrap_or(4);

    let _local_work = asr_engine.local_work_guard();
    let models = asr_engine.ensure_models_loaded()?;
    transcribe_file(models, &path, &lang, beam)
}
