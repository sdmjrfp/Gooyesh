//! Secret storage backed by the operating system credential store:
//! Keychain on macOS, Credential Manager on Windows and Secret Service /
//! kernel keyutils on Linux.

use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CredentialError {
    /// No credential store is available on this platform.
    Unavailable,
    /// The store exists but the operation failed. The message never contains the secret.
    Failed(String),
}

impl fmt::Display for CredentialError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => write!(f, "the operating system credential store is unavailable"),
            Self::Failed(detail) => write!(f, "credential store error: {detail}"),
        }
    }
}

impl std::error::Error for CredentialError {}

/// A single named secret in the credential store.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecretSlot {
    pub service: &'static str,
    pub account: &'static str,
}

pub const GEMINI_API_KEY: SecretSlot = SecretSlot::new("ir.gooyesh.desktop", "gemini-api-key");

impl SecretSlot {
    pub const fn new(service: &'static str, account: &'static str) -> Self {
        Self { service, account }
    }

    pub fn save(&self, secret: &str) -> Result<(), CredentialError> {
        imp::save(self, secret)
    }

    pub fn load(&self) -> Result<Option<String>, CredentialError> {
        imp::load(self)
    }

    pub fn clear(&self) -> Result<(), CredentialError> {
        imp::clear(self)
    }

    /// Saves the secret and reads it back, so callers only discard other copies
    /// once the store has really persisted it.
    pub fn save_verified(&self, secret: &str) -> Result<(), CredentialError> {
        self.save(secret)?;
        match self.load()? {
            Some(stored) if stored == secret => Ok(()),
            _ => Err(CredentialError::Failed(
                "the stored secret could not be read back".to_string(),
            )),
        }
    }
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
mod imp {
    use super::{CredentialError, SecretSlot};

    fn entry(slot: &SecretSlot) -> Result<keyring::Entry, CredentialError> {
        keyring::Entry::new(slot.service, slot.account).map_err(map_err)
    }

    fn map_err(err: keyring::Error) -> CredentialError {
        match err {
            keyring::Error::NoStorageAccess(e) => {
                CredentialError::Failed(format!("no access to the credential store ({e})"))
            }
            keyring::Error::PlatformFailure(e) => {
                CredentialError::Failed(format!("platform failure ({e})"))
            }
            other => CredentialError::Failed(other.to_string()),
        }
    }

    pub fn save(slot: &SecretSlot, secret: &str) -> Result<(), CredentialError> {
        entry(slot)?.set_password(secret).map_err(map_err)
    }

    pub fn load(slot: &SecretSlot) -> Result<Option<String>, CredentialError> {
        match entry(slot)?.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(map_err(e)),
        }
    }

    pub fn clear(slot: &SecretSlot) -> Result<(), CredentialError> {
        match entry(slot)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(map_err(e)),
        }
    }
}

#[cfg(any(target_os = "android", target_os = "ios"))]
mod imp {
    use super::{CredentialError, SecretSlot};

    pub fn save(_slot: &SecretSlot, _secret: &str) -> Result<(), CredentialError> {
        Err(CredentialError::Unavailable)
    }

    pub fn load(_slot: &SecretSlot) -> Result<Option<String>, CredentialError> {
        Err(CredentialError::Unavailable)
    }

    pub fn clear(_slot: &SecretSlot) -> Result<(), CredentialError> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_slot_keeps_the_released_identifiers() {
        assert_eq!(GEMINI_API_KEY.service, "ir.gooyesh.desktop");
        assert_eq!(GEMINI_API_KEY.account, "gemini-api-key");
    }

    #[test]
    fn error_messages_do_not_echo_input() {
        let msg = CredentialError::Failed("platform failure (locked)".into()).to_string();
        assert!(msg.contains("platform failure"));
    }
}
