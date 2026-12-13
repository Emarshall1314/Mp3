//! Album of the Day: one album the owner doesn't have that they'd likely enjoy.
//!
//! Seeds are artists from the library, weighted towards what's been played lately. For each,
//! Deezer lists the artists its fans also play; an artist close to several seeds scores higher.
//! The day picks among the best candidates by chance (weighted, so the top one doesn't win every
//! day), and about one day in four goes a step further out: an artist close to a candidate rather
//! than to the library, for something a bit different. Of the chosen artist's albums, the most
//! followed studio album the library doesn't have is the pick.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::deezer::{self, DzAlbum, DzArtist};
use crate::musicbrainz::Fetch;
use crate::text::artist_key;

/// Seeds looked up per day.
const SEEDS: usize = 8;
/// Candidates the day chooses among.
const SHORTLIST: usize = 12;
/// Artists with fewer followers than this are usually duplicates or mistakes.
const MIN_FANS: u64 = 1_000;

#[derive(Debug, Clone, PartialEq)]
pub struct Seed {
    pub name: String,
    /// Higher for artists played more lately or with more albums.
    pub weight: f64,
    /// Played in the last few weeks (for the reason).
    pub recent: bool,
}

/// What the library has, for leaving it out.
#[derive(Debug, Clone, Default)]
pub struct Owned {
    /// `artist_key` of every album artist and song artist.
    pub artists: BTreeSet<String>,
    /// (artist key, title key) of every album.
    pub albums: BTreeSet<(String, String)>,
    /// Deezer album ids and artist keys already suggested or turned down.
    pub past_albums: BTreeSet<u64>,
    pub skipped_artists: BTreeSet<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Pick {
    pub album_id: u64,
    pub title: String,
    pub artist: String,
    pub artist_id: u64,
    pub year: Option<i32>,
    pub link: String,
    pub cover_url: String,
    /// Library artists it's close to, closest first.
    pub because: Vec<String>,
    /// Some of `because` were played lately.
    pub recent: bool,
    /// For a step-further day: the artist between the library and the pick.
    pub via: Option<String>,
}

impl Pick {
    /// One line on why, from what actually led here.
    pub fn reason(&self) -> String {
        let names = list(&self.because);
        match &self.via {
            Some(via) => format!(
                "A step further out: fans of {via} play {}, and {via} is close to {names}.",
                self.artist
            ),
            None if self.recent => format!("Because you've been playing {names}."),
            None => format!("Because you have {names} in your library."),
        }
    }
}

fn list(names: &[String]) -> String {
    match names {
        [] => "your library".into(),
        [a] => a.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, ..] => format!("{a}, {b} and others"),
    }
}

/// Small deterministic generator: the same day (and attempt) gives the same pick.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed ^ 0x9E37_79B9_7F4A_7C15)
    }
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    /// In [0, 1).
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
}

/// A seed for a day ("2026-12-13") and how many times it was asked for another.
pub fn day_seed(day: &str, attempt: u32) -> u64 {
    day.bytes().fold(1469598103934665603u64, |h, b| {
        (h ^ b as u64).wrapping_mul(1099511628211)
    }) ^ (attempt as u64).wrapping_mul(0x2545_F491_4F6C_DD1D)
}

/// Album titles compared without editions and remasters: "Mutter (Remastered)" = "Mutter".
pub fn title_key(title: &str) -> String {
    let cut = title.find(['(', '[']).map_or(title, |i| &title[..i]);
    let cut = cut.split(" - ").next().unwrap_or(cut);
    artist_key(cut)
}

/// Live records, remixes, best-ofs and other non-studio releases.
pub fn is_studio(album: &DzAlbum) -> bool {
    if album.record_type != "album" {
        return false;
    }
    let t = album.title.to_lowercase();
    const NOT: [&str; 19] = [
        "live",
        "remix",
        "rmx",
        "best of",
        "greatest hits",
        "collection",
        "anthology",
        "karaoke",
        "instrumental",
        "acoustic version",
        "rarities",
        "raritäten",
        "demos",
        "b-sides",
        "deluxe box",
        "unplugged",
        "1995 - 2011",
        "covers",
        "tribute",
    ];
    !NOT.iter().any(|w| t.contains(w))
}

#[derive(Debug, Clone)]
struct Candidate {
    artist: DzArtist,
    score: f64,
    /// (seed name, contribution)
    because: Vec<(String, f64, bool)>,
}

fn get_list<T>(
    fetch: &dyn Fetch,
    url: &str,
    parse: fn(&str) -> Result<Vec<T>, String>,
) -> Result<Vec<T>, String> {
    let (status, body) = fetch.get(url)?;
    if status != 200 {
        return Err(format!("Deezer answered {status}"));
    }
    parse(&body)
}

/// Picks the day's album, or `None` if nothing suitable turned up.
pub fn pick(
    seeds: &[Seed],
    owned: &Owned,
    seed: u64,
    fetch: &dyn Fetch,
) -> Result<Option<Pick>, String> {
    let mut rng = Rng::new(seed);
    let mut seeds: Vec<&Seed> = seeds.iter().filter(|s| !s.name.trim().is_empty()).collect();
    seeds.sort_by(|a, b| b.weight.total_cmp(&a.weight));
    seeds.truncate(SEEDS);
    let seed_keys: BTreeSet<String> = seeds.iter().map(|s| artist_key(&s.name)).collect();

    let mut found: BTreeMap<u64, Candidate> = BTreeMap::new();
    let mut looked_up = 0;
    let mut last_error = None;
    for s in &seeds {
        let artist = match get_list(
            fetch,
            &deezer::search_artist_url(&s.name),
            deezer::parse_artists,
        ) {
            Ok(r) => deezer::named(r, &s.name).into_iter().next(),
            Err(e) => {
                last_error = Some(e);
                continue;
            }
        };
        let Some(artist) = artist else { continue };
        let related = match get_list(
            fetch,
            &deezer::related_url(artist.id),
            deezer::parse_artists,
        ) {
            Ok(r) => r,
            Err(e) => {
                last_error = Some(e);
                continue;
            }
        };
        looked_up += 1;
        let n = related.len().max(1) as f64;
        for (rank, r) in related.into_iter().enumerate() {
            let key = artist_key(&r.name);
            if r.nb_fan < MIN_FANS
                || seed_keys.contains(&key)
                || owned.artists.contains(&key)
                || owned.skipped_artists.contains(&key)
            {
                continue;
            }
            let part = s.weight * (1.0 - rank as f64 / (n + 5.0));
            let c = found.entry(r.id).or_insert_with(|| Candidate {
                artist: r,
                score: 0.0,
                because: Vec::new(),
            });
            c.score += part;
            c.because.push((s.name.clone(), part, s.recent));
        }
    }
    if looked_up == 0 {
        return match last_error {
            Some(e) => Err(e),
            None => Ok(None),
        };
    }
    // A step further means past everything one step away.
    let near: BTreeSet<u64> = found.keys().copied().collect();
    let mut ranked: Vec<Candidate> = found.into_values().collect();
    ranked.sort_by(|a, b| {
        b.score
            .total_cmp(&a.score)
            .then(a.artist.id.cmp(&b.artist.id))
    });
    ranked.truncate(SHORTLIST);

    let further = rng.next_u64().is_multiple_of(4);
    for _ in 0..4 {
        if ranked.is_empty() {
            break;
        }
        let i = weighted(&ranked, &mut rng);
        let c = ranked.remove(i);
        // A step further when the day says so; the candidate itself if that finds nothing.
        let mut tries: Vec<(DzArtist, Option<String>)> = Vec::new();
        if further && let Some(a) = step_further(&c, owned, &seed_keys, &near, &mut rng, fetch) {
            tries.push((a, Some(c.artist.name.clone())));
        }
        tries.push((c.artist.clone(), None));
        let mut chosen = None;
        for (artist, via) in tries {
            if let Some(album) = best_album(&artist, owned, fetch)? {
                chosen = Some((artist, via, album));
                break;
            }
        }
        if let Some((artist, via, album)) = chosen {
            let mut because = c.because.clone();
            because.sort_by(|a, b| b.1.total_cmp(&a.1));
            let recent = because.iter().take(2).any(|b| b.2);
            return Ok(Some(Pick {
                album_id: album.id,
                title: album.title.clone(),
                year: album.year(),
                link: album.link.clone(),
                cover_url: if album.cover_xl.is_empty() {
                    album.cover_big.clone()
                } else {
                    album.cover_xl.clone()
                },
                artist: artist.name.clone(),
                artist_id: artist.id,
                because: because.into_iter().take(3).map(|b| b.0).collect(),
                recent,
                via,
            }));
        }
    }
    Ok(None)
}

/// Index into `ranked`, by chance weighted towards higher scores (square root, so the top
/// candidate is likelier but not certain).
fn weighted(ranked: &[Candidate], rng: &mut Rng) -> usize {
    let w: Vec<f64> = ranked.iter().map(|c| c.score.max(0.0).sqrt()).collect();
    let total: f64 = w.iter().sum();
    if total <= 0.0 {
        return 0;
    }
    let mut at = rng.unit() * total;
    for (i, x) in w.iter().enumerate() {
        if at < *x {
            return i;
        }
        at -= x;
    }
    ranked.len() - 1
}

/// An artist close to `c` that isn't close to the library already.
fn step_further(
    c: &Candidate,
    owned: &Owned,
    seeds: &BTreeSet<String>,
    near: &BTreeSet<u64>,
    rng: &mut Rng,
    fetch: &dyn Fetch,
) -> Option<DzArtist> {
    let related = get_list(
        fetch,
        &deezer::related_url(c.artist.id),
        deezer::parse_artists,
    )
    .ok()?;
    let fresh: Vec<DzArtist> = related
        .into_iter()
        .filter(|r| {
            let k = artist_key(&r.name);
            r.nb_fan >= MIN_FANS
                && !near.contains(&r.id)
                && !seeds.contains(&k)
                && !owned.artists.contains(&k)
                && !owned.skipped_artists.contains(&k)
        })
        .take(10)
        .collect();
    if fresh.is_empty() {
        return None;
    }
    Some(fresh[(rng.next_u64() % fresh.len() as u64) as usize].clone())
}

fn best_album(
    artist: &DzArtist,
    owned: &Owned,
    fetch: &dyn Fetch,
) -> Result<Option<DzAlbum>, String> {
    let albums = match get_list(fetch, &deezer::albums_url(artist.id), deezer::parse_albums) {
        Ok(a) => a,
        Err(_) => return Ok(None),
    };
    let key = artist_key(&artist.name);
    let mut best: Option<DzAlbum> = None;
    for a in albums {
        if !is_studio(&a)
            || owned.past_albums.contains(&a.id)
            || owned.albums.contains(&(key.clone(), title_key(&a.title)))
        {
            continue;
        }
        if best.as_ref().is_none_or(|b| a.fans > b.fans) {
            best = Some(a);
        }
    }
    Ok(best)
}
