//! API keys. They are read from the environment first, then from the OS keyring:
//! Secret Service on Linux, Keychain on macOS, Credential Manager on Windows. Those
//! stores are encrypted and unlocked with your login. Talecraft never writes keys to a
//! file, a save or a log.

use std::cell::RefCell;
use std::collections::HashMap;

/// The keyring service name entries are stored under.
const SERVICE: &str = "talecraft";

/// Where keys are kept.
pub trait KeyStore {
    /// The key stored under `name` (e.g. `ANTHROPIC_API_KEY`), if any.
    fn get(&self, name: &str) -> Option<String>;
    /// Stores a key.
    fn set(&self, name: &str, value: &str) -> Result<(), String>;
    /// Deletes a key.
    fn remove(&self, name: &str) -> Result<(), String>;
}

/// The operating system's encrypted credential store.
#[derive(Debug, Clone, Copy, Default)]
pub struct OsKeyring;

impl OsKeyring {
    fn entry(name: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, name)
            .map_err(|e| format!("the system keyring is not available ({e})"))
    }
}

/// `TALECRAFT_KEYRING=off` makes the keyring look empty (tests, CI, scripts).
fn keyring_off() -> bool {
    std::env::var("TALECRAFT_KEYRING").is_ok_and(|v| v == "off")
}

impl KeyStore for OsKeyring {
    fn get(&self, name: &str) -> Option<String> {
        if keyring_off() {
            return None;
        }
        Self::entry(name).ok()?.get_password().ok()
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        if keyring_off() {
            return Err("the system keyring is turned off (TALECRAFT_KEYRING=off)".to_owned());
        }
        Self::entry(name)?
            .set_password(value)
            .map_err(|e| format!("could not store the key: {e}"))
    }

    fn remove(&self, name: &str) -> Result<(), String> {
        if keyring_off() {
            return Err("the system keyring is turned off (TALECRAFT_KEYRING=off)".to_owned());
        }
        Self::entry(name)?
            .delete_credential()
            .map_err(|e| format!("could not remove the key: {e}"))
    }
}

/// An in-memory store, for tests.
#[derive(Debug, Default)]
pub struct MemoryStore(RefCell<HashMap<String, String>>);

impl KeyStore for MemoryStore {
    fn get(&self, name: &str) -> Option<String> {
        self.0.borrow().get(name).cloned()
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.0
            .borrow_mut()
            .insert(name.to_owned(), value.to_owned());
        Ok(())
    }

    fn remove(&self, name: &str) -> Result<(), String> {
        self.0.borrow_mut().remove(name);
        Ok(())
    }
}

/// A key: the environment variable `name` if set (and not blank), else the store.
pub fn lookup_with(
    env: impl Fn(&str) -> Option<String>,
    store: &dyn KeyStore,
    name: &str,
) -> Option<String> {
    env(name)
        .filter(|v| !v.trim().is_empty())
        .or_else(|| store.get(name).filter(|v| !v.trim().is_empty()))
}

/// A key from the real environment, else the OS keyring.
pub fn lookup(name: &str) -> Option<String> {
    lookup_with(|var| std::env::var(var).ok(), &OsKeyring, name)
}
