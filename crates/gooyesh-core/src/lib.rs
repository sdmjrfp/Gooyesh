//! Domain contracts shared by Gooyesh desktop and platform adapters.

pub mod database;

use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EngineKind {
    TinyAsr,
    Gemini,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AudioSource {
    PushToTalk,
    File,
}

impl EngineKind {
    pub const fn as_str(self) -> &'static str {
        match self { Self::TinyAsr => "tiny_asr", Self::Gemini => "gemini" }
    }
}

impl AudioSource {
    pub const fn as_str(self) -> &'static str {
        match self { Self::PushToTalk => "push_to_talk", Self::File => "file" }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineSelection {
    pub source: AudioSource,
    pub engine: EngineKind,
}

impl EngineSelection {
    /// Product defaults from the Gooyesh architecture: local PTT, Gemini files.
    pub const fn default_for(source: AudioSource) -> Self {
        Self {
            source,
            engine: match source {
                AudioSource::PushToTalk => EngineKind::TinyAsr,
                AudioSource::File => EngineKind::Gemini,
            },
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TranscriptSegment {
    pub start_seconds: f64,
    pub end_seconds: f64,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Transcript {
    pub text: String,
    pub segments: Vec<TranscriptSegment>,
    pub language: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelRuntimeConfig {
    pub idle_unload_seconds: u64,
    pub worker_threads: usize,
}

impl Default for ModelRuntimeConfig {
    fn default() -> Self {
        Self { idle_unload_seconds: 300, worker_threads: 4 }
    }
}

#[derive(Debug, Error)]
pub enum EngineError {
    #[error("engine is not configured")]
    NotConfigured,
    #[error("audio processing failed: {0}")]
    Processing(String),
}

/// Engine implementations live in platform or provider crates, not the UI.
pub trait SpeechEngine {
    fn kind(&self) -> EngineKind;
    fn transcribe(&self, audio: &[u8], mime_type: &str) -> Result<Transcript, EngineError>;
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum UpdateState {
    Current,
    Available { version: String },
    Downloading { version: String },
    ReadyToRestart { version: String },
    Failed { message: String },
}
