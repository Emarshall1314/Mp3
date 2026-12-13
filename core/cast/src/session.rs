//! One connection to a Cast device: TLS to port 8009, the Default Media Receiver launched on it,
//! and media commands to that receiver. Runs on its own thread; the player talks to it through
//! [`Cmd`] and hears back through [`Note`].

use std::collections::{HashMap, HashSet};
use std::io::{self, Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cadenza_engine::{CastPlayback, QueueItem};
use crossbeam_channel::{Receiver, TryRecvError};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use serde_json::{Value, json};

use crate::proto::{Message, Reader};
use crate::server::{Offer, track_in_url};

/// Google's Default Media Receiver: plays a URL with title, artist and artwork on the screen.
const MEDIA_RECEIVER: &str = "CC1AD845";
const NS_CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const NS_HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const NS_RECEIVER: &str = "urn:x-cast:com.google.cast.receiver";
const NS_MEDIA: &str = "urn:x-cast:com.google.cast.media";
const SENDER: &str = "sender-0";
const PLATFORM: &str = "receiver-0";

/// What the player asks of the device.
#[derive(Debug)]
pub(crate) enum Cmd {
    Load {
        item: QueueItem,
        duration_ms: u64,
        offset_ms: u64,
        play: bool,
    },
    Paused(bool),
    Seek(u64),
    Stop,
    Volume(f32),
    /// Stop casting: close the receiver app on the device and disconnect.
    Close,
}

/// What the device tells the player.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Note {
    Ready {
        volume: f32,
    },
    Progress {
        track_id: i64,
        position_ms: u64,
        playback: CastPlayback,
    },
    Ended {
        track_id: i64,
        error: Option<String>,
    },
    Volume(f32),
    Closed {
        error: Option<String>,
    },
}

/// A track ready to send: where the device fetches it and what it shows.
#[derive(Debug, Clone)]
pub(crate) struct Prepared {
    pub offer: Offer,
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Sent as decoded WAV (no further fallback if the device refuses it).
    pub wav: bool,
}

/// Makes a track available to the device; `true` forces WAV.
pub(crate) type Prepare = Arc<dyn Fn(&QueueItem, bool) -> Prepared + Send + Sync>;

/// Cast devices present self-signed certificates, so there is nothing to verify them against.
/// The connection is still encrypted; only devices on the local network are reached.
#[derive(Debug)]
struct AnyCertificate(Arc<rustls::crypto::CryptoProvider>);

impl ServerCertVerifier for AnyCertificate {
    fn verify_server_cert(
        &self,
        _: &CertificateDer<'_>,
        _: &[CertificateDer<'_>],
        _: &ServerName<'_>,
        _: &[u8],
        _: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }
    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls12_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }
    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        rustls::crypto::verify_tls13_signature(
            message,
            cert,
            dss,
            &self.0.signature_verification_algorithms,
        )
    }
    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

type Tls = StreamOwned<ClientConnection, TcpStream>;

fn connect(addr: SocketAddr) -> io::Result<Tls> {
    let tcp = TcpStream::connect_timeout(&addr, Duration::from_secs(5))?;
    tcp.set_nodelay(true)?;
    tcp.set_read_timeout(Some(Duration::from_secs(5)))?;
    tcp.set_write_timeout(Some(Duration::from_secs(5)))?;
    // Cast devices don't offer post-quantum key exchange, the only thing ring's provider lacks.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let config = ClientConfig::builder_with_provider(Arc::clone(&provider))
        .with_safe_default_protocol_versions()
        .map_err(io::Error::other)?
        .dangerous()
        .with_custom_certificate_verifier(Arc::new(AnyCertificate(provider)))
        .with_no_client_auth();
    let name = ServerName::IpAddress(addr.ip().into());
    let conn = ClientConnection::new(Arc::new(config), name).map_err(io::Error::other)?;
    let mut tls = StreamOwned::new(conn, tcp);
    while tls.conn.is_handshaking() {
        tls.conn.complete_io(&mut tls.sock)?;
    }
    tls.sock.set_read_timeout(Some(Duration::from_millis(40)))?;
    Ok(tls)
}

/// The protocol, apart from the socket (so tests can drive it with messages).
pub(crate) struct Machine {
    prepare: Prepare,
    out: Vec<Message>,
    notes: Vec<Note>,
    request: i64,
    transport: Option<String>,
    app_session: Option<String>,
    launched: bool,
    ready: bool,
    volume: Option<f32>,
    /// The media session the receiver is playing, and which track each one is.
    media_session: Option<i64>,
    tracks: HashMap<i64, i64>,
    /// Media sessions whose end was already reported.
    ended: HashSet<i64>,
    /// LOAD request ids, by track.
    loads: HashMap<i64, i64>,
    /// The last load, for retrying as WAV.
    last: Option<(Cmd, bool)>,
    /// Commands that came before the receiver was ready.
    waiting: Vec<Cmd>,
    pub(crate) closed: bool,
}

impl Machine {
    pub(crate) fn new(prepare: Prepare) -> Self {
        let mut m = Self {
            prepare,
            out: Vec::new(),
            notes: Vec::new(),
            request: 0,
            transport: None,
            app_session: None,
            launched: false,
            ready: false,
            volume: None,
            media_session: None,
            tracks: HashMap::new(),
            ended: HashSet::new(),
            loads: HashMap::new(),
            last: None,
            waiting: Vec::new(),
            closed: false,
        };
        m.send(PLATFORM, NS_CONNECTION, json!({"type": "CONNECT"}));
        m.request_json(PLATFORM, NS_RECEIVER, json!({"type": "GET_STATUS"}));
        m
    }

    pub(crate) fn take_out(&mut self) -> Vec<Message> {
        std::mem::take(&mut self.out)
    }

    pub(crate) fn take_notes(&mut self) -> Vec<Note> {
        std::mem::take(&mut self.notes)
    }

    fn send(&mut self, to: &str, ns: &str, payload: Value) {
        self.out
            .push(Message::new(SENDER, to, ns, &payload.to_string()));
    }

    fn request_json(&mut self, to: &str, ns: &str, mut payload: Value) -> i64 {
        self.request += 1;
        payload["requestId"] = json!(self.request);
        self.send(to, ns, payload);
        self.request
    }

    fn media(&mut self, mut payload: Value) -> Option<i64> {
        let transport = self.transport.clone()?;
        if let Some(ms) = self.media_session {
            payload["mediaSessionId"] = json!(ms);
        }
        Some(self.request_json(&transport, NS_MEDIA, payload))
    }

    pub(crate) fn heartbeat(&mut self) {
        self.send(PLATFORM, NS_HEARTBEAT, json!({"type": "PING"}));
    }

    pub(crate) fn poll_status(&mut self) {
        if self.media_session.is_some() {
            self.media(json!({"type": "GET_STATUS"}));
        }
    }

    pub(crate) fn command(&mut self, cmd: Cmd) {
        if !self.ready && !matches!(cmd, Cmd::Close) {
            self.waiting.push(cmd);
            return;
        }
        match cmd {
            Cmd::Load { .. } => self.load(cmd, false),
            Cmd::Paused(paused) => {
                if self.media_session.is_some() {
                    self.media(json!({"type": if paused { "PAUSE" } else { "PLAY" }}));
                }
            }
            Cmd::Seek(ms) => {
                if self.media_session.is_some() {
                    self.media(json!({"type": "SEEK", "currentTime": ms as f64 / 1000.0}));
                }
            }
            Cmd::Stop => {
                if self.media_session.is_some() {
                    self.media(json!({"type": "STOP"}));
                    self.media_session = None;
                }
                self.last = None;
            }
            Cmd::Volume(v) => {
                self.request_json(
                    PLATFORM,
                    NS_RECEIVER,
                    json!({"type": "SET_VOLUME", "volume": {"level": v.clamp(0.0, 1.0)}}),
                );
            }
            Cmd::Close => {
                if let Some(id) = self.app_session.clone() {
                    self.request_json(
                        PLATFORM,
                        NS_RECEIVER,
                        json!({"type": "STOP", "sessionId": id}),
                    );
                }
                self.send(PLATFORM, NS_CONNECTION, json!({"type": "CLOSE"}));
                self.close(None);
            }
        }
    }

    fn load(&mut self, cmd: Cmd, force_wav: bool) {
        let Cmd::Load {
            ref item,
            duration_ms,
            offset_ms,
            play,
        } = cmd
        else {
            return;
        };
        let p = (self.prepare)(item, force_wav);
        let mut metadata = json!({
            "metadataType": 3,
            "title": p.title,
            "artist": p.artist,
            "albumName": p.album,
        });
        if let Some(art) = &p.offer.art {
            metadata["images"] = json!([{"url": art}]);
        }
        let mut media = json!({
            "contentId": p.offer.url,
            "contentUrl": p.offer.url,
            "contentType": p.offer.content_type,
            "streamType": "BUFFERED",
            "metadata": metadata,
        });
        if duration_ms > 0 {
            media["duration"] = json!(duration_ms as f64 / 1000.0);
        }
        let Some(transport) = self.transport.clone() else {
            return;
        };
        let id = self.request_json(
            &transport,
            NS_MEDIA,
            json!({
                "type": "LOAD",
                "media": media,
                "autoplay": play,
                "currentTime": offset_ms as f64 / 1000.0,
            }),
        );
        self.loads.insert(id, item.track_id);
        self.last = Some((cmd, p.wav));
    }

    /// A load failed: try once more as WAV, or tell the player to move on.
    fn failed(&mut self, track_id: i64, why: &str) {
        let retry = matches!(&self.last, Some((Cmd::Load { item, .. }, false)) if item.track_id == track_id);
        if retry && let Some((cmd, _)) = self.last.take() {
            self.load(cmd, true);
            return;
        }
        self.notes.push(Note::Ended {
            track_id,
            error: Some(why.to_owned()),
        });
    }

    fn close(&mut self, error: Option<String>) {
        if !self.closed {
            self.closed = true;
            self.notes.push(Note::Closed { error });
        }
    }

    pub(crate) fn receive(&mut self, msg: &Message) {
        let Ok(p) = serde_json::from_str::<Value>(&msg.payload) else {
            return;
        };
        let kind = p["type"].as_str().unwrap_or("");
        match (msg.namespace.as_str(), kind) {
            (NS_HEARTBEAT, "PING") => {
                self.send(&msg.source, NS_HEARTBEAT, json!({"type": "PONG"}));
            }
            (NS_CONNECTION, "CLOSE") => {
                if msg.source == PLATFORM || Some(&msg.source) == self.transport.as_ref() {
                    self.close(None);
                }
            }
            (NS_RECEIVER, "RECEIVER_STATUS") => self.receiver_status(&p["status"]),
            (NS_RECEIVER, "LAUNCH_ERROR") => {
                self.close(Some("The device wouldn't start its player".into()));
            }
            (NS_MEDIA, "MEDIA_STATUS") => {
                if let Some(list) = p["status"].as_array() {
                    for s in list {
                        self.media_status(s);
                    }
                }
            }
            (NS_MEDIA, "LOAD_FAILED" | "INVALID_REQUEST" | "LOAD_CANCELLED") => {
                let id = p["requestId"].as_i64().unwrap_or(-1);
                if let Some(track) = self.loads.remove(&id)
                    && kind != "LOAD_CANCELLED"
                {
                    self.failed(track, "The device couldn't play this song");
                }
            }
            _ => {}
        }
    }

    fn receiver_status(&mut self, status: &Value) {
        if let Some(level) = status["volume"]["level"].as_f64() {
            let level = level as f32;
            if self.ready && self.volume != Some(level) {
                self.notes.push(Note::Volume(level));
            }
            self.volume = Some(level);
        }
        let app = status["applications"]
            .as_array()
            .and_then(|apps| apps.iter().find(|a| a["appId"] == MEDIA_RECEIVER));
        match (app, &self.transport) {
            (Some(app), None) => {
                let Some(transport) = app["transportId"].as_str().map(str::to_owned) else {
                    return;
                };
                self.app_session = app["sessionId"].as_str().map(str::to_owned);
                self.send(&transport, NS_CONNECTION, json!({"type": "CONNECT"}));
                self.transport = Some(transport.clone());
                self.request_json(&transport, NS_MEDIA, json!({"type": "GET_STATUS"}));
                self.ready = true;
                self.notes.push(Note::Ready {
                    volume: self.volume.unwrap_or(1.0),
                });
                for cmd in std::mem::take(&mut self.waiting) {
                    self.command(cmd);
                }
            }
            (None, None) if !self.launched => {
                self.launched = true;
                self.request_json(
                    PLATFORM,
                    NS_RECEIVER,
                    json!({"type": "LAUNCH", "appId": MEDIA_RECEIVER}),
                );
            }
            (None, Some(_)) => {
                // Someone started something else on the device, or closed the player.
                self.close(None);
            }
            _ => {}
        }
    }

    fn media_status(&mut self, s: &Value) {
        let Some(ms) = s["mediaSessionId"].as_i64() else {
            return;
        };
        if let Some(track) = s["media"]["contentId"].as_str().and_then(track_in_url) {
            self.tracks.insert(ms, track);
        }
        let Some(&track_id) = self.tracks.get(&ms) else {
            return;
        };
        let position_ms = (s["currentTime"].as_f64().unwrap_or(0.0).max(0.0) * 1000.0) as u64;
        let state = s["playerState"].as_str().unwrap_or("");
        let playback = match state {
            "PLAYING" => CastPlayback::Playing,
            "PAUSED" => CastPlayback::Paused,
            "BUFFERING" | "LOADING" => CastPlayback::Buffering,
            "IDLE" => {
                if self.media_session == Some(ms) {
                    self.media_session = None;
                }
                match s["idleReason"].as_str() {
                    Some("FINISHED") if self.ended.insert(ms) => {
                        self.notes.push(Note::Ended {
                            track_id,
                            error: None,
                        });
                    }
                    Some("ERROR") if self.ended.insert(ms) => {
                        self.failed(track_id, "The device couldn't play this song");
                    }
                    _ => {}
                }
                return;
            }
            _ => return,
        };
        self.media_session = Some(ms);
        self.loads.retain(|_, t| *t != track_id);
        self.notes.push(Note::Progress {
            track_id,
            position_ms,
            playback,
        });
    }
}

/// Runs a session until it closes. `notify` hears every [`Note`], ending with `Closed`.
pub(crate) fn run(
    addr: SocketAddr,
    commands: Receiver<Cmd>,
    prepare: Prepare,
    notify: impl Fn(Note),
) {
    let mut tls = match connect(addr) {
        Ok(t) => t,
        Err(e) => {
            notify(Note::Closed {
                error: Some(format!("Couldn't connect to the device ({e})")),
            });
            return;
        }
    };
    let mut m = Machine::new(prepare);
    let mut reader = Reader::default();
    let mut buf = vec![0u8; 16 * 1024];
    let started = Instant::now();
    let mut last_heard = Instant::now();
    let mut last_ping = Instant::now();
    let mut last_poll = Instant::now();
    let error: Option<String>;
    'run: loop {
        loop {
            match commands.try_recv() {
                Ok(cmd) => m.command(cmd),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    m.command(Cmd::Close);
                    break;
                }
            }
        }
        for msg in m.take_out() {
            if let Err(e) = tls.write_all(&msg.frame()).and_then(|()| tls.flush()) {
                error = Some(format!("Lost the connection to the device ({e})"));
                break 'run;
            }
        }
        for note in m.take_notes() {
            notify(note);
        }
        if m.closed {
            return;
        }
        match tls.read(&mut buf) {
            Ok(0) => {
                error = Some("The device closed the connection".into());
                break;
            }
            Ok(n) => {
                last_heard = Instant::now();
                reader.push(&buf[..n]);
                loop {
                    match reader.next_message() {
                        Ok(Some(msg)) => m.receive(&msg),
                        Ok(None) => break,
                        Err(e) => {
                            error = Some(format!("The device sent something unreadable ({e})"));
                            break 'run;
                        }
                    }
                }
            }
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut
                ) => {}
            Err(e) => {
                error = Some(format!("Lost the connection to the device ({e})"));
                break;
            }
        }
        if last_ping.elapsed() >= Duration::from_secs(5) {
            last_ping = Instant::now();
            m.heartbeat();
        }
        if last_poll.elapsed() >= Duration::from_secs(5) {
            last_poll = Instant::now();
            m.poll_status();
        }
        if last_heard.elapsed() >= Duration::from_secs(20) {
            error = Some("The device stopped answering".into());
            break;
        }
        if !m.closed && m.transport.is_none() && started.elapsed() >= Duration::from_secs(25) {
            error = Some("The device didn't start its player".into());
            break;
        }
    }
    for note in m.take_notes() {
        notify(note);
    }
    if !m.closed {
        notify(Note::Closed { error });
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use std::sync::Mutex;

    type Prepared = Arc<Mutex<Vec<(i64, bool)>>>;

    fn machine() -> (Machine, Prepared) {
        let prepared: Prepared = Arc::default();
        let log = Arc::clone(&prepared);
        let m = Machine::new(Arc::new(move |item: &QueueItem, wav| {
            log.lock().unwrap().push((item.track_id, wav));
            super::Prepared {
                offer: Offer {
                    url: format!(
                        "http://10.0.0.2:1/tok/t/{}.{}",
                        item.track_id,
                        if wav { "wav" } else { "flac" }
                    ),
                    art: None,
                    content_type: if wav { "audio/wav" } else { "audio/flac" },
                },
                title: "T".into(),
                artist: "A".into(),
                album: "B".into(),
                wav,
            }
        }));
        (m, prepared)
    }

    fn from(source: &str, ns: &str, payload: Value) -> Message {
        Message::new(source, SENDER, ns, &payload.to_string())
    }

    fn types(out: &[Message]) -> Vec<String> {
        out.iter()
            .map(|m| {
                let p: Value = serde_json::from_str(&m.payload).unwrap();
                format!("{} {}", m.destination, p["type"].as_str().unwrap())
            })
            .collect()
    }

    fn load(track: i64) -> Cmd {
        Cmd::Load {
            item: QueueItem {
                track_id: track,
                ..Default::default()
            },
            duration_ms: 180_000,
            offset_ms: 30_000,
            play: true,
        }
    }

    fn launched(m: &mut Machine) {
        m.receive(&from(
            PLATFORM,
            NS_RECEIVER,
            json!({"type": "RECEIVER_STATUS", "status": {"volume": {"level": 0.4},
                "applications": [{"appId": MEDIA_RECEIVER, "transportId": "web-7", "sessionId": "s1"}]}}),
        ));
    }

    #[test]
    fn launches_the_receiver_then_loads() {
        let (mut m, prepared) = machine();
        assert_eq!(
            types(&m.take_out()),
            ["receiver-0 CONNECT", "receiver-0 GET_STATUS"]
        );
        m.command(load(5));
        assert!(m.take_out().is_empty(), "waits for the receiver");
        m.receive(&from(
            PLATFORM,
            NS_RECEIVER,
            json!({"type": "RECEIVER_STATUS", "status": {"volume": {"level": 0.4}, "applications": []}}),
        ));
        assert_eq!(types(&m.take_out()), ["receiver-0 LAUNCH"]);
        launched(&mut m);
        let out = m.take_out();
        assert_eq!(
            types(&out),
            ["web-7 CONNECT", "web-7 GET_STATUS", "web-7 LOAD"]
        );
        let p: Value = serde_json::from_str(&out[2].payload).unwrap();
        assert_eq!(p["media"]["contentType"], "audio/flac");
        assert_eq!(p["media"]["metadata"]["metadataType"], 3);
        assert_eq!(p["currentTime"], 30.0);
        assert_eq!(p["autoplay"], true);
        assert_eq!(m.take_notes(), [Note::Ready { volume: 0.4 }]);
        assert_eq!(*prepared.lock().unwrap(), [(5, false)]);
    }

    #[test]
    fn reports_progress_and_the_end_once() {
        let (mut m, _) = machine();
        launched(&mut m);
        m.command(load(5));
        m.take_out();
        m.take_notes();
        let status = |state: &str, extra: Value| {
            let mut s = json!({"mediaSessionId": 3, "playerState": state, "currentTime": 31.5});
            if let (Some(s), Some(e)) = (s.as_object_mut(), extra.as_object()) {
                s.extend(e.clone());
            }
            from(
                "web-7",
                NS_MEDIA,
                json!({"type": "MEDIA_STATUS", "status": [s]}),
            )
        };
        m.receive(&status(
            "PLAYING",
            json!({"media": {"contentId": "http://10.0.0.2:1/tok/t/5.flac"}}),
        ));
        m.receive(&status("PAUSED", json!({})));
        m.command(Cmd::Seek(1500));
        let out = m.take_out();
        let p: Value = serde_json::from_str(&out[0].payload).unwrap();
        assert_eq!(
            (p["type"].as_str(), p["mediaSessionId"].as_i64()),
            (Some("SEEK"), Some(3))
        );
        m.receive(&status("IDLE", json!({"idleReason": "FINISHED"})));
        m.receive(&status("IDLE", json!({"idleReason": "FINISHED"})));
        assert_eq!(
            m.take_notes(),
            [
                Note::Progress {
                    track_id: 5,
                    position_ms: 31_500,
                    playback: CastPlayback::Playing
                },
                Note::Progress {
                    track_id: 5,
                    position_ms: 31_500,
                    playback: CastPlayback::Paused
                },
                Note::Ended {
                    track_id: 5,
                    error: None
                },
            ]
        );
    }

    #[test]
    fn a_refused_file_is_retried_as_wav_then_skipped() {
        let (mut m, prepared) = machine();
        launched(&mut m);
        m.command(load(9));
        let out = m.take_out();
        let id = serde_json::from_str::<Value>(&out.last().unwrap().payload).unwrap()["requestId"]
            .clone();
        m.receive(&from(
            "web-7",
            NS_MEDIA,
            json!({"type": "LOAD_FAILED", "requestId": id}),
        ));
        let out = m.take_out();
        let p: Value = serde_json::from_str(&out[0].payload).unwrap();
        assert_eq!(p["media"]["contentType"], "audio/wav");
        m.receive(&from(
            "web-7",
            NS_MEDIA,
            json!({"type": "LOAD_FAILED", "requestId": p["requestId"]}),
        ));
        assert_eq!(*prepared.lock().unwrap(), [(9, false), (9, true)]);
        let notes = m.take_notes();
        assert!(
            matches!(
                notes.last(),
                Some(Note::Ended {
                    track_id: 9,
                    error: Some(_)
                })
            ),
            "{notes:?}"
        );
    }

    #[test]
    fn closing_the_player_on_the_device_ends_the_session() {
        let (mut m, _) = machine();
        launched(&mut m);
        m.take_notes();
        m.receive(&from(
            PLATFORM,
            NS_RECEIVER,
            json!({"type": "RECEIVER_STATUS", "status": {"volume": {"level": 0.6}, "applications": []}}),
        ));
        assert_eq!(
            m.take_notes(),
            [Note::Volume(0.6), Note::Closed { error: None }]
        );
    }

    #[test]
    fn answers_pings_and_stops_the_app_on_close() {
        let (mut m, _) = machine();
        launched(&mut m);
        m.take_out();
        m.receive(&from(PLATFORM, NS_HEARTBEAT, json!({"type": "PING"})));
        m.command(Cmd::Close);
        assert_eq!(
            types(&m.take_out()),
            ["receiver-0 PONG", "receiver-0 STOP", "receiver-0 CLOSE"]
        );
        assert!(m.closed);
    }
}
