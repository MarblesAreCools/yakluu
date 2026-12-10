//! Identity storage: the node's secret key, kept in the OS keychain.

use std::sync::{Arc, Mutex};

use keyring_core::{CredentialStore, Entry};

#[derive(Debug, thiserror::Error, Clone, PartialEq, Eq)]
pub enum StoreError {
    #[error("Couldn't access the system keychain: {0}")]
    Unavailable(String),
}

/// Somewhere to keep the 32-byte secret key between launches.
pub trait KeyStore: Send + Sync {
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError>;
    fn save(&self, key: &[u8; 32]) -> Result<(), StoreError>;
}

/// The OS keychain: macOS Keychain or Windows Credential Manager.
/// On other platforms every call reports `Unavailable`.
pub struct KeychainStore {
    service: String,
    account: String,
}

impl KeychainStore {
    pub fn new(service: &str, account: &str) -> Self {
        KeychainStore {
            service: service.to_string(),
            account: account.to_string(),
        }
    }

    fn entry(&self) -> Result<Entry, StoreError> {
        let store = native_store()?;
        Entry::new_in_store(&store, &self.service, &self.account)
            .map_err(|e| StoreError::Unavailable(e.to_string()))
    }
}

#[cfg(target_os = "macos")]
fn native_store() -> Result<Arc<CredentialStore>, StoreError> {
    let store: Arc<CredentialStore> = apple_native_keyring_store::keychain::Store::new()
        .map_err(|e| StoreError::Unavailable(e.to_string()))?;
    Ok(store)
}

#[cfg(target_os = "windows")]
fn native_store() -> Result<Arc<CredentialStore>, StoreError> {
    let store: Arc<CredentialStore> = windows_native_keyring_store::store::Store::new()
        .map_err(|e| StoreError::Unavailable(e.to_string()))?;
    Ok(store)
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
fn native_store() -> Result<Arc<CredentialStore>, StoreError> {
    Err(StoreError::Unavailable(
        "no keychain on this platform".into(),
    ))
}

impl KeyStore for KeychainStore {
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError> {
        match self.entry()?.get_password() {
            Ok(hex_key) => {
                let bytes = hex::decode(hex_key.trim())
                    .map_err(|e| StoreError::Unavailable(e.to_string()))?;
                let key: [u8; 32] = bytes.try_into().map_err(|_| {
                    StoreError::Unavailable("stored key has the wrong length".into())
                })?;
                Ok(Some(key))
            }
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(e) => Err(StoreError::Unavailable(e.to_string())),
        }
    }

    fn save(&self, key: &[u8; 32]) -> Result<(), StoreError> {
        self.entry()?
            .set_password(&hex::encode(key))
            .map_err(|e| StoreError::Unavailable(e.to_string()))
    }
}

/// An in-memory store, for tests and as a session-only fallback.
#[derive(Default)]
pub struct MemoryStore(Mutex<Option<[u8; 32]>>);

impl KeyStore for MemoryStore {
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError> {
        Ok(*self.0.lock().expect("memory store lock"))
    }

    fn save(&self, key: &[u8; 32]) -> Result<(), StoreError> {
        *self.0.lock().expect("memory store lock") = Some(*key);
        Ok(())
    }
}

/// A store that always fails, to test the fallback path.
#[cfg(any(test, feature = "test-util"))]
pub struct FailingStore;

#[cfg(any(test, feature = "test-util"))]
impl KeyStore for FailingStore {
    fn load(&self) -> Result<Option<[u8; 32]>, StoreError> {
        Err(StoreError::Unavailable("test".into()))
    }

    fn save(&self, _key: &[u8; 32]) -> Result<(), StoreError> {
        Err(StoreError::Unavailable("test".into()))
    }
}

pub struct LoadedIdentity {
    pub secret: [u8; 32],
    pub persisted: bool,
    pub warning: Option<String>,
}

const NOT_SAVED: &str = "Couldn't save your identity to the keychain. This session will work, but you'll get a new code next time.";

/// Loads the saved key, or creates and saves a new one. Never panics: if the
/// store fails, returns a fresh session-only key with a warning.
pub fn load_or_create(store: &dyn KeyStore) -> LoadedIdentity {
    let fallback = |secret| LoadedIdentity {
        secret,
        persisted: false,
        warning: Some(NOT_SAVED.to_string()),
    };
    match store.load() {
        Ok(Some(secret)) => LoadedIdentity {
            secret,
            persisted: true,
            warning: None,
        },
        Ok(None) => {
            let secret: [u8; 32] = rand::random();
            match store.save(&secret) {
                Ok(()) => LoadedIdentity {
                    secret,
                    persisted: true,
                    warning: None,
                },
                Err(_) => fallback(secret),
            }
        }
        Err(_) => fallback(rand::random()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_then_reloads_same_key() {
        let s = MemoryStore::default();
        let a = load_or_create(&s);
        let b = load_or_create(&s);
        assert!(a.persisted && b.persisted);
        assert_eq!(a.secret, b.secret);
    }

    #[test]
    fn keychain_failure_degrades_gracefully() {
        let id = load_or_create(&FailingStore);
        assert!(!id.persisted);
        assert!(id.warning.unwrap().contains("new code next time"));
    }
}
