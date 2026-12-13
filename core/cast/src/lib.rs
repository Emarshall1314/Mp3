//! Casting to Chromecast and other Google Cast devices, from every platform the app runs on.
//!
//! - [`discovery`]: finds devices with mDNS.
//! - [`session`]: speaks the Cast protocol to one device and runs Google's Default Media Receiver
//!   on it.
//! - [`server`]: the HTTP server the device fetches music and artwork from.
//!
//! The player stays in charge of the queue: [`Caster`] hands it a [`CastTarget`] when a device
//! is ready, and passes the device's progress back to it.

mod discovery;
pub mod proto;
pub mod server;
mod session;

use std::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

use cadenza_engine::{CastTarget, QueueItem, Remote};
use crossbeam_channel::{Sender, unbounded};
use serde::Serialize;

use session::{Cmd, Note, Prepared};

/// A Cast device on the network.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Device {
    pub id: String,
    pub name: String,
    /// e.g. "Chromecast", "Google Nest Mini" (may be empty).
    pub model: String,
    #[serde(skip)]
    pub addr: SocketAddr,
}

/// Everything the UI shows about casting.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CastStatus {
    /// Devices found so far (searching starts with [`Caster::search`]).
    pub devices: Vec<Device>,
    pub searching: bool,
    /// The device being connected to, and the one playing.
    pub connecting: Option<Device>,
    pub connected: Option<Device>,
    /// Why the last connection failed or ended, for the UI to say.
    pub error: Option<String>,
}

/// What a Cast device shows for a track.
#[derive(Debug, Clone, Default)]
pub struct TrackInfo {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// An artwork image file.
    pub art: Option<PathBuf>,
}

pub type Describe = Arc<dyn Fn(i64) -> Option<TrackInfo> + Send + Sync>;

struct Session {
    device: Device,
    tx: Sender<Cmd>,
    ready: bool,
}

struct Inner {
    remote: Remote,
    describe: Describe,
    on_status: Box<dyn Fn(CastStatus) + Send + Sync>,
    discovery: Mutex<Option<discovery::Discovery>>,
    server: Mutex<Option<Arc<server::Server>>>,
    session: Mutex<Option<Session>>,
    error: Mutex<Option<String>>,
    /// Counts sessions, so notes from an old one are ignored.
    generation: AtomicU64,
}

/// Casting for the whole app: one device at a time.
pub struct Caster {
    inner: Arc<Inner>,
}

impl std::fmt::Debug for Caster {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Caster").finish_non_exhaustive()
    }
}

/// The player's handle on a connected device.
struct Link {
    tx: Sender<Cmd>,
}

impl CastTarget for Link {
    fn load(&mut self, item: &QueueItem, duration_ms: u64, offset_ms: u64, play: bool) {
        let _ = self.tx.send(Cmd::Load {
            item: item.clone(),
            duration_ms,
            offset_ms,
            play,
        });
    }
    fn set_paused(&mut self, paused: bool) {
        let _ = self.tx.send(Cmd::Paused(paused));
    }
    fn seek(&mut self, position_ms: u64) {
        let _ = self.tx.send(Cmd::Seek(position_ms));
    }
    fn stop(&mut self) {
        let _ = self.tx.send(Cmd::Stop);
    }
    fn set_volume(&mut self, volume: f32) {
        let _ = self.tx.send(Cmd::Volume(volume));
    }
}

impl Caster {
    /// `describe` gives a track's title, artist, album and artwork for the device's screen;
    /// `on_status` hears every change to [`CastStatus`].
    pub fn new(
        remote: Remote,
        describe: Describe,
        on_status: impl Fn(CastStatus) + Send + Sync + 'static,
    ) -> Self {
        Self {
            inner: Arc::new(Inner {
                remote,
                describe,
                on_status: Box::new(on_status),
                discovery: Mutex::new(None),
                server: Mutex::new(None),
                session: Mutex::new(None),
                error: Mutex::new(None),
                generation: AtomicU64::new(0),
            }),
        }
    }

    pub fn status(&self) -> CastStatus {
        self.inner.status()
    }

    /// Starts looking for devices (it carries on in the background); returns what's known now.
    pub fn search(&self) -> CastStatus {
        if let Ok(mut d) = self.inner.discovery.lock()
            && d.is_none()
        {
            let weak = Arc::downgrade(&self.inner);
            match discovery::Discovery::start(move || {
                if let Some(inner) = weak.upgrade() {
                    inner.publish();
                }
            }) {
                Ok(found) => *d = Some(found),
                Err(e) => {
                    if let Ok(mut err) = self.inner.error.lock() {
                        *err = Some(format!("Couldn't look for devices ({e})"));
                    }
                }
            }
        }
        self.status()
    }

    /// Connects to a device found by [`search`](Self::search); playback moves there once it's
    /// ready. Connecting to another device first leaves the current one.
    pub fn connect(&self, id: &str) -> Result<(), String> {
        let device = self
            .inner
            .devices()
            .into_iter()
            .find(|d| d.id == id)
            .ok_or("That device is no longer on the network")?;
        let server = self.inner.server()?;
        let host = server::local_ip_towards(device.addr)
            .map_err(|e| format!("Couldn't reach the device ({e})"))?;
        self.stop_session();
        let generation = self.inner.generation.fetch_add(1, Ordering::AcqRel) + 1;
        let (tx, rx) = unbounded();
        if let Ok(mut s) = self.inner.session.lock() {
            *s = Some(Session {
                device: device.clone(),
                tx,
                ready: false,
            });
        }
        if let Ok(mut e) = self.inner.error.lock() {
            *e = None;
        }
        let describe = Arc::clone(&self.inner.describe);
        let prepare: session::Prepare = Arc::new(move |item: &QueueItem, force_wav: bool| {
            let info = describe(item.track_id).unwrap_or_default();
            let delivery = if force_wav {
                server::Delivery::Wav
            } else {
                server::delivery(item)
            };
            let wav = delivery == server::Delivery::Wav;
            Prepared {
                offer: server.offer(host, item, delivery, info.art),
                title: info.title,
                artist: info.artist,
                album: info.album,
                wav,
            }
        });
        let weak = Arc::downgrade(&self.inner);
        let addr = device.addr;
        std::thread::Builder::new()
            .name("cadenza-cast".into())
            .spawn(move || {
                session::run(addr, rx, prepare, |note| note_from(&weak, generation, note));
            })
            .map_err(|e| e.to_string())?;
        self.inner.publish();
        Ok(())
    }

    /// Stops casting: the device's player closes and playback comes back here, paused.
    pub fn disconnect(&self) {
        self.stop_session();
        self.inner.publish();
    }

    fn stop_session(&self) {
        let old = self.inner.session.lock().ok().and_then(|mut s| s.take());
        if let Some(old) = old {
            self.inner.generation.fetch_add(1, Ordering::AcqRel);
            let _ = old.tx.send(Cmd::Close);
            if old.ready {
                self.inner.remote.set_cast(None, 0.0);
            }
        }
    }
}

impl Drop for Caster {
    fn drop(&mut self) {
        if let Some(s) = self.inner.session.lock().ok().and_then(|mut s| s.take()) {
            let _ = s.tx.send(Cmd::Close);
        }
    }
}

fn note_from(weak: &Weak<Inner>, generation: u64, note: Note) {
    let Some(inner) = weak.upgrade() else {
        return;
    };
    if inner.generation.load(Ordering::Acquire) != generation {
        return;
    }
    let remote = &inner.remote;
    match note {
        Note::Ready { volume } => {
            let tx = inner.session.lock().ok().and_then(|mut s| {
                let s = s.as_mut()?;
                s.ready = true;
                Some(s.tx.clone())
            });
            if let Some(tx) = tx {
                remote.set_cast(Some(Box::new(Link { tx })), volume);
            }
            inner.publish();
        }
        Note::Progress {
            track_id,
            position_ms,
            playback,
        } => remote.cast_progress(track_id, position_ms, playback),
        Note::Ended { track_id, .. } => remote.cast_ended(track_id),
        Note::Volume(v) => remote.cast_volume(v),
        Note::Closed { error } => {
            let was_ready = inner
                .session
                .lock()
                .ok()
                .and_then(|mut s| s.take())
                .is_some_and(|s| s.ready);
            if was_ready {
                remote.set_cast(None, 0.0);
            }
            if let Ok(mut e) = inner.error.lock() {
                *e = error;
            }
            inner.publish();
        }
    }
}

impl Inner {
    fn devices(&self) -> Vec<Device> {
        self.discovery
            .lock()
            .ok()
            .and_then(|d| d.as_ref().map(|d| d.devices()))
            .unwrap_or_default()
    }

    fn server(&self) -> Result<Arc<server::Server>, String> {
        let mut s = self.server.lock().map_err(|e| e.to_string())?;
        if let Some(s) = s.as_ref() {
            return Ok(Arc::clone(s));
        }
        let started = Arc::new(
            server::Server::start().map_err(|e| format!("Couldn't start sharing music ({e})"))?,
        );
        *s = Some(Arc::clone(&started));
        Ok(started)
    }

    fn status(&self) -> CastStatus {
        let (connecting, connected) = self
            .session
            .lock()
            .ok()
            .and_then(|s| {
                s.as_ref().map(|s| {
                    if s.ready {
                        (None, Some(s.device.clone()))
                    } else {
                        (Some(s.device.clone()), None)
                    }
                })
            })
            .unwrap_or((None, None));
        CastStatus {
            devices: self.devices(),
            searching: self.discovery.lock().is_ok_and(|d| d.is_some()),
            connecting,
            connected,
            error: self.error.lock().ok().and_then(|e| e.clone()),
        }
    }

    fn publish(&self) {
        (self.on_status)(self.status());
    }
}
