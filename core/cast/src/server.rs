//! The small HTTP server Cast devices fetch music and artwork from. It listens on every
//! interface, answers only paths under a random token, and only for tracks the player has sent
//! to a device, so nothing else on the network can browse the library through it.
//!
//! Files a device can play are sent as they are, with byte ranges (a device seeks by asking for
//! a range). Anything else is decoded and sent as WAV ([`WavStream`]), which takes ranges too.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{IpAddr, SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use cadenza_decode::SampleFormat;
use cadenza_engine::QueueItem;
use cadenza_engine::wav::WavStream;

/// How a track reaches the device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Delivery {
    /// The file itself, with this MIME type.
    File(&'static str),
    /// Decoded and sent as 16-bit WAV.
    Wav,
}

impl Delivery {
    pub fn content_type(&self) -> &'static str {
        match self {
            Delivery::File(t) => t,
            Delivery::Wav => "audio/wav",
        }
    }
}

/// Chooses how to send `item`: as the file where Cast devices can play its format
/// (MP3, AAC, Ogg Vorbis/Opus, FLAC and WAV up to 96 kHz/24-bit stereo), else as WAV.
pub fn delivery(item: &QueueItem) -> Delivery {
    if item.start_frame.is_some() || item.end_frame.is_some() {
        return Delivery::Wav; // a CUE track is part of a file
    }
    let Ok(dec) = cadenza_decode::open(&item.path) else {
        return Delivery::Wav;
    };
    let spec = dec.spec();
    let ext = item
        .path
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let ext = ext.as_str();
    let fits = spec.sample_rate <= 96_000
        && spec.channels <= 2
        && matches!(spec.format, SampleFormat::Int(b) if b <= 24);
    let t = match (spec.codec, ext) {
        ("mp3", _) => "audio/mpeg",
        ("aac", "m4a" | "mp4" | "m4b") => "audio/mp4",
        ("aac", "aac") => "audio/aac",
        ("vorbis" | "opus", "ogg" | "oga" | "opus") => "audio/ogg",
        ("vorbis" | "opus", "webm") => "audio/webm",
        ("flac", "flac") if fits => "audio/flac",
        ("pcm", "wav") if fits && spec.sample_rate <= 48_000 => "audio/wav",
        _ => return Delivery::Wav,
    };
    Delivery::File(t)
}

#[derive(Debug, Clone)]
struct Entry {
    item: QueueItem,
    delivery: Delivery,
    art: Option<PathBuf>,
}

#[derive(Debug)]
pub struct Server {
    port: u16,
    token: String,
    entries: Arc<Mutex<HashMap<i64, Entry>>>,
}

impl Server {
    /// Starts listening on a free port on every interface.
    pub fn start() -> io::Result<Self> {
        let listener = TcpListener::bind(("0.0.0.0", 0))?;
        let port = listener.local_addr()?.port();
        let token = random_token();
        let entries: Arc<Mutex<HashMap<i64, Entry>>> = Arc::default();
        let (t, e) = (token.clone(), Arc::clone(&entries));
        thread::Builder::new()
            .name("cadenza-cast-http".into())
            .spawn(move || {
                for conn in listener.incoming().flatten() {
                    let (t, e) = (t.clone(), Arc::clone(&e));
                    let _ = thread::Builder::new()
                        .name("cadenza-cast-req".into())
                        .spawn(move || {
                            let _ = serve(conn, &t, &e);
                        });
                }
            })?;
        Ok(Self {
            port,
            token,
            entries,
        })
    }

    /// Makes `item` (and its artwork) available; returns the URLs as seen from `host`, the
    /// address of this device on the Cast device's network, and the MIME type.
    pub fn offer(
        &self,
        host: IpAddr,
        item: &QueueItem,
        delivery: Delivery,
        art: Option<PathBuf>,
    ) -> Offer {
        let base = match host {
            IpAddr::V4(ip) => format!("http://{ip}:{}/{}", self.port, self.token),
            IpAddr::V6(ip) => format!("http://[{ip}]:{}/{}", self.port, self.token),
        };
        let ext = match delivery {
            Delivery::Wav => "wav",
            Delivery::File(_) => item
                .path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("bin"),
        };
        let offer = Offer {
            url: format!("{base}/t/{}.{ext}", item.track_id),
            art: art.as_ref().map(|_| format!("{base}/a/{}", item.track_id)),
            content_type: delivery.content_type(),
        };
        if let Ok(mut e) = self.entries.lock() {
            // Keep the list short: the current track, and a few before it for slow devices.
            if e.len() > 16 {
                e.clear();
            }
            e.insert(
                item.track_id,
                Entry {
                    item: item.clone(),
                    delivery,
                    art,
                },
            );
        }
        offer
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Offer {
    pub url: String,
    pub art: Option<String>,
    pub content_type: &'static str,
}

/// The track id in a URL made by [`Server::offer`].
pub fn track_in_url(url: &str) -> Option<i64> {
    let (_, rest) = url.rsplit_once("/t/")?;
    rest.split('.').next()?.parse().ok()
}

fn random_token() -> String {
    use std::collections::hash_map::RandomState;
    use std::hash::{BuildHasher, Hasher};
    let mut out = String::new();
    for i in 0..2u64 {
        let mut h = RandomState::new().build_hasher();
        h.write_u64(i);
        h.write_u128(
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(0),
        );
        out.push_str(&format!("{:016x}", h.finish()));
    }
    out
}

struct Request {
    method: String,
    path: String,
    range: Option<(u64, Option<u64>)>,
}

fn read_request(conn: &TcpStream) -> io::Result<Option<Request>> {
    let mut r = BufReader::new(conn.try_clone()?);
    let mut line = String::new();
    if r.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("").to_owned();
    let path = parts.next().unwrap_or("").to_owned();
    let mut range = None;
    loop {
        let mut h = String::new();
        if r.read_line(&mut h)? == 0 || h.trim().is_empty() {
            break;
        }
        if let Some((k, v)) = h.split_once(':')
            && k.trim().eq_ignore_ascii_case("range")
        {
            range = parse_range(v.trim());
        }
    }
    Ok(Some(Request {
        method,
        path,
        range,
    }))
}

/// `bytes=a-b` or `bytes=a-` (suffix and multiple ranges are not used by Cast devices).
fn parse_range(v: &str) -> Option<(u64, Option<u64>)> {
    let spec = v.strip_prefix("bytes=")?;
    let (a, b) = spec.split_once('-')?;
    let start = a.trim().parse().ok()?;
    let end = if b.trim().is_empty() {
        None
    } else {
        Some(b.trim().parse().ok()?)
    };
    Some((start, end))
}

fn serve(mut conn: TcpStream, token: &str, entries: &Mutex<HashMap<i64, Entry>>) -> io::Result<()> {
    conn.set_read_timeout(Some(Duration::from_secs(30)))?;
    conn.set_write_timeout(Some(Duration::from_secs(60)))?;
    let Some(req) = read_request(&conn)? else {
        return Ok(());
    };
    let head = req.method == "HEAD";
    if req.method == "OPTIONS" {
        return write!(
            conn,
            "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\n\
             Access-Control-Allow-Headers: Range\r\nConnection: close\r\n\r\n"
        );
    }
    let mut segs = req.path.trim_start_matches('/').split('/');
    let (Some(t), Some(kind), Some(name)) = (segs.next(), segs.next(), segs.next()) else {
        return status(&mut conn, "404 Not Found");
    };
    if t != token || !(req.method == "GET" || head) {
        return status(&mut conn, "404 Not Found");
    }
    let id: Option<i64> = name.split('.').next().and_then(|n| n.parse().ok());
    let entry = id.and_then(|id| entries.lock().ok()?.get(&id).cloned());
    let Some(entry) = entry else {
        return status(&mut conn, "404 Not Found");
    };
    match kind {
        "a" => match entry.art {
            Some(art) => send_file(&mut conn, &art, image_type(&art), req.range, head),
            None => status(&mut conn, "404 Not Found"),
        },
        "t" => match entry.delivery {
            Delivery::File(t) => send_file(&mut conn, &entry.item.path, t, req.range, head),
            Delivery::Wav => match WavStream::open(&entry.item) {
                Ok(mut s) => {
                    let len = s.len();
                    let start = req.range.map_or(0, |r| r.0);
                    if start > 0 {
                        s.seek(start).map_err(io::Error::other)?;
                    }
                    send(&mut conn, s, "audio/wav", len, req.range, head)
                }
                Err(_) => status(&mut conn, "500 Internal Server Error"),
            },
        },
        _ => status(&mut conn, "404 Not Found"),
    }
}

fn image_type(p: &Path) -> &'static str {
    match p.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "png" => "image/png",
        "webp" => "image/webp",
        _ => "image/jpeg",
    }
}

fn status(conn: &mut TcpStream, s: &str) -> io::Result<()> {
    write!(
        conn,
        "HTTP/1.1 {s}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
    )
}

fn send_file(
    conn: &mut TcpStream,
    path: &Path,
    content_type: &str,
    range: Option<(u64, Option<u64>)>,
    head: bool,
) -> io::Result<()> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    if let Some((start, _)) = range {
        f.seek(SeekFrom::Start(start.min(len)))?;
    }
    send(conn, f, content_type, Some(len), range, head)
}

/// Writes `body` (already positioned at the range's start) with the right headers.
fn send(
    conn: &mut TcpStream,
    body: impl Read,
    content_type: &str,
    len: Option<u64>,
    range: Option<(u64, Option<u64>)>,
    head: bool,
) -> io::Result<()> {
    let common = format!(
        "Content-Type: {content_type}\r\nAccept-Ranges: bytes\r\n\
         Access-Control-Allow-Origin: *\r\nConnection: close\r\n"
    );
    let (count, header) = match (range, len) {
        (Some((start, end)), Some(len)) => {
            if start >= len {
                return write!(
                    conn,
                    "HTTP/1.1 416 Range Not Satisfiable\r\nContent-Range: bytes */{len}\r\n{common}\
                     Content-Length: 0\r\n\r\n"
                );
            }
            let end = end.unwrap_or(len - 1).min(len - 1);
            let count = end - start + 1;
            (
                Some(count),
                format!(
                    "HTTP/1.1 206 Partial Content\r\n{common}Content-Range: bytes {start}-{end}/{len}\r\n\
                     Content-Length: {count}\r\n\r\n"
                ),
            )
        }
        (_, Some(len)) => (
            Some(len),
            format!("HTTP/1.1 200 OK\r\n{common}Content-Length: {len}\r\n\r\n"),
        ),
        (_, None) => (None, format!("HTTP/1.1 200 OK\r\n{common}\r\n")),
    };
    conn.write_all(header.as_bytes())?;
    if head {
        return Ok(());
    }
    let mut body = body;
    match count {
        Some(n) => io::copy(&mut body.take(n), conn)?,
        None => io::copy(&mut body, conn)?,
    };
    conn.flush()
}

/// This device's address as seen from `peer`: the interface the OS would use to reach it.
pub fn local_ip_towards(peer: SocketAddr) -> io::Result<IpAddr> {
    let bind: SocketAddr = if peer.is_ipv6() {
        "[::]:0".parse().map_err(io::Error::other)?
    } else {
        "0.0.0.0:0".parse().map_err(io::Error::other)?
    };
    let s = std::net::UdpSocket::bind(bind)?;
    s.connect(peer)?;
    Ok(s.local_addr()?.ip())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn get(addr: SocketAddr, path: &str, range: Option<&str>) -> (String, Vec<u8>) {
        let mut c = TcpStream::connect(addr).unwrap();
        let range = range.map(|r| format!("Range: {r}\r\n")).unwrap_or_default();
        write!(c, "GET {path} HTTP/1.1\r\nHost: x\r\n{range}\r\n").unwrap();
        let mut all = Vec::new();
        c.read_to_end(&mut all).unwrap();
        let split = all.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        (
            String::from_utf8_lossy(&all[..split]).into_owned(),
            all[split + 4..].to_vec(),
        )
    }

    #[test]
    fn serves_offered_files_with_ranges_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("song.mp3");
        let bytes: Vec<u8> = (0..5000u32).map(|i| (i % 251) as u8).collect();
        std::fs::write(&path, &bytes).unwrap();
        let s = Server::start().unwrap();
        let item = QueueItem {
            track_id: 42,
            path,
            ..Default::default()
        };
        let ip: IpAddr = "127.0.0.1".parse().unwrap();
        let offer = s.offer(ip, &item, Delivery::File("audio/mpeg"), None);
        assert_eq!(track_in_url(&offer.url), Some(42));
        let addr = SocketAddr::new(ip, s.port);
        let path = offer.url.split_once(&format!(":{}", s.port)).unwrap().1;

        let (h, body) = get(addr, path, None);
        assert!(h.starts_with("HTTP/1.1 200"), "{h}");
        assert!(h.contains("Content-Type: audio/mpeg"));
        assert_eq!(body, bytes);

        let (h, body) = get(addr, path, Some("bytes=1000-"));
        assert!(h.starts_with("HTTP/1.1 206"), "{h}");
        assert!(h.contains("Content-Range: bytes 1000-4999/5000"), "{h}");
        assert_eq!(body, &bytes[1000..]);
        let (_, body) = get(addr, path, Some("bytes=10-19"));
        assert_eq!(body, &bytes[10..20]);

        let (h, _) = get(addr, &format!("/{}/t/43.mp3", s.token), None);
        assert!(h.starts_with("HTTP/1.1 404"), "{h}");
        let (h, _) = get(addr, "/wrong/t/42.mp3", None);
        assert!(h.starts_with("HTTP/1.1 404"), "{h}");
        let (h, _) = get(addr, &format!("/{}/a/42", s.token), None);
        assert!(h.starts_with("HTTP/1.1 404"), "no artwork offered: {h}");
    }

    #[test]
    fn ranges() {
        assert_eq!(parse_range("bytes=0-"), Some((0, None)));
        assert_eq!(parse_range("bytes=5-9"), Some((5, Some(9))));
        assert_eq!(parse_range("bytes=-9"), None);
    }
}
