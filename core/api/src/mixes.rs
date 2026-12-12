//! Auto mixes in the app (docs/AUTO_MIXES.md): a background thread makes each mix's edition when
//! its period comes round (or shortly before its window), from a snapshot of the library; the
//! owner can refresh, pin, save a copy, give feedback and make on-demand mixes. Generation never
//! runs on the UI or audio threads.

use std::collections::HashMap;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::Duration;

use cadenza_library::{EditionSummary, Library, NewEdition};
use cadenza_mixes::MixConfig;
use cadenza_mixes::engine::{self, Generator, Group, ParamDef, Schedule};
use cadenza_mixes::generators;
use cadenza_mixes::time::Local;
use serde::Serialize;

use crate::settings::MixSettings;
use crate::{ApiEvent, Emit, Error, Result};

/// How often due mixes are checked when nothing asks sooner.
const CHECK: Duration = Duration::from_secs(10 * 60);

/// A mix as the Mixes section and Settings show it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MixInfo {
    /// The mix (or instance) id: `mornings`, `common-thread-2`.
    pub id: String,
    pub name: String,
    pub description: String,
    pub group: Group,
    pub enabled: bool,
    pub schedule: Schedule,
    pub params: Vec<ParamDef>,
    /// The owner's values for its parameters.
    pub values: serde_json::Value,
    /// Whether its current edition belongs on Home now (time-based mixes: during their window).
    pub on_home: bool,
    /// Its editions, newest first (the first is current).
    pub editions: Vec<EditionSummary>,
    /// Why it has no current edition, when it can't be made.
    pub hidden: Option<String>,
}

pub(crate) struct Mixer {
    library: Arc<Library>,
    emit: Emit,
    settings: Mutex<MixSettings>,
    /// Minutes east of UTC here now.
    offset: Arc<std::sync::atomic::AtomicI32>,
    /// Why each mix (instance) isn't published, from the last check.
    hidden: Mutex<HashMap<String, String>>,
    wake: Mutex<Option<Sender<()>>>,
    /// One generation run at a time.
    running: Mutex<()>,
}

fn now_s() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// The instance ids of a generator: `common-thread`, `common-thread-2`, ...
fn instances(g: &dyn Generator, cfg: &MixConfig) -> Vec<String> {
    (1..=g.instances(cfg).max(1))
        .map(|n| {
            if n == 1 {
                g.id().to_owned()
            } else {
                format!("{}-{n}", g.id())
            }
        })
        .collect()
}

impl Mixer {
    pub(crate) fn new(
        library: Arc<Library>,
        emit: Emit,
        settings: MixSettings,
        offset: Arc<std::sync::atomic::AtomicI32>,
    ) -> Arc<Self> {
        let me = Arc::new(Self {
            library,
            emit,
            settings: Mutex::new(settings),
            offset,
            hidden: Mutex::new(HashMap::new()),
            wake: Mutex::new(None),
            running: Mutex::new(()),
        });
        let (tx, rx) = channel();
        if let Ok(mut w) = me.wake.lock() {
            *w = Some(tx);
        }
        let weak = Arc::downgrade(&me);
        let _ = thread::Builder::new()
            .name("cadenza-mixes".into())
            .spawn(move || run(weak, rx));
        me
    }

    /// Checks for due mixes soon, in the background.
    pub(crate) fn wake(&self) {
        if let Ok(w) = self.wake.lock()
            && let Some(tx) = w.as_ref()
        {
            let _ = tx.send(());
        }
    }

    fn settings(&self) -> MixSettings {
        self.settings.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub(crate) fn set_settings(&self, s: MixSettings) {
        if let Ok(mut slot) = self.settings.lock() {
            *slot = s;
        }
        self.wake();
    }

    pub(crate) fn config(&self) -> MixConfig {
        MixConfig::with_overrides(&self.settings().config)
    }

    fn local_now(&self) -> (i64, i32) {
        (
            now_s(),
            self.offset.load(std::sync::atomic::Ordering::Acquire),
        )
    }

    fn params_of(&self, mix_id: &str) -> serde_json::Map<String, serde_json::Value> {
        self.settings()
            .params
            .get(engine::base_id(mix_id))
            .and_then(|v| v.as_object().cloned())
            .unwrap_or_default()
    }

    /// Makes every enabled mix's edition that is due and missing. On this thread.
    pub(crate) fn run_due(&self) -> Result<usize> {
        let _one = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let settings = self.settings();
        let cfg = MixConfig::with_overrides(&settings.config);
        let (now, offset) = self.local_now();
        let local = Local::at(now, offset);
        let existing: std::collections::HashSet<(String, String)> = self
            .library
            .editions(None)?
            .into_iter()
            .map(|e| (e.mix_id, e.period))
            .collect();
        let mut snapshot = None;
        let mut made = 0;
        let mut hidden = HashMap::new();
        for g in generators::all() {
            if settings.disabled.iter().any(|d| d == g.id()) {
                continue;
            }
            let schedule = g.schedule(&cfg);
            if !schedule.due(&local) {
                continue;
            }
            let period = schedule.period(&local);
            for id in instances(g.as_ref(), &cfg) {
                if existing.contains(&(id.clone(), period.clone())) {
                    continue;
                }
                let snap = match &snapshot {
                    Some(s) => s,
                    None => snapshot.insert(self.library.mix_snapshot(now, offset)?),
                };
                let idx = snap.index();
                let params = self.params_of(&id);
                match engine::run(g.as_ref(), snap, &idx, &cfg, &id, &period, &params) {
                    Ok(edition) => {
                        let new = NewEdition::from_edition(
                            &edition,
                            serde_json::to_string(&params).unwrap_or_default(),
                            now * 1000,
                        );
                        self.library
                            .store_edition(new, false, cfg.engine.keep_editions)?;
                        made += 1;
                    }
                    Err(engine::Hidden(why)) => {
                        hidden.insert(id, why);
                    }
                }
            }
        }
        if let Ok(mut h) = self.hidden.lock() {
            h.extend(hidden);
        }
        if made > 0 {
            (self.emit)(ApiEvent::MixesChanged);
        }
        Ok(made)
    }

    /// Makes a mix now: a fresh edition of a scheduled mix (replacing this period's), or an
    /// on-demand one with `params` (Career Retrospective for an artist, Steady Tempo, a Common
    /// Thread from a song). The new edition's id.
    pub(crate) fn make(&self, mix_id: &str, params: Option<serde_json::Value>) -> Result<i64> {
        let _one = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let g =
            generators::by_id(mix_id).ok_or_else(|| Error::Other(format!("no mix {mix_id}")))?;
        let cfg = self.config();
        let (now, offset) = self.local_now();
        let local = Local::at(now, offset);
        let mut merged = self.params_of(mix_id);
        let params_given = matches!(&params, Some(serde_json::Value::Object(p)) if !p.is_empty());
        if let Some(serde_json::Value::Object(p)) = params {
            merged.extend(p);
        }
        let schedule = g.schedule(&cfg);
        // With parameters given (or for an on-demand mix), the edition is named by them, so each
        // is its own; otherwise it's a fresh edition of the current period.
        let period = if params_given || schedule == Schedule::OnDemand {
            let tag = serde_json::to_string(&merged).unwrap_or_default();
            format!("{}-{:06x}", local.date(), engine::hash(&tag) & 0xff_ffff)
        } else {
            schedule.period(&local)
        };
        let snap = self.library.mix_snapshot(now, offset)?;
        let idx = snap.index();
        let edition = engine::run(g.as_ref(), &snap, &idx, &cfg, mix_id, &period, &merged)
            .map_err(|engine::Hidden(why)| Error::Other(why))?;
        let new = NewEdition::from_edition(
            &edition,
            serde_json::to_string(&merged).unwrap_or_default(),
            now * 1000,
        );
        let id = self
            .library
            .store_edition(new, true, cfg.engine.keep_editions)?
            .ok_or_else(|| Error::Other("the edition wasn't kept".into()))?;
        if let Ok(mut h) = self.hidden.lock() {
            h.remove(mix_id);
        }
        (self.emit)(ApiEvent::MixesChanged);
        Ok(id)
    }

    /// Every mix with its editions, for the Mixes section and Settings.
    pub(crate) fn list(&self) -> Result<Vec<MixInfo>> {
        let settings = self.settings();
        let cfg = MixConfig::with_overrides(&settings.config);
        let (now, offset) = self.local_now();
        let local = Local::at(now, offset);
        let mut by_mix: HashMap<String, Vec<EditionSummary>> = HashMap::new();
        for e in self.library.editions(None)? {
            by_mix.entry(e.mix_id.clone()).or_default().push(e);
        }
        let hidden = self.hidden.lock().map(|h| h.clone()).unwrap_or_default();
        let mut out = Vec::new();
        for g in generators::all() {
            let enabled = !settings.disabled.iter().any(|d| d == g.id());
            for id in instances(g.as_ref(), &cfg) {
                let editions = by_mix.remove(&id).unwrap_or_default();
                out.push(MixInfo {
                    name: g.name().to_owned(),
                    description: g.description().to_owned(),
                    group: g.group(),
                    enabled,
                    schedule: g.schedule(&cfg),
                    params: g.params(&cfg),
                    values: settings
                        .params
                        .get(g.id())
                        .cloned()
                        .unwrap_or(serde_json::Value::Null),
                    on_home: enabled && g.on_home(&local, &cfg) && !editions.is_empty(),
                    hidden: if editions.is_empty() {
                        hidden.get(&id).cloned()
                    } else {
                        None
                    },
                    editions,
                    id,
                });
            }
        }
        Ok(out)
    }
}

fn run(me: Weak<Mixer>, wake: Receiver<()>) {
    // A moment after start, so opening the library and the first scan come first.
    thread::sleep(Duration::from_secs(5));
    loop {
        let Some(mixer) = me.upgrade() else { return };
        let _ = mixer.run_due();
        drop(mixer);
        match wake.recv_timeout(CHECK) {
            Ok(()) => while wake.try_recv().is_ok() {},
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}
