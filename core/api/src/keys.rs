//! Sharing API keys between paired devices (opt-in, Settings → Sync).
//!
//! A device that shares keys answers `/secrets` with its keys, sealed with the library key, and
//! takes keys from other devices that share theirs: a key it lacks, or a newer one (each device
//! notes when each key was last set, never the key itself, in `key-times.json`). Keys go straight
//! from one device's key store to the other's; they never enter the sync store, logs or settings.
//! Removing a key removes it on this device only (the others keep theirs).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, PoisonError, RwLock};

use cadenza_ai::{Ai, ProviderKind};
use serde::{Deserialize, Serialize};

/// The AcoustID application key's name in the key store.
pub(crate) const ACOUSTID_KEY: &str = "acoustid";

/// Every key that may be shared: the AI providers' and AcoustID's. Nothing else.
fn names() -> Vec<&'static str> {
    ProviderKind::ALL
        .iter()
        .map(|k| k.key_name())
        .chain([ACOUSTID_KEY])
        .collect()
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct Shared {
    /// Name → (key, when it was set, ms since the epoch).
    keys: BTreeMap<String, (String, u64)>,
}

/// The app's key store, as the syncer sees it.
pub(crate) struct Keys {
    pub(crate) ai: Arc<RwLock<Arc<Ai>>>,
    pub(crate) times: PathBuf,
}

impl Keys {
    fn ai(&self) -> Arc<Ai> {
        Arc::clone(&self.ai.read().unwrap_or_else(PoisonError::into_inner))
    }

    fn times(&self) -> BTreeMap<String, u64> {
        std::fs::read(&self.times)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save_times(&self, t: &BTreeMap<String, u64>) {
        if let Ok(b) = serde_json::to_vec_pretty(t) {
            let _ = std::fs::write(&self.times, b);
        }
    }

    /// Notes that a key was just set or removed here.
    pub(crate) fn touched(&self, name: &str, at_ms: u64) {
        let mut t = self.times();
        t.insert(name.to_owned(), at_ms);
        self.save_times(&t);
    }

    /// This device's keys, for another device.
    pub(crate) fn offer(&self) -> Vec<u8> {
        let ai = self.ai();
        let times = self.times();
        let keys = names()
            .into_iter()
            .filter_map(|n| {
                let v = ai.secrets().get(n).filter(|v| !v.is_empty())?;
                Some((n.to_owned(), (v, times.get(n).copied().unwrap_or(0))))
            })
            .collect();
        serde_json::to_vec(&Shared { keys }).unwrap_or_default()
    }

    /// Keys from another device: kept where this device has none, or an older one. Returns the
    /// names taken.
    pub(crate) fn take(&self, body: &[u8]) -> Vec<String> {
        let Ok(shared) = serde_json::from_slice::<Shared>(body) else {
            return Vec::new();
        };
        let ai = self.ai();
        let mut times = self.times();
        let allowed = names();
        let mut taken = Vec::new();
        for (name, (value, at)) in shared.keys {
            if !allowed.contains(&name.as_str()) || value.trim().is_empty() {
                continue;
            }
            let have = ai.secrets().get(&name).filter(|v| !v.is_empty());
            let mine = times.get(&name).copied().unwrap_or(0);
            let newer = match &have {
                // Never set here, or removed here before the other device set its own.
                None => mine == 0 || at > mine,
                Some(v) => *v != value && at > mine,
            };
            if newer && ai.secrets().set(&name, &value).is_ok() {
                times.insert(name.clone(), at);
                taken.push(name);
            }
        }
        if !taken.is_empty() {
            self.save_times(&times);
        }
        taken
    }
}
