//! `cadenza-api`: the only crate app shells depend on.
//!
//! One [`Cadenza`] handle owns the library and the player, keeps the catalogue in step with the
//! disk (background scans, a file-system watcher, periodic verification) and counts plays.
//! Types stay plain so the same API can later be exported through UniFFI if a native mobile UI
//! is needed.

mod ai;
mod discover;
mod edit;
mod features;
mod keys;
mod loudness;
mod mixes;
mod organise;
mod repair;
mod settings;
mod sync;
mod themes;
mod timers;
mod voice;
mod watch;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use serde::Serialize;

pub use ai::AiOverview;
pub use cadenza_ai::capability::CapabilityReport;
pub use cadenza_ai::{
    AiSettings, Estimate as AiEstimate, Feature as AiFeature, LogEntry as AiLogEntry, ProviderKind,
    ProviderSettings,
};
pub use cadenza_cast::{CastStatus, Device as CastDevice};
pub use cadenza_engine::dsp::{CrossfeedLevel, EqBand, FilterKind, ImportedEq};
pub use cadenza_engine::{
    DeviceFormat, DspSettings, Event as PlayerEvent, OutputDevice, PlayerState, Repeat,
    ReplayGainMode, ReplayGainSettings, Status, StreamInfo,
};
pub use cadenza_library::TrashItem;
pub use cadenza_library::{
    AlbumDetail, AlbumRow, AlbumSort, ArtistPage, ArtistRow, Browse, BrowseItem, EditBatch,
    EditChange, Home, LetterStart, LibraryStats, LyricLine, Lyrics, Playlist, PlaylistDetail,
    PlaylistItem, Rediscover, ReleaseSection, Root, SavedSearch, ScanPhase, ScanProgress,
    ScanReport, SearchResults, SongSort, StoredArt, TrackRow,
};
pub use cadenza_library::{EditionDetail, EditionSummary, EditionTrack, Exclusion};
pub use cadenza_library::{Features, ImportReport};
pub use cadenza_repair::musicbrainz::Fetch as RepairFetch;
pub use cadenza_repair::{
    Change as RepairChange, Check as RepairCheck, Confidence as RepairConfidence,
    Finding as RepairFinding, Source as RepairSource, Style as RepairStyle,
};
pub use cadenza_voice::{Choice as VoiceChoice, Field as VoiceField, Intent as VoiceIntent};
pub use discover::{ArtistPhoto, DailyAlbum};
pub use edit::{
    EditFailure, EditReport, EditStatus, LegacyFix, PictureEdit, PictureInfo, PictureRef,
    RenamePlan, TrackEdit, TrackTags,
};
pub use features::FeatureStatus;
pub use loudness::LoudnessStatus;
pub use mixes::MixInfo;
pub use repair::{
    IdentifyStatus, InboxAlbum, Outcome as RepairOutcome, OutcomeState as RepairOutcomeState,
    RepairInbox, RepairReport, RepairSettings,
};
pub use settings::{Appearance, MixSettings, Settings, Theme};
pub use sync::{
    Handoff, NearbyDevice, PlaySource, RemoteAction, SyncConflict, SyncDevice, SyncSettings,
    SyncStatus, Transfer,
};
pub use themes::SavedTheme;
pub use timers::TimerStatus;
pub use voice::{VoiceAlias, VoiceResult, VoiceSettings};

use cadenza_engine::{Engine, OutputBackend, QueueItem, TrackGain};
use cadenza_library::Library;

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Library(#[from] cadenza_library::Error),
    #[error("{0}")]
    Other(String),
}

pub type Result<T> = std::result::Result<T, Error>;

/// Facts about the running build, shown in About and attached to bug reports.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BuildInfo {
    pub name: String,
    pub version: String,
    pub target_os: String,
    pub target_arch: String,
    pub debug: bool,
}

pub fn build_info() -> BuildInfo {
    BuildInfo {
        name: "Cadenza".to_owned(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        target_os: std::env::consts::OS.to_owned(),
        target_arch: std::env::consts::ARCH.to_owned(),
        debug: cfg!(debug_assertions),
    }
}

/// Everything the UI is told about without asking.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum ApiEvent {
    Player {
        event: PlayerEvent,
    },
    ScanProgress {
        progress: ScanProgress,
    },
    ScanFinished {
        report: ScanReport,
    },
    /// The catalogue changed; lists should refresh.
    LibraryChanged,
    /// Auto-mix editions were made, synced, pinned or removed.
    MixesChanged,
    /// Library Repair's online lookup moved on.
    RepairProgress {
        status: repair::IdentifyStatus,
    },
    /// Another device asked this one to play, pause or carry on (voice or the remote).
    Remote {
        from: String,
        action: sync::RemoteAction,
    },
    /// The sleep timer or stop-after changed (or fired).
    Timers {
        status: timers::TimerStatus,
    },
    /// Loudness measurement progress.
    Loudness {
        status: LoudnessStatus,
    },
    /// Audio feature analysis progress (tempo, key, energy), for auto mixes.
    Features {
        status: FeatureStatus,
    },
    /// Tag writing progress.
    EditProgress {
        status: EditStatus,
    },
    /// A batch of tag changes was written (or stopped).
    EditFinished {
        report: EditReport,
    },
    /// Sync's settings, progress or results changed.
    Sync {
        status: Box<SyncStatus>,
    },
    /// Cast devices were found or lost, or casting started or stopped.
    Cast {
        status: CastStatus,
    },
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanStatus {
    pub running: bool,
    pub progress: Option<ScanProgress>,
    pub last_report: Option<ScanReport>,
}

type Emit = Arc<dyn Fn(ApiEvent) + Send + Sync>;

struct Scanner {
    library: Arc<Library>,
    analyzer: Arc<loudness::Analyzer>,
    features: Arc<features::FeatureAnalyzer>,
    /// Features are brought up to date after the first scan of a session even if nothing changed.
    features_started: AtomicBool,
    status: Mutex<ScanStatus>,
    running: AtomicBool,
    again: AtomicBool,
    emit: Emit,
}

impl Scanner {
    /// Starts a background scan, or schedules one more pass if a scan is already running.
    fn request(self: &Arc<Self>) {
        if self.running.swap(true, Ordering::AcqRel) {
            self.again.store(true, Ordering::Release);
            return;
        }
        let me = Arc::clone(self);
        let spawned = thread::Builder::new()
            .name("cadenza-scan".into())
            .spawn(move || {
                loop {
                    me.again.store(false, Ordering::Release);
                    if let Ok(mut s) = me.status.lock() {
                        s.running = true;
                    }
                    let progress_target = Arc::clone(&me);
                    let result = me.library.scan(&move |p: ScanProgress| {
                        if let Ok(mut s) = progress_target.status.lock() {
                            s.progress = Some(p.clone());
                        }
                        (progress_target.emit)(ApiEvent::ScanProgress { progress: p });
                    });
                    let report = match result {
                        Ok(r) => r,
                        Err(e) => ScanReport {
                            errors: vec![(String::new(), e.to_string())],
                            failed: 1,
                            ..Default::default()
                        },
                    };
                    let changed = report.added + report.updated + report.moved + report.missing > 0;
                    if let Ok(mut s) = me.status.lock() {
                        s.running = false;
                        s.last_report = Some(report.clone());
                    }
                    (me.emit)(ApiEvent::ScanFinished { report });
                    if changed || !me.features_started.swap(true, Ordering::AcqRel) {
                        me.features.start();
                    }
                    if changed {
                        (me.emit)(ApiEvent::LibraryChanged);
                        if me.analyzer.auto.load(Ordering::Acquire) {
                            me.analyzer.start();
                        }
                    }
                    if !me.again.load(Ordering::Acquire) {
                        break;
                    }
                }
                me.running.store(false, Ordering::Release);
            });
        if spawned.is_err() {
            self.running.store(false, Ordering::Release);
        }
    }
}

pub struct Cadenza {
    library: Arc<Library>,
    engine: Engine,
    settings: settings::Store,
    themes: themes::Themes,
    current: Mutex<Settings>,
    analyzer: Arc<loudness::Analyzer>,
    scanner: Arc<Scanner>,
    editor: Arc<edit::Editor>,
    syncer: Arc<sync::Syncer>,
    mixer: Arc<mixes::Mixer>,
    ai: Arc<std::sync::RwLock<Arc<cadenza_ai::Ai>>>,
    /// Key sharing's view of the key store (also the syncer's).
    keys: Arc<keys::Keys>,
    voice: voice::VoiceCache,
    timers: Arc<timers::Timers>,
    repair: repair::RepairState,
    discover: discover::DiscoverState,
    cast: cadenza_cast::Caster,
    /// What went wrong while starting (settings that couldn't be read), for the UI to say.
    startup_problems: Vec<String>,
    _watcher: Mutex<Option<watch::Watcher>>,
}

impl std::fmt::Debug for Cadenza {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Cadenza").finish_non_exhaustive()
    }
}

/// The outputs on this machine and which one is in use.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outputs {
    pub devices: Vec<OutputDevice>,
    pub current: String,
    /// Devices with DSD over DoP turned on.
    pub dop: Vec<String>,
}

/// The backend for a saved device id. On Linux, `CADENZA_ALSA_DEVICE` overrides it (for running
/// the app against ALSA's `null` device in tests and demos).
fn backend_for(settings: &Settings) -> Box<dyn OutputBackend> {
    let id = settings.output_device.as_str();
    #[cfg(target_os = "linux")]
    if let Ok(device) = std::env::var("CADENZA_ALSA_DEVICE") {
        return Box::new(cadenza_engine::output::alsa::Alsa {
            device,
            exclusive: false,
            dop: false,
        });
    }
    cadenza_engine::output::backend(id, settings.dop(id))
}

impl Cadenza {
    /// Opens the library in `data_dir` and starts the player on `output`, or on the saved output
    /// device when `None`.
    pub fn open(
        data_dir: &Path,
        output: Option<Box<dyn OutputBackend>>,
        on_event: impl Fn(ApiEvent) + Send + Sync + 'static,
    ) -> Result<Self> {
        let library = Arc::new(Library::open(data_dir)?);
        let store = settings::Store::new(data_dir);
        let (saved, settings_problems) = store.load();
        let output = output.unwrap_or_else(|| backend_for(&saved));
        let emit: Emit = Arc::new(on_event);
        let player_emit = Arc::clone(&emit);
        // Listens go through sync, which is made after the player.
        let counting: Arc<std::sync::OnceLock<Arc<sync::Syncer>>> = Arc::default();
        let count_into = Arc::clone(&counting);
        let timers = Arc::new(timers::Timers::default());
        let stop_after = Arc::clone(&timers);
        let timer_emit = Arc::clone(&emit);
        let engine = Engine::new(output, move |event| {
            if let PlayerEvent::TrackFinished { track_id, .. } = &event
                && stop_after.track_finished(*track_id)
            {
                timer_emit(ApiEvent::Timers {
                    status: stop_after.status(),
                });
            }
            if let PlayerEvent::TrackFinished {
                track_id,
                played_ms,
                completed,
            } = &event
                && let Some(syncer) = count_into.get()
            {
                syncer.play(*track_id, *played_ms as i64, *completed);
            }
            // Pausing or stopping publishes where this device got to, for handoff.
            if let PlayerEvent::State(state) = &event
                && state.status != Status::Playing
                && let Some(syncer) = count_into.get()
            {
                syncer.sync_now();
            }
            player_emit(ApiEvent::Player { event });
        });
        let analyzer = Arc::new(loudness::Analyzer::new(
            Arc::clone(&library),
            Arc::clone(&emit),
        ));
        analyzer.auto.store(
            saved.replay_gain.mode != ReplayGainMode::Off,
            Ordering::Release,
        );
        let features = Arc::new(features::FeatureAnalyzer::new(
            Arc::clone(&library),
            Arc::clone(&emit),
        ));
        let scanner = Arc::new(Scanner {
            library: Arc::clone(&library),
            analyzer: Arc::clone(&analyzer),
            features,
            features_started: AtomicBool::new(false),
            status: Mutex::new(ScanStatus::default()),
            running: AtomicBool::new(false),
            again: AtomicBool::new(false),
            emit,
        });
        engine.set_dsp(saved.current_dsp());
        engine.set_replay_gain(saved.replay_gain);
        engine.set_crossfade(saved.crossfade_s);
        let editor = Arc::new(edit::Editor::new(
            Arc::clone(&library),
            Arc::clone(&scanner),
            Arc::clone(&scanner.emit),
            data_dir.to_owned(),
        ));
        let syncer = sync::Syncer::new(
            Arc::clone(&library),
            Arc::clone(&editor),
            Arc::clone(&scanner),
            Arc::clone(&scanner.emit),
            data_dir,
            engine.observer(),
        );
        syncer.backups.store(saved.tag_backups, Ordering::Release);
        let _ = counting.set(Arc::clone(&syncer));
        let hook = Arc::downgrade(&syncer);
        editor.on_written(Arc::new(move |track_id, changes| {
            if let Some(s) = hook.upgrade() {
                s.tags_written(track_id, changes);
            }
        }));
        let mixer = mixes::Mixer::new(
            Arc::clone(&library),
            Arc::clone(&scanner.emit),
            saved.mixes.clone(),
            Arc::clone(&syncer.utc_offset),
        );
        if let Ok(mut c) = scanner.features.config.lock() {
            *c = mixer.config();
        }
        let fired = Arc::clone(&timers);
        let fired_emit = Arc::clone(&scanner.emit);
        timers.start(engine.remote(), move || {
            fired_emit(ApiEvent::Timers {
                status: fired.status(),
            });
        });
        let ai = Arc::new(std::sync::RwLock::new(ai::open(data_dir, saved.ai.clone())));
        let keys = Arc::new(keys::Keys {
            ai: Arc::clone(&ai),
            times: data_dir.join("key-times.json"),
        });
        if let Ok(mut k) = syncer.keys.lock() {
            *k = Some(Arc::clone(&keys));
        }
        let describe_from = Arc::clone(&library);
        let describe: cadenza_cast::Describe = Arc::new(move |track_id| {
            let t = describe_from.tracks(&[track_id]).ok()?.into_iter().next()?;
            let art = t
                .art_hash
                .as_deref()
                .and_then(|h| describe_from.artwork_thumbnail(h, 600).ok());
            Some(cadenza_cast::TrackInfo {
                title: t.title,
                artist: t.artist,
                album: t.album,
                art,
            })
        });
        let cast_emit = Arc::clone(&scanner.emit);
        let cast = cadenza_cast::Caster::new(engine.remote(), describe, move |status| {
            cast_emit(ApiEvent::Cast { status });
        });
        let me = Self {
            cast,
            library,
            mixer,
            ai,
            keys,
            voice: voice::VoiceCache::default(),
            repair: repair::RepairState::new(data_dir),
            discover: discover::DiscoverState::new(data_dir),
            timers,
            engine,
            settings: store,
            themes: themes::Themes::new(data_dir),
            current: Mutex::new(saved),
            analyzer,
            scanner,
            editor,
            syncer,
            startup_problems: settings_problems,
            _watcher: Mutex::new(None),
        };
        me.restart_watcher();
        // Catch up with changes made while Cadenza was closed (incremental: seconds even for a
        // large library). The watcher only sees changes from now on.
        if !me.library.roots()?.is_empty() {
            me.scanner.request();
        }
        Ok(me)
    }

    fn restart_watcher(&self) {
        let roots: Vec<PathBuf> = self
            .library
            .roots()
            .unwrap_or_default()
            .into_iter()
            .map(|r| PathBuf::from(r.path))
            .collect();
        let scanner = Arc::clone(&self.scanner);
        let w = watch::Watcher::start(roots, move || scanner.request());
        if let Ok(mut slot) = self._watcher.lock() {
            *slot = w;
        }
    }

    // ---- library ------------------------------------------------------------------------

    pub fn roots(&self) -> Result<Vec<Root>> {
        Ok(self.library.roots()?)
    }

    /// Adds a music folder and scans it.
    pub fn add_root(&self, path: &Path) -> Result<Root> {
        let root = self.library.add_root(path)?;
        self.restart_watcher();
        self.scanner.request();
        Ok(root)
    }

    pub fn remove_root(&self, id: i64) -> Result<()> {
        self.library.remove_root(id)?;
        self.restart_watcher();
        (self.scanner.emit)(ApiEvent::LibraryChanged);
        Ok(())
    }

    pub fn rescan(&self) {
        self.scanner.request();
    }

    pub fn scan_status(&self) -> ScanStatus {
        self.scanner
            .status
            .lock()
            .map(|s| s.clone())
            .unwrap_or_default()
    }

    pub fn stats(&self) -> Result<LibraryStats> {
        Ok(self.library.stats()?)
    }

    pub fn songs(
        &self,
        sort: SongSort,
        desc: bool,
        offset: i64,
        limit: i64,
    ) -> Result<Vec<TrackRow>> {
        Ok(self.library.songs(sort, desc, offset, limit)?)
    }

    pub fn tracks(&self, ids: &[i64]) -> Result<Vec<TrackRow>> {
        Ok(self.library.tracks(ids)?)
    }

    pub fn albums(&self, sort: AlbumSort, offset: i64, limit: i64) -> Result<Vec<AlbumRow>> {
        Ok(self.library.albums(sort, offset, limit)?)
    }

    pub fn album(&self, id: i64) -> Result<AlbumDetail> {
        Ok(self.library.album(id)?)
    }

    pub fn artists(&self) -> Result<Vec<ArtistRow>> {
        Ok(self.library.artists()?)
    }

    pub fn artist_albums(&self, name: &str) -> Result<Vec<AlbumRow>> {
        Ok(self.library.artist_albums(name)?)
    }

    /// The column browser: genres, then artists in a genre, then their albums.
    pub fn browse(&self, genre: Option<&str>, artist: Option<&str>) -> Result<Browse> {
        Ok(self.library.browse(genre, artist)?)
    }

    pub fn search(&self, query: &str, limit: i64) -> Result<SearchResults> {
        Ok(self.library.search(query, limit)?)
    }

    pub fn saved_searches(&self) -> Result<Vec<SavedSearch>> {
        Ok(self.library.saved_searches()?)
    }

    pub fn save_search(&self, name: &str, query: &str) -> Result<SavedSearch> {
        Ok(self.library.save_search(name, query)?)
    }

    pub fn delete_saved_search(&self, id: i64) -> Result<()> {
        Ok(self.library.delete_saved_search(id)?)
    }

    /// Path of a JPEG thumbnail at least `size` px (generated on first request).
    pub fn artwork(&self, hash: &str, size: u32) -> Result<PathBuf> {
        Ok(self.library.artwork_thumbnail(hash, size)?)
    }

    // ---- playback -----------------------------------------------------------------------

    fn items(&self, ids: &[i64]) -> Result<Vec<QueueItem>> {
        Ok(self
            .library
            .playable(ids)?
            .into_iter()
            .map(|p| QueueItem {
                track_id: p.id,
                path: p.path,
                start_frame: p.start_frame,
                end_frame: p.end_frame,
                album_id: p.album_id,
                gain: TrackGain {
                    track_gain: p.gain.track_gain,
                    track_peak: p.gain.track_peak,
                    album_gain: p.gain.album_gain,
                    album_peak: p.gain.album_peak,
                },
            })
            .collect())
    }

    /// Replaces the queue with `ids` and plays from `start`.
    pub fn play_tracks(&self, ids: &[i64], start: usize, shuffle: bool) -> Result<()> {
        self.play_tracks_from(ids, start, shuffle, PlaySource::default())
    }

    /// Plays `ids`, remembering where they came from (an album, playlist or mix) for the listens
    /// auto mixes learn from.
    pub fn play_tracks_from(
        &self,
        ids: &[i64],
        start: usize,
        shuffle: bool,
        source: PlaySource,
    ) -> Result<()> {
        self.syncer.set_source(if shuffle {
            PlaySource {
                kind: "shuffle".into(),
                id: source.id,
            }
        } else if source.kind.is_empty() {
            PlaySource {
                kind: "queue".into(),
                id: None,
            }
        } else {
            source
        });
        // Shuffling leaves out songs marked "skip when shuffling".
        let kept: Vec<i64>;
        let ids = if shuffle {
            let skip = self.library.skipped_when_shuffling(ids)?;
            kept = ids.iter().copied().filter(|i| !skip.contains(i)).collect();
            if kept.is_empty() { ids } else { &kept[..] }
        } else {
            ids
        };
        let items = self.items(ids)?;
        if items.is_empty() {
            return Err(Error::Other("nothing playable".into()));
        }
        let start = if shuffle {
            0
        } else {
            start.min(items.len() - 1)
        };
        self.engine.set_shuffle(shuffle);
        self.engine.set_queue(items, start, true);
        Ok(())
    }

    pub fn play_album(&self, album_id: i64, start: usize, shuffle: bool) -> Result<()> {
        let ids: Vec<i64> = self
            .library
            .album(album_id)?
            .tracks
            .iter()
            .map(|t| t.id)
            .collect();
        self.play_tracks_from(
            &ids,
            start,
            shuffle,
            PlaySource {
                kind: "album".into(),
                id: Some(album_id.to_string()),
            },
        )
    }

    /// Imports listening history from another player (Spotify's extended streaming history JSON,
    /// or a CSV of artist, title, album and time), so history mixes have something to go on.
    pub fn import_history(&self, text: &str) -> Result<cadenza_library::ImportReport> {
        let report = self.library.import_history(text)?;
        if report.added > 0 {
            self.syncer.sync_now();
            (self.scanner.emit)(ApiEvent::LibraryChanged);
        }
        Ok(report)
    }

    /// A track's audio features (tempo, key, energy, colour, original year), when known.
    pub fn track_features(&self, track_id: i64) -> Result<Option<cadenza_library::Features>> {
        Ok(self.library.features(track_id)?)
    }

    /// A song's listens, oldest first.
    pub fn listens(&self, track_id: i64) -> Result<Vec<cadenza_library::Listen>> {
        Ok(self.library.listens(track_id)?)
    }

    /// Where feature analysis has got to.
    pub fn features_status(&self) -> FeatureStatus {
        self.scanner.features.status()
    }

    /// Brings features up to date on this thread (tests and tools; the app does it in the
    /// background after scans).
    pub fn analyse_features_blocking(&self) {
        self.scanner.features.pass();
    }

    /// The UTC offset on this device now (minutes east), which listens record so their local
    /// time of day stays right after travelling. The UI says at start and when it changes.
    pub fn set_utc_offset(&self, minutes: i32) {
        self.syncer.set_utc_offset(minutes);
    }

    /// Plays the whole Songs list in its current order, starting at `index`.
    pub fn play_songs(
        &self,
        sort: SongSort,
        desc: bool,
        index: usize,
        shuffle: bool,
    ) -> Result<()> {
        let ids = self.library.song_ids(sort, desc)?;
        self.play_tracks(&ids, index, shuffle)
    }

    /// Every song's id in this order (for acting on rows chosen by position).
    pub fn song_ids(&self, sort: SongSort, desc: bool) -> Result<Vec<i64>> {
        Ok(self.library.song_ids(sort, desc)?)
    }

    pub fn play_next(&self, ids: &[i64]) -> Result<()> {
        self.engine.insert_next(self.items(ids)?);
        Ok(())
    }

    pub fn play_later(&self, ids: &[i64]) -> Result<()> {
        self.engine.append(self.items(ids)?);
        Ok(())
    }

    pub fn player(&self) -> PlayerState {
        self.engine.state()
    }

    /// Queue entries `offset..offset + limit` as track rows, in play order.
    pub fn queue_window(&self, offset: usize, limit: usize) -> Result<Vec<TrackRow>> {
        let ids = self.engine.queue_ids(offset, limit);
        Ok(self.library.tracks(&ids)?)
    }

    pub fn toggle(&self) {
        self.engine.toggle();
    }
    pub fn play(&self) {
        self.engine.play();
    }
    pub fn pause(&self) {
        self.engine.pause();
    }
    pub fn stop(&self) {
        self.engine.stop();
    }
    pub fn next(&self) {
        self.engine.next();
    }
    pub fn previous(&self) {
        self.engine.previous();
    }
    pub fn play_index(&self, index: usize) {
        self.engine.play_index(index);
    }
    pub fn seek(&self, position_ms: u64) {
        self.engine.seek(position_ms);
    }
    pub fn set_volume(&self, volume: f32) {
        self.engine.set_volume(volume);
    }

    // ---- casting ------------------------------------------------------------------------

    /// Cast devices found and what is playing where.
    pub fn cast_status(&self) -> CastStatus {
        self.cast.status()
    }

    /// Starts looking for Cast devices on the network (devices arrive as [`ApiEvent::Cast`]).
    pub fn cast_search(&self) -> CastStatus {
        self.cast.search()
    }

    /// Moves playback to a Cast device.
    pub fn cast_connect(&self, id: &str) -> Result<()> {
        self.cast.connect(id).map_err(Error::Other)
    }

    /// Brings playback back to this device, paused.
    pub fn cast_disconnect(&self) {
        self.cast.disconnect();
    }

    /// A Cast device found by the platform's own discovery (Android's NsdManager).
    pub fn cast_found(&self, device: CastDevice) {
        self.cast.platform_found(device);
    }

    pub fn cast_lost(&self, id: &str) {
        self.cast.platform_lost(id);
    }

    /// What the platform's own discovery is doing, for the Cast sheet's search details.
    pub fn cast_note(&self, note: &str) {
        self.cast.platform_note(note);
    }

    /// An artist's page: releases by type, top songs by plays, albums they appear on.
    pub fn artist_page(&self, name: &str) -> Result<ArtistPage> {
        Ok(self.library.artist_page(name)?)
    }

    /// Home shelves: recently played, recently added, most played.
    pub fn home(&self) -> Result<Home> {
        Ok(self.library.home()?)
    }

    pub fn album_letters(&self, sort: AlbumSort) -> Result<Vec<LetterStart>> {
        Ok(self.library.album_letters(sort)?)
    }

    pub fn song_letters(&self, sort: SongSort, desc: bool) -> Result<Vec<LetterStart>> {
        Ok(self.library.song_letters(sort, desc)?)
    }

    // ---- playlists ---------------------------------------------------------------------------

    pub fn playlists(&self) -> Result<Vec<Playlist>> {
        Ok(self.library.playlists()?)
    }

    // ---- auto mixes ---------------------------------------------------------------------

    /// Every mix with its editions (newest first), whether it's on and on Home now, and why it's
    /// hidden when it can't be made.
    pub fn mixes(&self) -> Result<Vec<MixInfo>> {
        self.mixer.list()
    }

    /// An edition with its tracks and reasons.
    pub fn mix_edition(&self, id: i64) -> Result<EditionDetail> {
        Ok(self.library.edition(id)?)
    }

    /// Makes a mix now: a fresh edition of a scheduled mix, or an on-demand one with `params`
    /// (Career Retrospective `{"artist": …}`, Steady Tempo `{"preset": "run", "minutes": 30}`,
    /// Common Thread `{"thread": …}`). The edition's id.
    pub fn make_mix(&self, mix_id: &str, params: Option<serde_json::Value>) -> Result<i64> {
        self.mixer.make(mix_id, params)
    }

    /// Makes every due mix now, on this thread (tests and tools; the app does it in the
    /// background). How many editions were made.
    pub fn make_due_mixes(&self) -> Result<usize> {
        self.mixer.run_due()
    }

    /// Pins an edition (kept when the next replaces it) or unpins it; on every device.
    pub fn pin_edition(&self, id: i64, pinned: bool) -> Result<()> {
        self.library.set_edition_pinned(id, pinned)?;
        let e = self.library.edition(id)?.edition;
        self.syncer.pin_edition(&e.mix_id, &e.period, pinned);
        (self.scanner.emit)(ApiEvent::MixesChanged);
        Ok(())
    }

    /// Saves an edition as a normal playlist.
    pub fn save_edition_copy(&self, id: i64, name: &str) -> Result<Playlist> {
        let detail = self.library.edition(id)?;
        let ids: Vec<i64> = detail
            .tracks
            .iter()
            .filter_map(|t| t.track.as_ref().map(|r| r.id))
            .collect();
        Ok(self.library.create_playlist(name, &ids)?)
    }

    /// Takes a track out of this edition only.
    pub fn remove_from_edition(&self, id: i64, pos: i64) -> Result<()> {
        self.library.remove_from_edition(id, pos)?;
        (self.scanner.emit)(ApiEvent::MixesChanged);
        Ok(())
    }

    /// "Never suggest in this mix" (or taken back); shapes the mix's next editions, on every
    /// device.
    pub fn never_in_mix(&self, mix_id: &str, track_id: i64, never: bool) -> Result<()> {
        let mix = cadenza_mixes::engine::base_id(mix_id);
        let hash = self
            .library
            .audio_hashes(&[track_id])?
            .into_iter()
            .next()
            .map(|(_, h)| h)
            .ok_or_else(|| Error::Other("no such song".into()))?;
        self.library.set_never_in_mix(mix, &hash, never)?;
        self.syncer.mix_feedback(mix, &hash, never);
        Ok(())
    }

    /// What's kept out of mixes (and shuffle).
    pub fn exclusions(&self) -> Result<Vec<Exclusion>> {
        Ok(self.library.exclusions()?)
    }

    /// Keeps something out of mixes or shuffle (`on`), or lets it back. A track is named by its
    /// id here (stored by audio hash, which is the same on every device).
    pub fn set_exclusion(&self, mut x: Exclusion, on: bool) -> Result<()> {
        if x.kind == "track"
            && let Ok(id) = x.value.parse::<i64>()
            && let Some((_, h)) = self.library.audio_hashes(&[id])?.into_iter().next()
        {
            x.value = h;
        }
        self.library.set_exclusion(&x, on)?;
        self.mixer.wake();
        Ok(())
    }

    /// The good Common Threads a song belongs to: (thread id, title), for its menu.
    pub fn common_threads(&self, track_id: i64) -> Result<Vec<(String, String)>> {
        let cfg = self.mixer.config();
        let snap = self.library.mix_snapshot(0, 0)?;
        let Some(i) = snap.tracks.iter().position(|t| t.id == track_id) else {
            return Ok(Vec::new());
        };
        Ok(cadenza_mixes::generators::theme::threads_of(&snap, &cfg, i))
    }

    pub fn mix_settings(&self) -> MixSettings {
        self.settings().mixes
    }

    /// Mixes on or off, tuned numbers, parameters.
    pub fn set_mix_settings(&self, mixes: MixSettings) -> Result<()> {
        let mut settings = self.settings();
        settings.mixes = mixes.clone();
        self.settings.save(&settings)?;
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        self.mixer.set_settings(mixes);
        if let Ok(mut c) = self.scanner.features.config.lock() {
            *c = self.mixer.config();
        }
        (self.scanner.emit)(ApiEvent::MixesChanged);
        Ok(())
    }

    /// Plays an edition (its listens record the mix as their source).
    pub fn play_edition(&self, id: i64, start: usize, shuffle: bool) -> Result<()> {
        let detail = self.library.edition(id)?;
        let ids: Vec<i64> = detail
            .tracks
            .iter()
            .filter_map(|t| t.track.as_ref().map(|r| r.id))
            .collect();
        self.play_tracks_from(
            &ids,
            start,
            shuffle,
            PlaySource {
                kind: "mix".into(),
                id: Some(detail.edition.mix_id),
            },
        )
    }

    pub fn playlist(&self, id: i64) -> Result<PlaylistDetail> {
        Ok(self.library.playlist(id)?)
    }

    pub fn create_playlist(&self, name: &str, track_ids: &[i64]) -> Result<Playlist> {
        Ok(self.library.create_playlist(name, track_ids)?)
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<()> {
        Ok(self.library.rename_playlist(id, name)?)
    }

    pub fn delete_playlist(&self, id: i64) -> Result<()> {
        Ok(self.library.delete_playlist(id)?)
    }

    pub fn add_to_playlist(&self, id: i64, track_ids: &[i64]) -> Result<()> {
        Ok(self.library.add_to_playlist(id, track_ids)?)
    }

    pub fn remove_from_playlist(&self, id: i64, item_ids: &[i64]) -> Result<()> {
        Ok(self.library.remove_from_playlist(id, item_ids)?)
    }

    pub fn move_in_playlist(&self, id: i64, item_id: i64, before: Option<i64>) -> Result<()> {
        Ok(self.library.move_in_playlist(id, item_id, before)?)
    }

    /// Today's Rediscover: mixes and albums from the owner's own library and listening.
    /// `offset_min` is the owner's time zone (minutes east of UTC), so days start at their
    /// midnight.
    pub fn rediscover(&self, offset_min: i32) -> Result<Rediscover> {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        Ok(self
            .library
            .rediscover(now, offset_min.clamp(-14 * 60, 14 * 60))?)
    }

    /// The track's lyrics (sidecar `.lrc`, else embedded), if any.
    pub fn lyrics(&self, track_id: i64) -> Result<Option<Lyrics>> {
        Ok(self.library.lyrics(track_id)?)
    }

    /// Dominant colours of an artwork, most prominent first (up to four).
    pub fn artwork_palette(&self, hash: &str) -> Result<Vec<[u8; 3]>> {
        Ok(self.library.artwork_palette(hash)?)
    }

    // ---- outputs --------------------------------------------------------------------------

    /// Lists outputs afresh (devices come and go).
    pub fn outputs(&self) -> Outputs {
        let settings = self.settings();
        Outputs {
            devices: cadenza_engine::output::devices(),
            current: settings.output_device,
            dop: settings.dop_devices,
        }
    }

    /// Switches to output `id` (playback continues there) and remembers the choice.
    pub fn set_output(&self, id: &str) -> Result<()> {
        self.change_output(|s| s.output_device = id.to_owned())
    }

    /// Turns DSD over DoP on or off for device `id`.
    pub fn set_dop(&self, id: &str, on: bool) -> Result<()> {
        self.change_output(|s| {
            s.dop_devices.retain(|d| d != id);
            if on {
                s.dop_devices.push(id.to_owned());
            }
        })
    }

    fn change_output(&self, change: impl FnOnce(&mut Settings)) -> Result<()> {
        let mut settings = self.settings();
        change(&mut settings);
        self.settings.save(&settings)?;
        self.engine.set_output(backend_for(&settings));
        self.engine.set_dsp(settings.current_dsp());
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        Ok(())
    }

    // ---- DSP ------------------------------------------------------------------------------

    /// The DSP profile of the current output device.
    pub fn dsp(&self) -> DspSettings {
        self.settings().current_dsp()
    }

    /// Replaces the current output device's DSP profile; heard at once.
    pub fn set_dsp(&self, dsp: DspSettings) -> Result<()> {
        let mut settings = self.settings();
        settings
            .dsp
            .insert(settings.output_device.clone(), dsp.clone());
        self.settings.save(&settings)?;
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        self.engine.set_dsp(dsp);
        Ok(())
    }

    /// Reads an AutoEq `ParametricEQ.txt` (the caller applies it with [`Self::set_dsp`]).
    pub fn import_autoeq(&self, path: &Path) -> Result<ImportedEq> {
        let text = std::fs::read_to_string(path)
            .map_err(|e| Error::Other(format!("{}: {e}", path.display())))?;
        cadenza_engine::dsp::parse_autoeq(&text).map_err(Error::Other)
    }

    /// The EQ's response in dB at `freqs`, for drawing it.
    pub fn eq_curve(&self, preamp_db: f64, bands: &[EqBand], freqs: &[f64]) -> Vec<f64> {
        cadenza_engine::dsp::eq_curve(preamp_db, bands, freqs)
    }

    // ---- ReplayGain ---------------------------------------------------------------------

    pub fn replay_gain(&self) -> ReplayGainSettings {
        self.settings().replay_gain
    }

    /// Applies at once (the current track restarts in place). Turning ReplayGain on also starts
    /// measuring tracks that have no ReplayGain tags.
    pub fn set_replay_gain(&self, rg: ReplayGainSettings) -> Result<()> {
        let mut settings = self.settings();
        settings.replay_gain = rg;
        self.settings.save(&settings)?;
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        self.engine.set_replay_gain(rg);
        let on = rg.mode != ReplayGainMode::Off;
        self.analyzer.auto.store(on, Ordering::Release);
        if on {
            self.analyzer.start();
        }
        Ok(())
    }

    /// Starts or stops feeding the visualizer.
    pub fn set_visualizer(&self, on: bool) {
        self.engine.set_visualizer(on);
    }

    /// The playing audio's levels in `bands` bands, 0 to 1 (empty when there is nothing).
    pub fn spectrum(&self, bands: usize) -> Vec<f32> {
        self.engine.spectrum(bands)
    }

    /// Crossfade length in seconds (0: off).
    pub fn set_crossfade(&self, seconds: f64) -> Result<()> {
        let seconds = seconds.clamp(0.0, 12.0);
        let mut settings = self.settings();
        settings.crossfade_s = seconds;
        self.settings.save(&settings)?;
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        self.engine.set_crossfade(seconds);
        Ok(())
    }

    pub fn set_appearance(&self, appearance: Appearance) -> Result<()> {
        if appearance.look.to_string().len() > 256 * 1024 {
            return Err(Error::Other("the look settings are too large".into()));
        }
        let mut settings = self.settings();
        settings.appearance = appearance;
        self.settings.save(&settings)?;
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        Ok(())
    }

    /// The owner's saved themes (built-in ones live in the UI).
    pub fn themes(&self) -> Vec<SavedTheme> {
        self.themes.list()
    }

    /// Saves a theme from the editor: replacing `id`, or as a new theme.
    pub fn save_theme(&self, id: Option<&str>, theme: &serde_json::Value) -> Result<SavedTheme> {
        self.themes.save(id, theme)
    }

    /// Adds a theme from a theme file's text.
    pub fn import_theme(&self, text: &str) -> Result<SavedTheme> {
        self.themes.import(text)
    }

    pub fn delete_theme(&self, id: &str) -> Result<()> {
        self.themes.delete(id)
    }

    /// Writes a theme to `path` as a file to share.
    pub fn export_theme(&self, theme: &serde_json::Value, path: &Path) -> Result<()> {
        themes::export(theme, path)
    }

    /// Tracks' tags as their files hold them now, for the tag editor.
    pub fn track_tags(&self, ids: &[i64]) -> Result<Vec<TrackTags>> {
        self.editor.tags(ids)
    }

    /// Writes tag changes to files in the background (see [`ApiEvent::EditProgress`] and
    /// [`ApiEvent::EditFinished`]); returns the batch id, for undo.
    pub fn edit_tracks(&self, edits: Vec<TrackEdit>, description: &str) -> Result<i64> {
        self.editor
            .start(edits, description, self.settings().tag_backups)
    }

    pub fn edit_status(&self) -> EditStatus {
        self.editor.status()
    }

    /// Stops after the file being written; files already written stay changed.
    pub fn cancel_edit(&self) {
        self.editor.cancel();
    }

    pub fn edit_history(&self, limit: i64) -> Result<Vec<EditBatch>> {
        Ok(self.library.edit_batches(limit)?)
    }

    pub fn edit_changes(&self, batch: i64) -> Result<Vec<EditChange>> {
        Ok(self.library.edit_changes(batch)?)
    }

    /// Writes back the values a batch replaced, where the files still hold what it wrote.
    pub fn undo_edit(&self, batch: i64) -> Result<i64> {
        self.editor.undo(batch, self.settings().tag_backups)
    }

    /// Reads an image file into the artwork cache, for a picture edit ([`PictureEdit`]).
    pub fn import_artwork(&self, path: &Path) -> Result<cadenza_library::StoredArt> {
        self.editor.import(path)
    }

    /// Saves a track's front cover as cover.jpg (or .png) in its folder.
    pub fn save_cover_to_folder(&self, track_id: i64) -> Result<PathBuf> {
        self.editor.save_cover(track_id)
    }

    /// Where the organiser would move each track's file (`pattern`: see the organiser docs).
    pub fn preview_organise(&self, ids: &[i64], pattern: &str) -> Result<Vec<RenamePlan>> {
        self.editor.preview_organise(ids, pattern)
    }

    /// Moves the tracks' files to the paths `pattern` gives, in the background; undoable.
    pub fn organise(&self, ids: &[i64], pattern: &str) -> Result<i64> {
        self.editor.organise(ids, pattern)
    }

    /// Keep a copy of each file in the data folder before its tags are changed.
    pub fn set_tag_backups(&self, on: bool) -> Result<()> {
        let mut settings = self.settings();
        settings.tag_backups = on;
        self.settings.save(&settings)?;
        self.syncer.backups.store(on, Ordering::Release);
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        Ok(())
    }

    pub fn loudness_status(&self) -> LoudnessStatus {
        self.analyzer.status()
    }

    /// Measures every track without ReplayGain, in the background.
    pub fn analyze_loudness(&self) {
        self.analyzer.start();
    }

    /// Problems met while starting, such as settings that couldn't be read; empty normally.
    pub fn startup_problems(&self) -> Vec<String> {
        self.startup_problems.clone()
    }

    pub fn settings(&self) -> Settings {
        self.current.lock().map(|s| s.clone()).unwrap_or_default()
    }
    pub fn remove_from_queue(&self, index: usize) {
        self.engine.remove(index);
    }
    pub fn move_in_queue(&self, from: usize, to: usize) {
        self.engine.move_item(from, to);
    }
    pub fn clear_upcoming(&self) {
        self.engine.clear_upcoming();
    }
    pub fn set_repeat(&self, repeat: Repeat) {
        self.engine.set_repeat(repeat);
    }
    pub fn set_shuffle(&self, on: bool) {
        self.engine.set_shuffle(on);
    }

    // ---- favourites and trash -----------------------------------------------------------

    pub fn set_favourite(&self, ids: &[i64], on: bool) -> Result<()> {
        self.library.set_favourite(ids, on)?;
        self.syncer.favourites(ids, on);
        (self.scanner.emit)(ApiEvent::LibraryChanged);
        Ok(())
    }

    /// Moves songs' files to the trash (kept 30 days); with sync on, other devices' copies too.
    pub fn trash(&self, ids: &[i64]) -> Result<Vec<TrashItem>> {
        let items = self.library.trash(ids)?;
        self.syncer
            .trash(items.iter().map(|i| i.audio_hash.clone()).collect(), true);
        (self.scanner.emit)(ApiEvent::LibraryChanged);
        Ok(items)
    }

    pub fn trash_items(&self) -> Result<Vec<TrashItem>> {
        Ok(self.library.trash_items()?)
    }

    /// Puts a trashed song back where it was; with sync on, on other devices too.
    pub fn restore(&self, id: i64) -> Result<()> {
        let hash = self
            .library
            .trash_items()?
            .into_iter()
            .find(|t| t.id == id)
            .map(|t| t.audio_hash);
        self.library.restore(id)?;
        if let Some(h) = hash {
            self.syncer.trash(vec![h], false);
        }
        self.scanner.request();
        Ok(())
    }

    /// Deletes a trashed song's files now instead of after 30 days. Only on this device: other
    /// devices keep theirs in their trash until their own 30 days are up.
    pub fn purge(&self, id: i64) -> Result<()> {
        Ok(self.library.purge(id)?)
    }

    pub fn empty_trash(&self) -> Result<()> {
        for item in self.library.trash_items()? {
            self.library.purge(item.id)?;
        }
        Ok(())
    }

    // ---- sync ---------------------------------------------------------------------------

    pub fn sync_status(&self) -> SyncStatus {
        self.syncer.status()
    }

    /// Changes this device's sync settings (name, sharing, typed addresses).
    pub fn set_sync_settings(&self, settings: SyncSettings) -> Result<SyncStatus> {
        self.syncer.set_settings(settings)
    }

    /// Starts syncing: a new library with this device in it, whose pairing code other devices
    /// on the same Wi-Fi use to join.
    pub fn sync_start(&self) -> Result<SyncStatus> {
        self.syncer.start_library()
    }

    /// Joins the library of another device, given its id (from [`sync_nearby`](Self::sync_nearby))
    /// or address, and the pairing code it shows.
    pub fn sync_join(&self, device: &str, code: &str) -> Result<SyncStatus> {
        self.syncer.join_library(device, code)
    }

    /// Stops syncing and leaves the library; music and edits here stay as they are.
    pub fn sync_leave(&self) -> Result<SyncStatus> {
        self.syncer.leave_library()
    }

    /// Other Cadenza devices on this network.
    pub fn sync_nearby(&self) -> Vec<NearbyDevice> {
        self.syncer.nearby()
    }

    /// Syncs soon, in the background.
    pub fn sync_now(&self) {
        self.syncer.sync_now();
    }

    /// Syncs on this thread and returns when done (tests, and shells that schedule their own
    /// background work, like Android's WorkManager).
    pub fn sync_blocking(&self) -> SyncStatus {
        self.syncer.round();
        self.syncer.status()
    }

    /// Moves what's playing here to another paired device: it plays this queue from this song
    /// and position, and this device pauses. It takes effect when that device's sync picks it
    /// up (it's poked, so normally within seconds).
    pub fn remote_play_on(&self, device_id: &str) -> Result<()> {
        let state = self.engine.state();
        let index = state
            .index
            .ok_or_else(|| Error::Other("Nothing is playing".into()))?;
        let queue = self.engine.queue_ids(0, usize::MAX);
        let hashes: std::collections::HashMap<i64, String> =
            self.library.audio_hashes(&queue)?.into_iter().collect();
        let mut list = Vec::new();
        let mut at = 0;
        for (i, id) in queue.iter().enumerate() {
            if let Some(h) = hashes.get(id) {
                if i == index {
                    at = list.len();
                }
                list.push(h.clone());
            }
        }
        if list.is_empty() {
            return Err(Error::Other("Nothing to send".into()));
        }
        self.syncer.send_remote(
            device_id,
            sync::RemoteWire::Play {
                queue: list,
                index: at,
                position_ms: state.position_ms,
            },
        )?;
        self.engine.pause();
        Ok(())
    }

    /// Pauses another paired device.
    pub fn remote_pause(&self, device_id: &str) -> Result<()> {
        self.syncer.send_remote(device_id, sync::RemoteWire::Pause)
    }

    /// Resumes another paired device.
    pub fn remote_resume(&self, device_id: &str) -> Result<()> {
        self.syncer.send_remote(device_id, sync::RemoteWire::Resume)
    }

    /// Plays what another device was playing, from where it got to.
    pub fn continue_from(&self, device_id: &str) -> Result<()> {
        let r = self.syncer.resume(device_id)?;
        self.play_tracks(&r.ids, r.index, false)?;
        if r.position_ms > 0 {
            self.engine.seek(r.position_ms);
        }
        Ok(())
    }

    pub fn sync_conflicts(&self) -> Vec<SyncConflict> {
        self.syncer.conflicts()
    }

    pub fn resolve_conflict(
        &self,
        audio_hash: &str,
        field: &str,
        values: Vec<String>,
    ) -> Result<()> {
        self.syncer.resolve(audio_hash, field, values)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn build_info_reports_this_crate_version() {
        let info = build_info();
        assert_eq!(info.version, env!("CARGO_PKG_VERSION"));
        assert_eq!(info.target_os, std::env::consts::OS);
    }
}
