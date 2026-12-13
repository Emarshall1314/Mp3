//! Things found on Deezer's public catalogue: artist pictures and Album of the Day
//! (docs/DISCOVER.md). Searching for a picture sends one artist name when the owner asks;
//! Album of the Day is off until they turn it on, and then sends the names of a few library
//! artists once a day.

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use cadenza_repair::deezer;
use cadenza_repair::discover::{self, Owned, Pick, Rng, Seed};
use cadenza_repair::musicbrainz::Fetch;
use cadenza_repair::text::artist_key;
use serde::{Deserialize, Serialize};

use crate::{Cadenza, Error, Result};

/// Plays in this many days count as "lately".
const RECENT_DAYS: i64 = 28;
/// Days of picks kept (and never suggested again).
const KEEP_DAYS: usize = 730;

/// HTTPS to Deezer.
#[derive(Debug)]
struct Deezer;

const USER_AGENT: &str = concat!(
    "Cadenza/",
    env!("CARGO_PKG_VERSION"),
    " ( personal music player )"
);

impl Fetch for Deezer {
    fn get(&self, url: &str) -> std::result::Result<(u16, String), String> {
        cadenza_ai::transport::get(url, USER_AGENT, Duration::from_secs(20))
    }
    fn get_bytes(&self, url: &str) -> std::result::Result<(u16, Vec<u8>), String> {
        cadenza_ai::transport::get_bytes(url, USER_AGENT, Duration::from_secs(30), 16 << 20)
    }
}

/// A picture Deezer has for an artist, to choose from.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArtistPhoto {
    pub name: String,
    /// Deezer followers, to tell same-named artists apart.
    pub fans: u64,
    pub albums: u32,
    /// The name matches the one searched for.
    pub exact: bool,
    /// A small copy as a data: URL, to show.
    pub preview: String,
    /// The full-size picture, for [`Cadenza::set_artist_photo`].
    pub url: String,
}

/// One day's album.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DailyAlbum {
    /// The owner's local date, "YYYY-MM-DD".
    pub day: String,
    #[serde(flatten)]
    pub pick: Pick,
    pub reason: String,
    /// The cover in the artwork cache.
    pub cover_hash: Option<String>,
    /// How many times "Another" was asked for that day.
    pub attempt: u32,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Saved {
    /// Newest first.
    days: Vec<DailyAlbum>,
    /// Albums shown and replaced with "Another", never suggested again.
    passed: Vec<u64>,
    /// Artist keys turned down with "Not for me".
    skipped: Vec<String>,
}

pub(crate) struct DiscoverState {
    file: PathBuf,
    /// Held while a pick is made, so two asks don't make two.
    saved: Mutex<Saved>,
    fetch: Mutex<Option<Arc<dyn Fetch + Send + Sync>>>,
}

impl std::fmt::Debug for DiscoverState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DiscoverState")
            .field("file", &self.file)
            .finish_non_exhaustive()
    }
}

impl DiscoverState {
    pub(crate) fn new(data_dir: &std::path::Path) -> DiscoverState {
        let file = data_dir.join("discover.json");
        let saved = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        DiscoverState {
            file,
            saved: Mutex::new(saved),
            fetch: Mutex::new(None),
        }
    }

    fn save(&self, saved: &Saved) {
        if let Ok(json) = serde_json::to_vec(saved) {
            let tmp = self.file.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file);
            }
        }
    }
}

/// Base64 for data: URLs.
fn base64(bytes: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for c in bytes.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            if i <= c.len() {
                out.push(T[(n >> (18 - 6 * i) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}

fn mime(bytes: &[u8]) -> &'static str {
    if bytes.starts_with(b"\x89PNG") {
        "image/png"
    } else if bytes.len() > 12 && &bytes[8..12] == b"WEBP" {
        "image/webp"
    } else {
        "image/jpeg"
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn valid_day(day: &str) -> bool {
    let b = day.as_bytes();
    b.len() == 10
        && b[4] == b'-'
        && b[7] == b'-'
        && day
            .bytes()
            .enumerate()
            .all(|(i, c)| i == 4 || i == 7 || c.is_ascii_digit())
}

impl Cadenza {
    fn deezer(&self) -> Arc<dyn Fetch + Send + Sync> {
        self.discover
            .fetch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| Arc::new(Deezer))
    }

    /// Tests: answer Deezer from recordings.
    pub fn replace_discover_fetch(&self, fetch: Arc<dyn Fetch + Send + Sync>) {
        *self
            .discover
            .fetch
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(fetch);
    }

    /// Pictures Deezer has for an artist of this name, best match first.
    pub fn artist_photo_search(&self, name: &str) -> Result<Vec<ArtistPhoto>> {
        let fetch = self.deezer();
        let (status, body) = fetch
            .get(&deezer::search_artist_url(name))
            .map_err(Error::Other)?;
        if status != 200 {
            return Err(Error::Other(format!("Deezer answered {status}")));
        }
        let found = deezer::parse_artists(&body).map_err(Error::Other)?;
        let found: Vec<_> = found.into_iter().filter(|a| a.has_picture()).collect();
        // Deezer's search mixes in artists its users also play (2Pac for "50 Cent"): only the
        // artists with this very name are offered, most followed first. Only when none has it
        // are the closest few offered, marked as a different name.
        let (mut same, other): (Vec<_>, Vec<_>) = found
            .into_iter()
            .partition(|a| deezer::same_name(&a.name, name));
        same.sort_by_key(|a| std::cmp::Reverse(a.nb_fan));
        let offered: Vec<_> = if same.is_empty() {
            other.into_iter().take(3).collect()
        } else {
            same.into_iter().take(6).collect()
        };
        let mut out = Vec::new();
        for a in offered {
            let preview = match fetch.get_bytes(&a.picture_medium) {
                Ok((200, bytes)) if !bytes.is_empty() => {
                    format!("data:{};base64,{}", mime(&bytes), base64(&bytes))
                }
                _ => continue,
            };
            out.push(ArtistPhoto {
                exact: deezer::same_name(&a.name, name),
                name: a.name,
                fans: a.nb_fan,
                albums: a.nb_album,
                preview,
                url: a.picture_xl,
            });
        }
        Ok(out)
    }

    /// Downloads a picture from [`Cadenza::artist_photo_search`] and uses it for these artists.
    pub fn set_artist_photo(&self, names: &[String], url: &str) -> Result<String> {
        if !url.starts_with("https://") {
            return Err(Error::Other("That isn't a picture address".into()));
        }
        let (status, bytes) = self.deezer().get_bytes(url).map_err(Error::Other)?;
        if status != 200 {
            return Err(Error::Other(format!(
                "The picture couldn't be downloaded ({status})"
            )));
        }
        let art = self
            .library
            .store_artwork(&bytes)?
            .ok_or_else(|| Error::Other("The download isn't a picture Cadenza can show".into()))?;
        self.library.set_artist_art(names, &art.hash, "online")?;
        (self.scanner.emit)(crate::ApiEvent::LibraryChanged);
        Ok(art.hash)
    }

    /// The closest same-named Deezer picture for each artist, without asking; the names it
    /// found one for.
    pub fn find_artist_photo(&self, name: &str) -> Result<bool> {
        let fetch = self.deezer();
        let (status, body) = fetch
            .get(&deezer::search_artist_url(name))
            .map_err(Error::Other)?;
        if status != 200 {
            return Err(Error::Other(format!("Deezer answered {status}")));
        }
        let best = deezer::named(deezer::parse_artists(&body).map_err(Error::Other)?, name)
            .into_iter()
            .find(|a| a.has_picture());
        match best {
            Some(a) => self
                .set_artist_photo(&[name.to_owned()], &a.picture_xl)
                .map(|_| true),
            None => Ok(false),
        }
    }

    /// Uses an image already in the artwork cache (one of their covers, or one imported from a
    /// file) for these artists. `source`: "cover" or "file".
    pub fn set_artist_art(&self, names: &[String], hash: &str, source: &str) -> Result<()> {
        if !matches!(source, "cover" | "file") {
            return Err(Error::Other(format!("unknown picture source {source}")));
        }
        self.library.artwork_original(hash)?;
        self.library.set_artist_art(names, hash, source)?;
        (self.scanner.emit)(crate::ApiEvent::LibraryChanged);
        Ok(())
    }

    /// Back to each artist's latest cover.
    pub fn reset_artist_art(&self, names: &[String]) -> Result<()> {
        self.library.clear_artist_art(names)?;
        (self.scanner.emit)(crate::ApiEvent::LibraryChanged);
        Ok(())
    }

    /// Today's album (`day` is the owner's local date), picked now if not yet; `None` when
    /// Album of the Day is off or nothing suitable turned up.
    pub fn album_of_the_day(&self, day: &str) -> Result<Option<DailyAlbum>> {
        if !self.settings().discover {
            return Ok(None);
        }
        if !valid_day(day) {
            return Err(Error::Other(format!("not a date: {day}")));
        }
        let mut saved = self
            .discover
            .saved
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(d) = saved.days.iter().find(|d| d.day == day) {
            return Ok(Some(d.clone()));
        }
        self.pick_for(&mut saved, day, 0)
    }

    /// A different album for the day. `not_for_me`: never suggest that artist again.
    pub fn another_album(&self, day: &str, not_for_me: bool) -> Result<Option<DailyAlbum>> {
        if !self.settings().discover {
            return Ok(None);
        }
        let mut saved = self
            .discover
            .saved
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let Some(i) = saved.days.iter().position(|d| d.day == day) else {
            return self.pick_for(&mut saved, day, 0);
        };
        let old = saved.days.remove(i);
        saved.passed.push(old.pick.album_id);
        if not_for_me {
            saved.skipped.push(artist_key(&old.pick.artist));
        }
        let got = self.pick_for(&mut saved, day, old.attempt + 1);
        if !matches!(got, Ok(Some(_))) {
            // Keep the day's album rather than leave the day empty.
            saved.days.insert(i, old);
            self.discover.save(&saved);
        }
        got
    }

    /// Earlier days' albums, newest first.
    pub fn discover_history(&self) -> Vec<DailyAlbum> {
        self.discover
            .saved
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .days
            .clone()
    }

    pub fn set_discover(&self, on: bool) -> Result<()> {
        let mut settings = self.settings();
        settings.discover = on;
        self.settings.save(&settings)?;
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        Ok(())
    }

    fn pick_for(&self, saved: &mut Saved, day: &str, attempt: u32) -> Result<Option<DailyAlbum>> {
        let seed = discover::day_seed(day, attempt);
        let basis = self.library.discover_basis(now() - RECENT_DAYS * 86_400)?;
        let seeds = seeds(&basis, &mut Rng::new(seed));
        if seeds.is_empty() {
            return Ok(None);
        }
        let owned = Owned {
            artists: basis
                .artists
                .iter()
                .map(|a| artist_key(a))
                .filter(|k| !k.is_empty())
                .collect(),
            albums: basis
                .albums
                .iter()
                .map(|(a, t)| (artist_key(a), discover::title_key(t)))
                .collect(),
            past_albums: saved
                .days
                .iter()
                .map(|d| d.pick.album_id)
                .chain(saved.passed.iter().copied())
                .collect(),
            skipped_artists: saved.skipped.iter().cloned().collect(),
        };
        let fetch = self.deezer();
        let Some(pick) =
            discover::pick(&seeds, &owned, seed, fetch.as_ref()).map_err(Error::Other)?
        else {
            return Ok(None);
        };
        let cover_hash = match fetch.get_bytes(&pick.cover_url) {
            Ok((200, bytes)) => self
                .library
                .store_artwork(&bytes)
                .ok()
                .flatten()
                .map(|a| a.hash),
            _ => None,
        };
        let daily = DailyAlbum {
            day: day.to_owned(),
            reason: pick.reason(),
            pick,
            cover_hash,
            attempt,
        };
        saved.days.insert(0, daily.clone());
        saved.days.truncate(KEEP_DAYS);
        self.discover.save(saved);
        Ok(Some(daily))
    }
}

/// Lately played artists count most; a few of the library's bigger artists, different each
/// day, keep it from only following the last few weeks.
fn seeds(basis: &cadenza_library::DiscoverBasis, rng: &mut Rng) -> Vec<Seed> {
    let mut out: Vec<Seed> = Vec::new();
    let mut seen = BTreeSet::new();
    let top = basis.recent.first().map_or(1, |r| r.1).max(1) as f64;
    for (name, plays) in basis.recent.iter().take(4) {
        if seen.insert(artist_key(name)) {
            out.push(Seed {
                name: name.clone(),
                weight: 1.0 + *plays as f64 / top,
                recent: true,
            });
        }
    }
    let pool: Vec<&(String, i64)> = basis.by_albums.iter().take(30).collect();
    let most = pool.first().map_or(1, |r| r.1).max(1) as f64;
    let mut pool = pool;
    while out.len() < 8 && !pool.is_empty() {
        let (name, albums) = pool.remove((rng.next_u64() % pool.len() as u64) as usize);
        if seen.insert(artist_key(name)) {
            out.push(Seed {
                name: name.clone(),
                weight: 0.3 + 0.7 * *albums as f64 / most,
                recent: false,
            });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn days() {
        assert!(valid_day("2026-12-13"));
        assert!(!valid_day("2026-12-1"));
        assert!(!valid_day("../etc/passwd"));
    }
}
