//! API keys. Desktop keeps them in the OS keychain (macOS Keychain, Windows Credential
//! Manager, the Secret Service on Linux). Where no keychain is available — Android, or a Linux
//! desktop without a Secret Service — they go in a file in the app's data folder that only
//! this user can read, and settings says so.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

pub trait SecretStore: Send + Sync {
    fn get(&self, name: &str) -> Option<String>;
    fn set(&self, name: &str, value: &str) -> Result<(), String>;
    fn delete(&self, name: &str) -> Result<(), String>;
    /// Where keys live, for settings to show.
    fn describe(&self) -> &'static str;
    fn has(&self, name: &str) -> bool {
        self.get(name).is_some_and(|v| !v.is_empty())
    }
}

/// Keys in a JSON file readable only by the owner.
#[derive(Debug)]
pub struct FileStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl FileStore {
    pub fn new(path: PathBuf) -> Self {
        FileStore {
            path,
            lock: Mutex::new(()),
        }
    }

    fn read(&self) -> BTreeMap<String, String> {
        std::fs::read(&self.path)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn write(&self, map: &BTreeMap<String, String>) -> Result<(), String> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
        }
        let tmp = self.path.with_extension("tmp");
        let bytes = serde_json::to_vec_pretty(map).map_err(|e| e.to_string())?;
        write_private(&tmp, &bytes).map_err(|e| e.to_string())?;
        std::fs::rename(&tmp, &self.path).map_err(|e| e.to_string())
    }
}

#[cfg(unix)]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(bytes)
}

#[cfg(not(unix))]
fn write_private(path: &std::path::Path, bytes: &[u8]) -> std::io::Result<()> {
    std::fs::write(path, bytes)
}

impl SecretStore for FileStore {
    fn get(&self, name: &str) -> Option<String> {
        let _g = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        self.read().get(name).cloned()
    }

    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        let _g = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut map = self.read();
        map.insert(name.to_owned(), value.to_owned());
        self.write(&map)
    }

    fn delete(&self, name: &str) -> Result<(), String> {
        let _g = self.lock.lock().unwrap_or_else(PoisonError::into_inner);
        let mut map = self.read();
        if map.remove(name).is_some() {
            self.write(&map)?;
        }
        Ok(())
    }

    fn describe(&self) -> &'static str {
        "a private file in the app's data folder"
    }
}

/// Keys only in memory (tests).
#[derive(Debug, Default)]
pub struct MemoryStore(Mutex<BTreeMap<String, String>>);

impl SecretStore for MemoryStore {
    fn get(&self, name: &str) -> Option<String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(name)
            .cloned()
    }
    fn set(&self, name: &str, value: &str) -> Result<(), String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(name.to_owned(), value.to_owned());
        Ok(())
    }
    fn delete(&self, name: &str) -> Result<(), String> {
        self.0
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(name);
        Ok(())
    }
    fn describe(&self) -> &'static str {
        "memory"
    }
}

#[cfg(not(target_os = "android"))]
mod keychain {
    use super::SecretStore;

    const SERVICE: &str = "app.cadenza.ai";

    #[derive(Debug, Default)]
    pub struct Keychain;

    impl Keychain {
        /// Whether a keychain answers at all (a missing entry counts as working).
        pub fn available() -> bool {
            match keyring::Entry::new(SERVICE, "probe") {
                Ok(e) => matches!(e.get_password(), Ok(_) | Err(keyring::Error::NoEntry)),
                Err(_) => false,
            }
        }
    }

    impl SecretStore for Keychain {
        fn get(&self, name: &str) -> Option<String> {
            keyring::Entry::new(SERVICE, name).ok()?.get_password().ok()
        }
        fn set(&self, name: &str, value: &str) -> Result<(), String> {
            keyring::Entry::new(SERVICE, name)
                .and_then(|e| e.set_password(value))
                .map_err(|e| e.to_string())
        }
        fn delete(&self, name: &str) -> Result<(), String> {
            match keyring::Entry::new(SERVICE, name).and_then(|e| e.delete_credential()) {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(e) => Err(e.to_string()),
            }
        }
        fn describe(&self) -> &'static str {
            "the system keychain"
        }
    }
}

/// The keychain when one answers, else the private file in `dir`.
pub fn default_store(dir: &std::path::Path) -> Box<dyn SecretStore> {
    #[cfg(not(target_os = "android"))]
    if keychain::Keychain::available() {
        return Box::new(keychain::Keychain);
    }
    Box::new(FileStore::new(dir.join("ai-keys.json")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_store_round_trips_and_is_private() {
        let dir = std::env::temp_dir().join(format!("cadenza-ai-secrets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let store = FileStore::new(dir.join("k.json"));
        assert!(!store.has("anthropic"));
        store.set("anthropic", "sk-1").unwrap();
        assert_eq!(store.get("anthropic").as_deref(), Some("sk-1"));
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(dir.join("k.json"))
                .unwrap()
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        store.delete("anthropic").unwrap();
        assert!(!store.has("anthropic"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
