use std::collections::HashMap;
use std::sync::{Arc, Mutex};

/// The name every DoreenOS secret is filed under in Windows Credential Manager.
pub const SERVICE: &str = "DoreenOS";

/// Somewhere to keep small secrets by name, such as the paired-device list or the CA key.
///
/// It's a trait so the real Windows store and a fake in-memory store for tests can be swapped:
/// the code that uses it only sees `dyn SecretStore`.
pub trait SecretStore: Send + Sync {
    /// Reads the secret called `name`. `Ok(None)` means it was never saved.
    fn get(&self, name: &str) -> Result<Option<String>, StoreError>;
    /// Saves `value` under `name`, replacing any older value.
    fn set(&self, name: &str, value: &str) -> Result<(), StoreError>;
}

/// Why the secret store could not be read or written.
#[derive(Debug, thiserror::Error)]
pub enum StoreError {
    /// The operating system's store refused or failed. The text never contains the secret.
    #[error("secret store failed: {0}")]
    Backend(String),
}

/// A store that lives only in memory and is gone when the program ends. For tests, and for
/// systems without Credential Manager.
#[derive(Debug, Default)]
pub struct MemoryStore {
    entries: Mutex<HashMap<String, String>>,
}

impl SecretStore for MemoryStore {
    fn get(&self, name: &str) -> Result<Option<String>, StoreError> {
        Ok(self.entries.lock().unwrap().get(name).cloned())
    }

    fn set(&self, name: &str, value: &str) -> Result<(), StoreError> {
        self.entries
            .lock()
            .unwrap()
            .insert(name.to_owned(), value.to_owned());
        Ok(())
    }
}

/// Windows Credential Manager. Entries show up there as `<name>.DoreenOS` under
/// "Windows Credentials", protected by your Windows login.
///
/// One entry holds at most 2560 bytes.
#[cfg(windows)]
pub struct CredentialManagerStore {
    store: Arc<keyring_core::CredentialStore>,
}

#[cfg(windows)]
impl CredentialManagerStore {
    /// Opens Credential Manager.
    pub fn open() -> Result<Self, StoreError> {
        let store = windows_native_keyring_store::Store::new().map_err(backend)?;
        Ok(CredentialManagerStore { store })
    }

    fn entry(&self, name: &str) -> Result<keyring_core::Entry, StoreError> {
        keyring_core::Entry::new_in_store(&self.store, SERVICE, name).map_err(backend)
    }
}

#[cfg(windows)]
impl SecretStore for CredentialManagerStore {
    fn get(&self, name: &str) -> Result<Option<String>, StoreError> {
        match self.entry(name)?.get_secret() {
            Ok(bytes) => String::from_utf8(bytes)
                .map(Some)
                .map_err(|_| StoreError::Backend(format!("{name} is not text"))),
            Err(keyring_core::Error::NoEntry) => Ok(None),
            Err(error) => Err(backend(error)),
        }
    }

    fn set(&self, name: &str, value: &str) -> Result<(), StoreError> {
        // Bytes, not set_password: a password is saved as UTF-16, which halves the room.
        self.entry(name)?
            .set_secret(value.as_bytes())
            .map_err(backend)
    }
}

/// Keeps only keyring's message. Some of its error variants carry the raw secret bytes,
/// and those must not travel on into logs.
#[cfg(windows)]
fn backend(error: keyring_core::Error) -> StoreError {
    StoreError::Backend(error.to_string())
}

/// The store DoreenOS uses: Credential Manager on Windows, memory elsewhere.
pub fn system_store() -> Result<Arc<dyn SecretStore>, StoreError> {
    #[cfg(windows)]
    {
        Ok(Arc::new(CredentialManagerStore::open()?))
    }
    #[cfg(not(windows))]
    {
        tracing::warn!(
            "no Credential Manager on this system: paired devices are kept in memory only"
        );
        Ok(Arc::new(MemoryStore::default()))
    }
}

#[cfg(test)]
mod tests;
