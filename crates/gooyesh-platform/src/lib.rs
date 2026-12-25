//! OS-facing interfaces and native credential storage.

use std::{path::PathBuf, sync::Arc};
use thiserror::Error;

#[derive(Debug, Error)]
pub enum PlatformError {
    #[error("platform operation is unavailable: {0}")]
    Unavailable(&'static str),
    #[error("platform operation failed")]
    Failed,
}

pub trait AudioCapture: Send + Sync {
    fn record_until_released(&self) -> Result<Vec<u8>, PlatformError>;
}

pub trait GlobalHotkey: Send + Sync {
    fn register_push_to_talk(&self) -> Result<(), PlatformError>;
}

pub trait Clipboard: Send + Sync {
    fn copy_text(&self, text: &str) -> Result<(), PlatformError>;
    fn paste_text(&self, text: &str) -> Result<(), PlatformError>;
}

pub trait CredentialStore: Send + Sync {
    fn save_secret(&self, key: &str, value: &str) -> Result<(), PlatformError>;
    fn read_secret(&self, key: &str) -> Result<Option<String>, PlatformError>;
    fn delete_secret(&self, key: &str) -> Result<(), PlatformError>;
}

pub trait ModelStorage: Send + Sync {
    fn model_path(&self, model_id: &str) -> Result<PathBuf, PlatformError>;
}

#[derive(Debug, Clone)]
pub struct NativeCredentialStore {
    service: Arc<str>,
}

impl NativeCredentialStore {
    pub fn new() -> Self {
        Self {
            service: Arc::from("ir.gooyesh.desktop"),
        }
    }

    fn entry(&self, key: &str) -> Result<keyring::v1::Entry, PlatformError> {
        if key.is_empty() || key.len() > 128 {
            return Err(PlatformError::Unavailable("invalid credential key"));
        }
        keyring::v1::Entry::new(self.service.as_ref(), key).map_err(|_| PlatformError::Failed)
    }
}

impl CredentialStore for NativeCredentialStore {
    fn save_secret(&self, key: &str, value: &str) -> Result<(), PlatformError> {
        self.entry(key)?
            .set_password(value)
            .map_err(|_| PlatformError::Failed)
    }

    fn read_secret(&self, key: &str) -> Result<Option<String>, PlatformError> {
        match self.entry(key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::v1::Error::NoEntry) => Ok(None),
            Err(_) => Err(PlatformError::Failed),
        }
    }

    fn delete_secret(&self, key: &str) -> Result<(), PlatformError> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::v1::Error::NoEntry) => Ok(()),
            Err(_) => Err(PlatformError::Failed),
        }
    }
}

impl Default for NativeCredentialStore {
    fn default() -> Self {
        Self::new()
    }
}
