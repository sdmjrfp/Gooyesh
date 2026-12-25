//! Gooyesh core.
//!
//! Business logic that must not depend on Tauri or on a specific operating
//! system: engine lifecycle, cloud transcription jobs, chunking, resume state,
//! output formats and model distribution.

pub mod idle;
