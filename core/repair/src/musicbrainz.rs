//! MusicBrainz: the queries Repair makes, reading the answers, scoring candidate releases
//! against an album's files, and the field changes a matched release supports.
//!
//! Network-free: requests go through [`Fetch`], which the API crate implements over HTTPS with
//! MusicBrainz's rate limit (one request a second) and tests implement with recorded answers.

use std::collections::BTreeSet;

use serde::Deserialize;

use crate::model::{Album, Change, Check, Confidence, Finding, Source, Track};
use crate::text;

pub const BASE: &str = "https://musicbrainz.org/ws/2";

/// Durations within this many milliseconds count as the same.
const DURATION_SLACK_MS: u64 = 3_000;
/// A release this good is a match on its own…
const SURE: f64 = 0.90;
/// …if the next best is this far behind.
const MARGIN: f64 = 0.10;
/// Below this, no release is taken at all.
const FLOOR: f64 = 0.70;

/// GETs a URL: (status, body).
pub trait Fetch {
    fn get(&self, url: &str) -> Result<(u16, String), String>;

    /// Bytes (cover images). Fetchers that only do text say so.
    fn get_bytes(&self, url: &str) -> Result<(u16, Vec<u8>), String> {
        Err(format!("can't download {url}"))
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct ArtistCredit {
    pub name: String,
    #[serde(default)]
    pub joinphrase: String,
    #[serde(default)]
    pub artist: Option<ArtistRef>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct ArtistRef {
    pub id: String,
    pub name: String,
    #[serde(rename = "sort-name", default)]
    pub sort_name: String,
    /// With `genres`: the genres MusicBrainz users voted for this artist.
    #[serde(default)]
    pub genres: Vec<Genre>,
}

/// A genre and how many MusicBrainz users voted for it.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Genre {
    pub name: String,
    #[serde(default)]
    pub count: u32,
}

/// "Daft Punk feat. Pharrell Williams" from its parts.
pub fn credit_text(credits: &[ArtistCredit]) -> String {
    credits
        .iter()
        .map(|c| format!("{}{}", c.name, c.joinphrase))
        .collect::<String>()
        .trim()
        .to_owned()
}

fn credit_sort(credits: &[ArtistCredit]) -> String {
    credits
        .iter()
        .map(|c| {
            let sort = c
                .artist
                .as_ref()
                .map(|a| a.sort_name.clone())
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| c.name.clone());
            format!("{sort}{}", c.joinphrase)
        })
        .collect::<String>()
        .trim()
        .to_owned()
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Recording {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub length: Option<u64>,
    /// With `recording-level-rels+work-rels`: the works performed.
    #[serde(default)]
    pub relations: Vec<Relation>,
}

/// A relationship: a recording's to the work it performs, or a work's to its composer.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Relation {
    #[serde(rename = "type", default)]
    pub kind: String,
    #[serde(default)]
    pub work: Option<Work>,
    #[serde(default)]
    pub artist: Option<ArtistRef>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Work {
    pub id: String,
    #[serde(default)]
    pub title: String,
    /// With `work-level-rels+artist-rels`: its composer, lyricist…
    #[serde(default)]
    pub relations: Vec<Relation>,
}

impl Recording {
    /// The works this recording performs.
    pub fn works(&self) -> impl Iterator<Item = &Work> {
        self.relations
            .iter()
            .filter(|r| r.kind == "performance")
            .filter_map(|r| r.work.as_ref())
    }

    /// The composers of those works, each once, in order.
    pub fn composers(&self) -> Vec<&ArtistRef> {
        let mut out: Vec<&ArtistRef> = Vec::new();
        for w in self.works() {
            for r in &w.relations {
                if r.kind == "composer"
                    && let Some(a) = &r.artist
                    && !out.iter().any(|o| o.id == a.id)
                {
                    out.push(a);
                }
            }
        }
        out
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct MbTrack {
    pub id: String,
    #[serde(default)]
    pub position: u32,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub length: Option<u64>,
    #[serde(rename = "artist-credit", default)]
    pub artist_credit: Vec<ArtistCredit>,
    #[serde(default)]
    pub recording: Option<Recording>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Medium {
    #[serde(default)]
    pub position: u32,
    #[serde(default)]
    pub format: Option<String>,
    #[serde(rename = "track-count", default)]
    pub track_count: u32,
    #[serde(default)]
    pub tracks: Vec<MbTrack>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct ReleaseGroup {
    pub id: String,
    #[serde(rename = "first-release-date", default)]
    pub first_release_date: Option<String>,
    #[serde(rename = "primary-type", default)]
    pub primary_type: Option<String>,
    /// "Soundtrack", "Compilation", "Live"…
    #[serde(rename = "secondary-types", default)]
    pub secondary_types: Vec<String>,
    /// With `genres`: the genres voted for this album (all its releases).
    #[serde(default)]
    pub genres: Vec<Genre>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct LabelInfo {
    #[serde(rename = "catalog-number", default)]
    pub catalog_number: Option<String>,
    #[serde(default)]
    pub label: Option<Label>,
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Label {
    pub name: String,
}

/// A release, from a search (no tracks) or a lookup (with tracks).
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct Release {
    pub id: String,
    pub title: String,
    #[serde(default)]
    pub date: Option<String>,
    #[serde(default)]
    pub country: Option<String>,
    #[serde(default)]
    pub barcode: Option<String>,
    #[serde(default)]
    pub status: Option<String>,
    /// Search relevance, 0–100 (searches only).
    #[serde(default)]
    pub score: Option<u32>,
    #[serde(rename = "track-count", default)]
    pub track_count: Option<u32>,
    #[serde(rename = "artist-credit", default)]
    pub artist_credit: Vec<ArtistCredit>,
    #[serde(rename = "release-group", default)]
    pub release_group: Option<ReleaseGroup>,
    #[serde(rename = "label-info", default)]
    pub label_info: Vec<LabelInfo>,
    #[serde(default)]
    pub media: Vec<Medium>,
}

impl Release {
    pub fn tracks(&self) -> impl Iterator<Item = (u32, &MbTrack)> {
        self.media
            .iter()
            .flat_map(|m| m.tracks.iter().map(move |t| (m.position.max(1), t)))
    }

    pub fn total_tracks(&self) -> u32 {
        let listed: u32 = self.media.iter().map(|m| m.tracks.len() as u32).sum();
        if listed > 0 {
            listed
        } else {
            self.track_count
                .unwrap_or_else(|| self.media.iter().map(|m| m.track_count).sum())
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
struct SearchAnswer {
    #[serde(default)]
    releases: Vec<Release>,
}

fn escape(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        if "+-&|!(){}[]^\"~*?:\\/".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

/// What goes to MusicBrainz for an album: its title, artist and track count. Nothing else.
pub fn search_url(album: &Album) -> Option<String> {
    let t = album.tracks.first()?;
    let title = t.get("album")?;
    let mut q = format!("release:\"{}\"", escape(title));
    if let Some(artist) = t.get("albumartist").or_else(|| t.get("artist")) {
        q.push_str(&format!(
            " AND artist:\"{}\"",
            escape(text::main_artist(artist))
        ));
    }
    q.push_str(&format!(" AND tracks:{}", album.tracks.len()));
    Some(format!(
        "{BASE}/release?query={}&fmt=json&limit=10",
        encode(&q)
    ))
}

pub fn lookup_url(release_id: &str) -> String {
    format!(
        "{BASE}/release/{}?inc=recordings+artist-credits+labels+release-groups+recording-level-rels+work-rels+work-level-rels+artist-rels+genres&fmt=json",
        encode(release_id)
    )
}

pub fn parse_search(body: &str) -> Result<Vec<Release>, String> {
    serde_json::from_str::<SearchAnswer>(body)
        .map(|a| a.releases)
        .map_err(|e| format!("MusicBrainz answer unreadable: {e}"))
}

pub fn parse_release(body: &str) -> Result<Release, String> {
    serde_json::from_str(body).map_err(|e| format!("MusicBrainz answer unreadable: {e}"))
}

fn similar(a: &str, b: &str) -> f64 {
    let (a, b) = (text::artist_key(a), text::artist_key(b));
    if a == b {
        return 1.0;
    }
    if a.is_empty() || b.is_empty() {
        return 0.0;
    }
    // Shared words over all words.
    let wa: BTreeSet<&str> = a.split(' ').collect();
    let wb: BTreeSet<&str> = b.split(' ').collect();
    wa.intersection(&wb).count() as f64 / wa.union(&wb).count() as f64
}

/// Which release track each file is: by disc and number when both agree on title or length,
/// otherwise by the closest length and title. `None` for files with no counterpart.
pub fn pair<'a>(
    album: &'a Album,
    release: &'a Release,
) -> Vec<(&'a Track, Option<(u32, &'a MbTrack)>)> {
    let rel: Vec<(u32, &MbTrack)> = release.tracks().collect();
    let mut used = BTreeSet::new();
    album
        .tracks
        .iter()
        .map(|t| {
            let disc = t
                .get("discnumber")
                .and_then(text::parse_number)
                .map_or(1, |(d, _)| d);
            let num = t
                .get("tracknumber")
                .and_then(text::parse_number)
                .map(|(n, _)| n);
            let title = t.get("title").unwrap_or_default();
            let fits = |m: &MbTrack| {
                let len_ok = m
                    .length
                    .is_some_and(|l| l.abs_diff(t.duration_ms) <= DURATION_SLACK_MS);
                len_ok || similar(&m.title, title) >= 0.8
            };
            let by_number = rel.iter().enumerate().find(|(i, (d, m))| {
                !used.contains(i) && *d == disc && Some(m.position) == num && fits(m)
            });
            let found = by_number.or_else(|| {
                rel.iter()
                    .enumerate()
                    .filter(|(i, (_, m))| !used.contains(i) && fits(m))
                    .max_by(|(_, (_, a)), (_, (_, b))| {
                        let sa = similar(&a.title, title);
                        let sb = similar(&b.title, title);
                        sa.total_cmp(&sb)
                    })
            });
            match found {
                Some((i, (d, m))) => {
                    used.insert(i);
                    (t, Some((*d, *m)))
                }
                None => (t, None),
            }
        })
        .collect()
}

/// How well a release (looked up, with tracks) fits an album's files, 0–1.
pub fn score(album: &Album, release: &Release) -> f64 {
    score_with(album, release, false)
}

/// As [`score`]. `fingerprinted`: AcoustID put most of the sampled songs on this release, which
/// identifies the recordings, so it stands in for the name evidence (titles, album title,
/// artist). The track count and durations must still fit.
pub fn score_with(album: &Album, release: &Release, fingerprinted: bool) -> f64 {
    if album.tracks.is_empty() {
        return 0.0;
    }
    // A release id already in the tags settles it.
    if album
        .tracks
        .iter()
        .all(|t| t.get("musicbrainz_albumid") == Some(release.id.as_str()))
    {
        return 1.0;
    }
    let n = album.tracks.len() as f64;
    let total = f64::from(release.total_tracks());
    let count = if total == 0.0 {
        0.0
    } else {
        n.min(total) / n.max(total)
    };
    let pairs = pair(album, release);
    let mut durations = 0.0;
    let mut titles = 0.0;
    for (t, m) in &pairs {
        if let Some((_, m)) = m {
            if m.length
                .is_some_and(|l| l.abs_diff(t.duration_ms) <= DURATION_SLACK_MS)
            {
                durations += 1.0;
            }
            titles += similar(&m.title, t.get("title").unwrap_or_default());
        }
    }
    let first = &album.tracks[0];
    let album_title = similar(&release.title, first.get("album").unwrap_or_default());
    let artist = first
        .get("albumartist")
        .or_else(|| first.get("artist"))
        .map_or(0.5, |a| similar(&credit_text(&release.artist_credit), a));
    let names = 0.20 * (titles / n) + 0.15 * album_title + 0.10 * artist;
    let names = if fingerprinted {
        names.max(0.45)
    } else {
        names
    };
    0.25 * count + 0.30 * (durations / n) + names
}

/// The verdict on an album's candidates (each looked up, with tracks).
#[derive(Debug, Clone, PartialEq)]
pub enum Verdict {
    /// One release clearly fits.
    Match {
        release: Box<Release>,
        score: f64,
    },
    /// Several fit about as well: for the AI (or the owner) to decide.
    Close {
        candidates: Vec<(Release, f64)>,
    },
    None,
}

pub fn decide(album: &Album, candidates: Vec<Release>) -> Verdict {
    decide_with(album, candidates, &[])
}

/// As [`decide`], with the releases AcoustID fingerprints point to.
pub fn decide_with(album: &Album, candidates: Vec<Release>, fingerprinted: &[String]) -> Verdict {
    let mut scored: Vec<(Release, f64)> = candidates
        .into_iter()
        .map(|r| {
            let s = score_with(album, &r, fingerprinted.contains(&r.id));
            (r, s)
        })
        .collect();
    scored.sort_by(|a, b| b.1.total_cmp(&a.1));
    match scored.as_slice() {
        [] => Verdict::None,
        [(_, best), ..] if *best < FLOOR => Verdict::None,
        [(_, best)] if *best >= SURE => {
            let (release, score) = scored.remove(0);
            Verdict::Match {
                release: Box::new(release),
                score,
            }
        }
        [(_, best), (_, next), ..] if *best >= SURE && best - next >= MARGIN => {
            let (release, score) = scored.remove(0);
            Verdict::Match {
                release: Box::new(release),
                score,
            }
        }
        _ => Verdict::Close {
            candidates: scored
                .into_iter()
                .filter(|(_, s)| *s >= FLOOR)
                .take(4)
                .collect(),
        },
    }
}

/// The changes a matched release supports. Only values the release states; a field the release
/// doesn't give is left alone. `confidence` comes from how the release was chosen.
pub fn propose(album: &Album, release: &Release, confidence: Confidence) -> Option<Finding> {
    propose_styled(album, release, confidence, false)
}

/// As [`propose`]; with `original_year` the year field gets the release group's first release
/// date (the original's) where MusicBrainz gives one.
pub fn propose_styled(
    album: &Album,
    release: &Release,
    confidence: Confidence,
    original_year: bool,
) -> Option<Finding> {
    let source = Source::MusicBrainz {
        release: release.id.clone(),
    };
    let album_artist = credit_text(&release.artist_credit);
    let album_artist_sort = credit_sort(&release.artist_credit);
    let label = release
        .label_info
        .iter()
        .find_map(|l| l.label.as_ref().map(|x| x.name.clone()));
    let catalog = release
        .label_info
        .iter()
        .find_map(|l| l.catalog_number.clone());
    let discs = release.media.len().max(1) as u32;
    let mut changes = Vec::new();
    let mut set = |t: &Track, field: &str, value: Option<String>| {
        let Some(v) = value.filter(|v| !v.trim().is_empty()) else {
            return;
        };
        let before = t.values(field);
        if before.len() == 1 && before[0] == v {
            return;
        }
        changes.push(Change {
            track_id: t.id,
            field: field.to_owned(),
            before,
            after: vec![v],
        });
    };
    let mut unmatched = Vec::new();
    // Many-valued fields (composers), joined to `changes` after.
    let mut lists: Vec<Change> = Vec::new();
    for (t, m) in pair(album, release) {
        let Some((disc, m)) = m else {
            unmatched.push(t.id);
            continue;
        };
        let medium = release.media.iter().find(|x| x.position.max(1) == disc);
        set(t, "title", Some(m.title.clone()));
        let artist = if m.artist_credit.is_empty() {
            album_artist.clone()
        } else {
            credit_text(&m.artist_credit)
        };
        set(t, "artist", Some(artist));
        set(t, "album", Some(release.title.clone()));
        set(t, "albumartist", Some(album_artist.clone()));
        set(t, "albumartistsort", Some(album_artist_sort.clone()));
        set(t, "tracknumber", Some(m.position.to_string()));
        set(
            t,
            "tracktotal",
            medium.map(|x| x.tracks.len().max(x.track_count as usize).to_string()),
        );
        if discs > 1 {
            set(t, "discnumber", Some(disc.to_string()));
            set(t, "disctotal", Some(discs.to_string()));
        }
        let first = release
            .release_group
            .as_ref()
            .and_then(|g| g.first_release_date.clone());
        set(
            t,
            "date",
            if original_year {
                first.clone().or_else(|| release.date.clone())
            } else {
                release.date.clone()
            },
        );
        set(
            t,
            "originaldate",
            release
                .release_group
                .as_ref()
                .and_then(|g| g.first_release_date.clone()),
        );
        set(t, "label", label.clone());
        set(t, "catalognumber", catalog.clone());
        set(t, "barcode", release.barcode.clone());
        set(t, "musicbrainz_albumid", Some(release.id.clone()));
        set(
            t,
            "musicbrainz_releasegroupid",
            release.release_group.as_ref().map(|g| g.id.clone()),
        );
        // Classical: who wrote it, from the performed work's composer relationship.
        if let Some(r) = &m.recording {
            let composers = r.composers();
            let mut many = |field: &str, values: Vec<String>| {
                if values.is_empty() || t.values(field) == values {
                    return;
                }
                lists.push(Change {
                    track_id: t.id,
                    field: field.to_owned(),
                    before: t.values(field),
                    after: values,
                });
            };
            many(
                "composer",
                composers.iter().map(|a| a.name.clone()).collect(),
            );
            many(
                "composersort",
                composers
                    .iter()
                    .map(|a| {
                        if a.sort_name.is_empty() {
                            a.name.clone()
                        } else {
                            a.sort_name.clone()
                        }
                    })
                    .collect(),
            );
            many(
                "musicbrainz_workid",
                r.works().map(|w| w.id.clone()).collect(),
            );
        }
        // Picard's convention, which the tag writer follows: MUSICBRAINZ_TRACKID holds the
        // recording id (the release track id has no field of its own here).
        set(
            t,
            "musicbrainz_trackid",
            m.recording.as_ref().map(|r| r.id.clone()),
        );
        set(
            t,
            "musicbrainz_albumartistid",
            release
                .artist_credit
                .first()
                .and_then(|c| c.artist.as_ref())
                .map(|a| a.id.clone()),
        );
    }
    // Together with the song's other changes, for one finding per song in order.
    for l in lists {
        let at = changes
            .iter()
            .rposition(|c| c.track_id == l.track_id)
            .map_or(changes.len(), |i| i + 1);
        changes.insert(at, l);
    }
    if changes.is_empty() {
        return None;
    }
    let date = release.date.clone().unwrap_or_default();
    let mut reason = format!(
        "Matches “{}” by {}{} on MusicBrainz",
        release.title,
        album_artist,
        if date.is_empty() {
            String::new()
        } else {
            format!(" ({date})")
        },
    );
    if !unmatched.is_empty() {
        reason.push_str(&format!(
            "; {} song(s) not on that release left alone",
            unmatched.len()
        ));
    }
    let mut tracks: Vec<i64> = changes.iter().map(|c| c.track_id).collect();
    tracks.dedup();
    Some(Finding {
        album_id: album.id,
        check: Check::Identified,
        confidence,
        source,
        reason,
        changes,
        tracks,
    })
}

/// Search, look up the candidates, decide. Costs 1 + candidates requests.
pub fn identify(
    album: &Album,
    fetch: &dyn Fetch,
    max_candidates: usize,
) -> Result<Verdict, String> {
    identify_with(album, fetch, max_candidates, &[])
}

/// As [`identify`], with release ids found another way (AcoustID fingerprints) looked up first,
/// so an album with tags too poor to search for can still be matched. They are scored like any
/// other candidate.
pub fn identify_with(
    album: &Album,
    fetch: &dyn Fetch,
    max_candidates: usize,
    also: &[String],
) -> Result<Verdict, String> {
    let mut ids: Vec<String> = also.to_vec();
    if let Some(url) = search_url(album) {
        let (status, body) = fetch.get(&url)?;
        if status != 200 {
            return Err(format!("MusicBrainz answered {status}"));
        }
        let mut found = parse_search(&body)?;
        found.retain(|r| r.score.unwrap_or(100) >= 50);
        found.truncate(max_candidates);
        for r in found {
            if !ids.contains(&r.id) {
                ids.push(r.id);
            }
        }
    }
    let mut full = Vec::new();
    for id in ids {
        let (status, body) = fetch.get(&lookup_url(&id))?;
        if status == 200 {
            full.push(parse_release(&body)?);
        }
    }
    Ok(decide_with(album, full, also))
}
