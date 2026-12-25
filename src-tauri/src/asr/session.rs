use crossbeam_channel::{Receiver, Sender};
use parking_lot::RwLock;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use tauri::{AppHandle, Emitter};

use crate::asr::dictionary::apply_custom_dictionary;
use crate::asr::events::{
    CommitEventPayload, EouEventPayload, LanguageEventPayload, PartialEventPayload,
    StatusEventPayload, WordItem,
};

pub enum SessionCommand {
    Audio(Vec<f32>),
    Finish,
    Cancel,
}

pub struct ActiveSession {
    pub session_id: String,
    pub origin: crate::asr::SessionOrigin,
    pub command_sender: Sender<SessionCommand>,
    pub worker_handle: Option<JoinHandle<()>>,
    pub is_online: bool,
}

pub fn spawn_session_worker(
    app: AppHandle,
    session_id: String,
    models: Arc<tinyasr::Models>,
    language_mode: String,
    beam_width: usize,
    custom_dictionary: Arc<RwLock<Vec<String>>>,
    command_receiver: Receiver<SessionCommand>,
) -> JoinHandle<()> {
    thread::Builder::new()
        .name(format!("gooyesh-asr-{session_id}"))
        .spawn(move || {
            log::info!("[ASR Worker {session_id}] Started recognition session with langs: {language_mode}, beam: {beam_width}");

            let available_langs = models.langs();
            let requested: Vec<&str> = match language_mode.as_str() {
                "fa" => vec!["fa"],
                "en" => vec!["en"],
                _ => vec!["fa", "en"],
            };
            let matched: Vec<&str> = requested
                .into_iter()
                .filter(|lang| available_langs.contains(lang))
                .collect();
            let langs_vec: Vec<&str> = if matched.is_empty() {
                available_langs
            } else {
                matched
            };
            let start_lang = langs_vec.first().copied().unwrap_or("fa").to_string();

            let options = tinyasr::Options {
                start_lang,
                beam: beam_width.max(1),
                ..Default::default()
            };

            let mut session = tinyasr::Session::new(&*models, &langs_vec, options);

            let _ = app.emit("asr://status", StatusEventPayload {
                session_id: Some(session_id.clone()),
                status: "recording".to_string(),
                message: None,
            });

            let mut is_cancelled = false;
            let mut last_committed_end: f32 = -1.0;

            while let Ok(cmd) = command_receiver.recv() {
                match cmd {
                    SessionCommand::Audio(pcm_chunk) => {
                        if is_cancelled {
                            continue;
                        }
                        if pcm_chunk.is_empty() {
                            continue;
                        }
                        let events = session.push(&pcm_chunk);
                        let dict_snapshot = custom_dictionary.read().clone();
                        dispatch_events(&app, &session_id, events, &dict_snapshot, &mut last_committed_end);
                    }
                    SessionCommand::Finish => {
                        log::info!("[ASR Worker {session_id}] Finish command received, finalizing remaining audio");
                        let _ = app.emit("asr://status", StatusEventPayload {
                            session_id: Some(session_id.clone()),
                            status: "processing".to_string(),
                            message: Some("Finalizing transcript...".to_string()),
                        });

                        let events = session.finish();
                        let dict_snapshot = custom_dictionary.read().clone();
                        dispatch_events(&app, &session_id, events, &dict_snapshot, &mut last_committed_end);
                        break;
                    }
                    SessionCommand::Cancel => {
                        log::info!("[ASR Worker {session_id}] Session cancelled by user");
                        is_cancelled = true;
                        break;
                    }
                }
            }

            let _ = app.emit("asr://status", StatusEventPayload {
                session_id: Some(session_id.clone()),
                status: if is_cancelled { "cancelled".to_string() } else { "idle".to_string() },
                message: None,
            });

            log::info!("[ASR Worker {session_id}] Worker thread finished cleanly.");
        })
        .expect("Failed to spawn ASR worker thread")
}

fn dispatch_events(
    app: &AppHandle,
    session_id: &str,
    events: Vec<tinyasr::Event>,
    dictionary: &[String],
    last_committed_end: &mut f32,
) {
    for event in events {
        match event {
            tinyasr::Event::Partial { open, tail } => {
                let valid_open: Vec<WordItem> = open
                    .into_iter()
                    .map(WordItem::from)
                    .filter(|w| *last_committed_end < 0.0 || w.start >= *last_committed_end - 0.05)
                    .collect();
                let valid_tail: Vec<WordItem> = tail
                    .into_iter()
                    .map(WordItem::from)
                    .filter(|w| *last_committed_end < 0.0 || w.start >= *last_committed_end - 0.05)
                    .collect();

                let _ = app.emit(
                    "asr://partial",
                    PartialEventPayload {
                        session_id: session_id.to_string(),
                        open: valid_open,
                        tail: valid_tail,
                    },
                );
            }
            tinyasr::Event::Commit(words) => {
                let raw_valid: Vec<WordItem> = words
                    .into_iter()
                    .map(WordItem::from)
                    .filter(|w| *last_committed_end < 0.0 || w.start >= *last_committed_end - 0.05)
                    .collect();
                let valid_words = apply_custom_dictionary(raw_valid, dictionary);

                if !valid_words.is_empty() {
                    if let Some(last) = valid_words.last() {
                        *last_committed_end = last.end;
                    }
                    log::info!(
                        "[ASR Worker {session_id}] Emitting Commit: {} words (end: {:.2}s)",
                        valid_words.len(),
                        *last_committed_end,
                    );
                    let _ = app.emit(
                        "asr://commit",
                        CommitEventPayload {
                            session_id: session_id.to_string(),
                            words: valid_words,
                        },
                    );
                }
            }
            tinyasr::Event::Language(lang) => {
                let _ = app.emit(
                    "asr://language",
                    LanguageEventPayload {
                        session_id: session_id.to_string(),
                        lang,
                    },
                );
            }
            tinyasr::Event::Eou { at, p } => {
                let _ = app.emit(
                    "asr://eou",
                    EouEventPayload {
                        session_id: session_id.to_string(),
                        at,
                        p,
                    },
                );
            }
        }
    }
}

/// Spawns a lightweight audio-buffering worker for Online (Gemini) speech-to-text sessions.
/// Leaves the offline TinyASR pipeline untouched.
pub fn spawn_online_session_worker(
    app: AppHandle,
    session_id: String,
    origin: crate::asr::SessionOrigin,
    api_key: String,
    model: String,
    language_mode: String,
    custom_dictionary: Arc<RwLock<Vec<String>>>,
    command_receiver: Receiver<SessionCommand>,
) -> JoinHandle<()> {
    const MAX_ONLINE_SAMPLES: usize = 16_000 * 300; // 5 minutes at 16 kHz mono

    thread::Builder::new()
        .name(format!("gooyesh-online-asr-{session_id}"))
        .spawn(move || {
            log::info!(
                "[Online ASR Worker {session_id}] Started Gemini session (model: {model}, lang: {language_mode})"
            );

            let _ = app.emit(
                "asr://status",
                StatusEventPayload {
                    session_id: Some(session_id.clone()),
                    status: "recording".to_string(),
                    message: None,
                },
            );

            let mut pcm_buffer: Vec<f32> = Vec::with_capacity(16_000 * 15);
            let mut is_cancelled = false;

            while let Ok(cmd) = command_receiver.recv() {
                match cmd {
                    SessionCommand::Audio(chunk) => {
                        if pcm_buffer.len() < MAX_ONLINE_SAMPLES {
                            let remaining = MAX_ONLINE_SAMPLES - pcm_buffer.len();
                            let take = chunk.len().min(remaining);
                            pcm_buffer.extend_from_slice(&chunk[..take]);
                        }
                    }
                    SessionCommand::Finish => {
                        break;
                    }
                    SessionCommand::Cancel => {
                        is_cancelled = true;
                        break;
                    }
                }
            }

            if is_cancelled {
                log::info!("[Online ASR Worker {session_id}] Cancelled.");
                let _ = app.emit(
                    "asr://status",
                    StatusEventPayload {
                        session_id: Some(session_id),
                        status: "idle".to_string(),
                        message: None,
                    },
                );
                return;
            }

            // Skip network request for accidental sub-200ms taps
            if pcm_buffer.len() < 3_200 {
                log::info!("[Online ASR Worker {session_id}] Audio too short (<0.2s); skipping Gemini call.");
                let _ = app.emit(
                    "asr://status",
                    StatusEventPayload {
                        session_id: Some(session_id),
                        status: "idle".to_string(),
                        message: None,
                    },
                );
                if origin == crate::asr::SessionOrigin::QuickDictation {
                    let _ = app.emit("quick-dictation://finalized", ());
                }
                return;
            }

            let _ = app.emit(
                "asr://status",
                StatusEventPayload {
                    session_id: Some(session_id.clone()),
                    status: "processing".to_string(),
                    message: Some("transcribing_online".to_string()),
                },
            );

            let duration_secs = pcm_buffer.len() as f32 / 16_000.0;
            match crate::system::gemini::transcribe_audio_pcm_with_gemini(
                &api_key,
                &model,
                &pcm_buffer,
                16_000,
                &language_mode,
            ) {
                Ok(text) => {
                    let dict = custom_dictionary.read().clone();
                    let raw_words: Vec<WordItem> = text
                        .split_whitespace()
                        .map(|w| WordItem {
                            text: w.to_string(),
                            start: 0.0,
                            end: duration_secs,
                            join: false,
                        })
                        .collect();
                    let words = apply_custom_dictionary(raw_words, &dict);

                    if !words.is_empty() {
                        let _ = app.emit(
                            "asr://commit",
                            CommitEventPayload {
                                session_id: session_id.clone(),
                                words,
                            },
                        );
                    }

                    let _ = app.emit(
                        "asr://status",
                        StatusEventPayload {
                            session_id: Some(session_id),
                            status: "idle".to_string(),
                            message: None,
                        },
                    );
                    if origin == crate::asr::SessionOrigin::QuickDictation {
                        let _ = app.emit("quick-dictation://finalized", ());
                    }
                }
                Err(err) => {
                    log::error!("[Online ASR Worker {session_id}] Gemini transcription failed: {err}");
                    let _ = app.emit(
                        "asr://status",
                        StatusEventPayload {
                            session_id: Some(session_id),
                            status: "error".to_string(),
                            message: Some(err.clone()),
                        },
                    );
                    if origin == crate::asr::SessionOrigin::QuickDictation {
                        let _ = app.emit("quick-dictation://error", err);
                    }
                }
            }
        })
        .expect("Failed to spawn Online ASR worker thread")
}
