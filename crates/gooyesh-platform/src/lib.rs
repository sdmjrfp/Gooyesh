//! OS-facing interfaces. Platform-specific implementations are added by target crate.

use std::path::Path;
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("platform operation is unavailable: {0}")]
    Unavailable(&'static str),
    #[error("platform operation failed: {0}")]
    Failed(String),
}

pub trait AudioCapture {
    fn record_until_released(&self) -> Result<Vec<u8>, PlatformError>;
}

pub trait GlobalHotkey {
    fn register_push_to_talk(&self) -> Result<(), PlatformError>;
}

pub trait Clipboard {
    fn copy_text(&self, text: &str) -> Result<(), PlatformError>;
    fn paste_text(&self, text: &str) -> Result<(), PlatformError>;
}

pub trait CredentialStore {
    fn save_secret(&self, key: &str, value: &str) -> Result<(), PlatformError>;
    fn read_secret(&self, key: &str) -> Result<Option<String>, PlatformError>;
}

pub trait ModelStorage {
    fn model_path(&self, model_id: &str) -> Result<Box<dyn AsRef<Path>>, PlatformError>;
}
