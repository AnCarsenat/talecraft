//! API keys. They are read from the environment first, then from the OS keyring:
//! Secret Service on Linux, Keychain on macOS, Credential Manager on Windows. Those
//! stores are encrypted and unlocked with your login. There, Talecraft never writes keys
//! to a file. On a phone they are in a file of their own in the app's storage, which the
//! system encrypts and keeps from other apps ([`PrivateFile`]). Keys are never in a save,
//! the config or a log.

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

/// Where this system keeps keys.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
pub fn store() -> OsKeyring {
    OsKeyring
}

/// Where this system keeps keys: a phone has no keyring that Rust code in a Godot app
/// could reach.
#[cfg(any(target_os = "android", target_os = "ios"))]
pub fn store() -> PrivateFile {
    let folder = talecraft_core::library::one_folder();
    PrivateFile(folder.unwrap_or(std::path::Path::new("")).join("keys.json"))
}

/// Keys in a file only this app can read: for phones, where every app has storage of its
/// own.
#[derive(Debug, Clone)]
pub struct PrivateFile(pub std::path::PathBuf);

impl PrivateFile {
    fn read(&self) -> HashMap<String, String> {
        let text = std::fs::read_to_string(&self.0).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn write(&self, keys: &HashMap<String, String>) -> Result<(), String> {
        use std::io::Write as _;
        let text = serde_json::to_string(keys).map_err(|e| e.to_string())?;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let written = options
            .open(&self.0)
            .and_then(|mut file| file.write_all(text.as_bytes()));
        written.map_err(|e| format!("could not store the key: {e}"))
    }
}

impl KeyStore for PrivateFile {
    fn get(&self, name: &str) -> Option<String> {
        self.read().remove(name)
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        let mut keys = self.read();
        keys.insert(name.to_owned(), value.to_owned());
        self.write(&keys)
    }

    fn remove(&self, name: &str) -> Result<(), String> {
        let mut keys = self.read();
        keys.remove(name);
        self.write(&keys)
    }
}

/// The operating system's encrypted credential store.
#[cfg(not(any(target_os = "android", target_os = "ios")))]
#[derive(Debug, Clone, Copy, Default)]
pub struct OsKeyring;

#[cfg(not(any(target_os = "android", target_os = "ios")))]
impl OsKeyring {
    fn entry(name: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, name)
            .map_err(|e| format!("the system keyring is not available ({e})"))
    }
}

/// `TALECRAFT_KEYRING=off` makes the keyring look empty (tests, CI, scripts).
#[cfg(not(any(target_os = "android", target_os = "ios")))]
fn keyring_off() -> bool {
    std::env::var("TALECRAFT_KEYRING").is_ok_and(|v| v == "off")
}

#[cfg(not(any(target_os = "android", target_os = "ios")))]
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

/// A key from the real environment, else where this system keeps keys.
pub fn lookup(name: &str) -> Option<String> {
    lookup_with(|var| std::env::var(var).ok(), &store(), name)
}
