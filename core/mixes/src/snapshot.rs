//! What generators read: present tracks with their features and credits, albums, every listen,
//! the previous editions of each mix, feedback and exclusions. The library gathers it in one
//! read; tests build it directly (`testlib`).

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::keys::Key;

/// One present track.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Track {
    pub id: i64,
    /// Stable across moves and rescans; editions name tracks by it.
    pub uid: String,
    /// The same on every device; editions sync by it.
    pub audio_hash: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<i64>,
    pub albumartist: String,
    pub genre: String,
    pub year: Option<i32>,
    pub track_no: Option<i32>,
    pub disc_no: Option<i32>,
    pub duration_ms: i64,
    /// Seconds since the epoch.
    pub added_at: i64,
    pub favourite: bool,
    pub art: Option<String>,
    pub f: Feat,
    /// Credits and other tags threads are drawn from: producer, composer, lyricist, conductor,
    /// performer:orchestra, label, mood, releasecountry. Several values each.
    pub credits: HashMap<String, Vec<String>>,
    /// "Skip when shuffling" (also kept out of mixes).
    pub skip_shuffle: bool,
}

/// A track's audio features (the feature table).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Feat {
    pub bpm: Option<f32>,
    pub bpm_conf: f32,
    pub tempo_steady: Option<bool>,
    pub key: Option<Key>,
    pub key_conf: f32,
    pub energy: Option<f32>,
    pub lra: Option<f32>,
    pub brightness: Option<f32>,
    pub colour_family: Option<String>,
    pub colour_share: Option<f32>,
    pub colour_l: Option<f32>,
    pub colour_h: Option<f32>,
    pub original_year: Option<i32>,
    pub original_date: Option<String>,
    pub broken: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Album {
    pub id: i64,
    pub title: String,
    pub albumartist: String,
    pub year: Option<i32>,
    pub original_year: Option<i32>,
    pub original_date: Option<String>,
    pub track_count: i32,
    pub compilation: bool,
    /// MusicBrainz release type tags, lower case: "album", "ep", "single", "live", "compilation".
    pub release_types: Vec<String>,
    pub release_group: Option<String>,
    pub added_at: i64,
}

/// One listen.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Play {
    /// Index into `Snapshot::tracks`.
    pub track: usize,
    pub at: i64,
    pub utc_offset_min: Option<i32>,
    pub device: Option<String>,
    pub source: Option<String>,
    pub source_id: Option<String>,
    pub completed: bool,
    pub skipped: Option<bool>,
}

/// A previous edition of a mix, as far as the next refresh cares.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PastEdition {
    pub period: String,
    pub created_at: i64,
    pub track_uids: Vec<String>,
    /// What the edition was about (a Common Thread's thread, a Colour Mix's family, a Career
    /// Retrospective's artist), so it isn't repeated too soon.
    pub topic: Option<String>,
}

/// Kept out of every mix.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Exclusions {
    pub tracks: HashSet<String>,
    pub artists: HashSet<String>,
    pub albums: HashSet<i64>,
    pub genres: HashSet<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub tracks: Vec<Track>,
    pub albums: Vec<Album>,
    /// Oldest first.
    pub plays: Vec<Play>,
    /// Seconds since the epoch.
    pub now: i64,
    /// This device's UTC offset now (minutes east): for listens that don't record one, and for
    /// "today".
    pub utc_offset_min: i32,
    /// Per mix id, newest first.
    pub past: HashMap<String, Vec<PastEdition>>,
    /// Per mix id: track uids "never suggest in this mix".
    pub never_in: HashMap<String, HashSet<String>>,
    pub exclusions: Exclusions,
}

impl Snapshot {
    /// Indexes built once per run.
    pub fn index(&self) -> Index {
        let mut by_uid = HashMap::new();
        let mut by_album: HashMap<i64, Vec<usize>> = HashMap::new();
        for (i, t) in self.tracks.iter().enumerate() {
            by_uid.insert(t.uid.clone(), i);
            if let Some(a) = t.album_id {
                by_album.entry(a).or_default().push(i);
            }
        }
        for list in by_album.values_mut() {
            list.sort_by_key(|&i| {
                let t = &self.tracks[i];
                (t.disc_no.unwrap_or(1), t.track_no.unwrap_or(i32::MAX), t.id)
            });
        }
        let mut plays_of: Vec<Vec<usize>> = vec![Vec::new(); self.tracks.len()];
        for (p, play) in self.plays.iter().enumerate() {
            if let Some(list) = plays_of.get_mut(play.track) {
                list.push(p);
            }
        }
        let albums = self
            .albums
            .iter()
            .enumerate()
            .map(|(i, a)| (a.id, i))
            .collect();
        Index {
            by_uid,
            by_album,
            plays_of,
            albums,
        }
    }

    /// Days between the first listen and now (0 with none).
    pub fn history_days(&self) -> i64 {
        self.plays
            .first()
            .map_or(0, |p| (self.now - p.at).max(0) / 86_400)
    }
}

#[derive(Debug, Clone, Default)]
pub struct Index {
    pub by_uid: HashMap<String, usize>,
    /// Album id → its tracks, in disc and track order.
    pub by_album: HashMap<i64, Vec<usize>>,
    /// Track index → its listens (indexes into `plays`), oldest first.
    pub plays_of: Vec<Vec<usize>>,
    /// Album id → index into `albums`.
    pub albums: HashMap<i64, usize>,
}
