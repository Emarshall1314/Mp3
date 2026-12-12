//! Auto mixes in the library (docs/AUTO_MIXES.md): gathering the snapshot generators read, in
//! one read, and keeping editions, feedback and exclusions.

use std::collections::{HashMap, HashSet};

use cadenza_mixes::engine::Edition;
use cadenza_mixes::keys::Key;
use cadenza_mixes::snapshot::{Album, Exclusions, Feat, PastEdition, Play, Snapshot, Track};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::{Library, Result, TRACK_COLUMNS, TrackRow, track_row};

/// The tag fields threads and releases are drawn from.
const CREDIT_FIELDS: &[&str] = &[
    "producer",
    "composer",
    "lyricist",
    "conductor",
    "performer:orchestra",
    "label",
    "mood",
    "releasecountry",
];

/// An edition as lists show it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditionSummary {
    pub id: i64,
    pub mix_id: String,
    pub period: String,
    pub title: String,
    pub subtitle: String,
    pub header: Option<String>,
    pub tint: Option<String>,
    pub topic: Option<String>,
    pub still_learning: bool,
    pub params: String,
    pub art: Vec<String>,
    pub duration_ms: i64,
    pub track_count: i64,
    /// Ms since the epoch.
    pub created_at: i64,
    pub pinned: bool,
}

/// One track of an edition, present here (or not yet: synced from a device that has it).
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditionTrack {
    pub pos: i64,
    pub audio_hash: String,
    pub reason: String,
    pub track: Option<TrackRow>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EditionDetail {
    pub edition: EditionSummary,
    pub tracks: Vec<EditionTrack>,
}

/// An edition to store, from this device or another.
#[derive(Debug, Clone, PartialEq)]
pub struct NewEdition {
    pub mix_id: String,
    pub period: String,
    pub title: String,
    pub subtitle: String,
    pub header: Option<String>,
    pub tint: Option<String>,
    pub topic: Option<String>,
    pub still_learning: bool,
    pub params: String,
    pub art: Vec<String>,
    pub duration_ms: i64,
    pub created_at: i64,
    /// (audio hash, reason), in order.
    pub items: Vec<(String, String)>,
    /// Came through sync (so it isn't sent back).
    pub synced: bool,
}

impl NewEdition {
    pub fn from_edition(e: &Edition, params: String, created_at: i64) -> Self {
        Self {
            mix_id: e.mix_id.clone(),
            period: e.period.clone(),
            title: e.title.clone(),
            subtitle: e.subtitle.clone(),
            header: e.header.clone(),
            tint: e.tint.clone(),
            topic: e.topic.clone(),
            still_learning: e.still_learning,
            params,
            art: e.art.clone(),
            duration_ms: e.duration_ms,
            created_at,
            items: e
                .items
                .iter()
                .map(|i| (i.audio_hash.clone(), i.reason.clone()))
                .collect(),
            synced: false,
        }
    }
}

/// What an exclusion keeps out.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Exclusion {
    /// `track` (audio hash), `artist`, `album` (album id) or `genre`.
    pub kind: String,
    pub value: String,
    /// `mixes` or `shuffle`.
    pub scope: String,
    /// What to show: the song's title, the album's name...
    #[serde(default)]
    pub label: String,
}

const SUMMARY_COLUMNS: &str = "e.id, e.mix_id, e.period, e.title, e.subtitle, e.header, e.tint, \
    e.topic, e.still_learning, e.params, e.art, e.duration_ms, \
    (SELECT COUNT(*) FROM mix_items i WHERE i.edition_id = e.id AND i.removed = 0), \
    e.created_at, e.pinned";

fn summary_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<EditionSummary> {
    let art: String = r.get(10)?;
    Ok(EditionSummary {
        id: r.get(0)?,
        mix_id: r.get(1)?,
        period: r.get(2)?,
        title: r.get(3)?,
        subtitle: r.get(4)?,
        header: r.get(5)?,
        tint: r.get(6)?,
        topic: r.get(7)?,
        still_learning: r.get(8)?,
        params: r.get(9)?,
        art: serde_json::from_str(&art).unwrap_or_default(),
        duration_ms: r.get(11)?,
        track_count: r.get(12)?,
        created_at: r.get(13)?,
        pinned: r.get(14)?,
    })
}

impl Library {
    /// Everything generators read, in one read transaction.
    pub fn mix_snapshot(&self, now: i64, utc_offset_min: i32) -> Result<Snapshot> {
        self.db.read(move |c| {
            let mut s = c.prepare(
                "SELECT t.id, t.uid, t.audio_hash, t.title, t.artist, t.album, t.album_id,
                    t.albumartist, t.genre, t.year, t.track_no, t.disc_no, t.duration_ms,
                    t.added_at, COALESCE(u.favourite, 0), COALESCE(a.art_hash, t.art_hash),
                    f.bpm, f.bpm_conf, f.tempo_steady, f.key, f.key_conf, f.energy, f.lra,
                    f.brightness, f.colour_family, f.colour_share, f.colour_l, f.colour_h,
                    f.original_year, f.original_date, COALESCE(f.broken, 0)
                 FROM tracks t
                 LEFT JOIN user_data u ON u.track_uid = t.uid
                 LEFT JOIN albums a ON a.id = t.album_id
                 LEFT JOIN track_features f ON f.audio_hash = t.audio_hash
                 WHERE t.missing_since IS NULL ORDER BY t.id",
            )?;
            let mut tracks: Vec<Track> = s
                .query_map([], |r| {
                    let key: Option<String> = r.get(19)?;
                    Ok(Track {
                        id: r.get(0)?,
                        uid: r.get(1)?,
                        audio_hash: r.get(2)?,
                        title: r.get(3)?,
                        artist: r.get(4)?,
                        album: r.get(5)?,
                        album_id: r.get(6)?,
                        albumartist: r.get(7)?,
                        genre: r.get(8)?,
                        year: r.get(9)?,
                        track_no: r.get(10)?,
                        disc_no: r.get(11)?,
                        duration_ms: r.get(12)?,
                        added_at: r.get(13)?,
                        favourite: r.get(14)?,
                        art: r.get(15)?,
                        f: Feat {
                            bpm: r.get(16)?,
                            bpm_conf: r.get::<_, Option<f32>>(17)?.unwrap_or(0.0),
                            tempo_steady: r.get(18)?,
                            key: key.as_deref().and_then(Key::parse),
                            key_conf: r.get::<_, Option<f32>>(20)?.unwrap_or(0.0),
                            energy: r.get(21)?,
                            lra: r.get(22)?,
                            brightness: r.get(23)?,
                            colour_family: r.get(24)?,
                            colour_share: r.get(25)?,
                            colour_l: r.get(26)?,
                            colour_h: r.get(27)?,
                            original_year: r.get(28)?,
                            original_date: r.get(29)?,
                            broken: r.get(30)?,
                        },
                        credits: HashMap::new(),
                        skip_shuffle: false,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            let by_id: HashMap<i64, usize> = tracks.iter().enumerate().map(|(i, t)| (t.id, i)).collect();
            let by_uid: HashMap<String, usize> =
                tracks.iter().enumerate().map(|(i, t)| (t.uid.clone(), i)).collect();
            let by_hash: HashMap<String, usize> =
                tracks.iter().enumerate().map(|(i, t)| (t.audio_hash.clone(), i)).collect();
            // Credits, and release types per album.
            let mut release_types: HashMap<i64, HashSet<String>> = HashMap::new();
            {
                let fields = CREDIT_FIELDS
                    .iter()
                    .map(|f| format!("'{f}'"))
                    .collect::<Vec<_>>()
                    .join(",");
                let mut s = c.prepare(&format!(
                    "SELECT g.track_id, g.field, g.value, t.album_id FROM tags g
                     JOIN tracks t ON t.id = g.track_id
                     WHERE t.missing_since IS NULL AND (g.field IN ({fields}) OR g.field = 'releasetype')"
                ))?;
                let mut rows = s.query([])?;
                while let Some(r) = rows.next()? {
                    let id: i64 = r.get(0)?;
                    let field: String = r.get(1)?;
                    let value: String = r.get(2)?;
                    if field == "releasetype" {
                        if let Some(a) = r.get::<_, Option<i64>>(3)? {
                            for v in value.split([';', '/', ',']) {
                                let v = v.trim().to_lowercase();
                                if !v.is_empty() {
                                    release_types.entry(a).or_default().insert(v);
                                }
                            }
                        }
                    } else if let Some(&i) = by_id.get(&id) {
                        tracks[i].credits.entry(field).or_default().push(value);
                    }
                }
            }
            // Exclusions.
            let mut exclusions = Exclusions::default();
            {
                let mut s = c.prepare("SELECT kind, value, scope FROM exclusions")?;
                let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?)))?;
                for row in rows {
                    let (kind, value, scope) = row?;
                    match (kind.as_str(), scope.as_str()) {
                        ("track", "shuffle") => {
                            if let Some(&i) = by_hash.get(&value) {
                                tracks[i].skip_shuffle = true;
                            }
                        }
                        ("track", "mixes") => {
                            if let Some(&i) = by_hash.get(&value) {
                                exclusions.tracks.insert(tracks[i].uid.clone());
                            }
                        }
                        ("artist", "mixes") => {
                            exclusions.artists.insert(value);
                        }
                        ("album", "mixes") => {
                            if let Ok(a) = value.parse() {
                                exclusions.albums.insert(a);
                            }
                        }
                        ("genre", "mixes") => {
                            exclusions.genres.insert(value);
                        }
                        _ => {}
                    }
                }
            }
            let mut s = c.prepare(
                "SELECT a.id, a.title, a.albumartist, a.year, a.track_count, a.compilation,
                    a.release_group_mbid, a.added_at FROM albums a",
            )?;
            let albums: Vec<Album> = s
                .query_map([], |r| {
                    let id: i64 = r.get(0)?;
                    Ok(Album {
                        id,
                        title: r.get(1)?,
                        albumartist: r.get(2)?,
                        year: r.get(3)?,
                        original_year: None,
                        original_date: None,
                        track_count: r.get(4)?,
                        compilation: r.get(5)?,
                        release_types: Vec::new(),
                        release_group: r.get(6)?,
                        added_at: r.get(7)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?;
            let mut albums = albums;
            // Original years from the feature table (the earliest among each album's tracks).
            let mut original: HashMap<i64, (Option<i32>, Option<String>)> = HashMap::new();
            for t in &tracks {
                if let Some(a) = t.album_id {
                    let e = original.entry(a).or_insert((None, None));
                    if t.f.original_year.is_some() && (e.0.is_none() || t.f.original_year < e.0) {
                        *e = (t.f.original_year, t.f.original_date.clone());
                    }
                }
            }
            for a in &mut albums {
                if let Some((y, d)) = original.get(&a.id) {
                    a.original_year = *y;
                    a.original_date = d.clone();
                }
                if let Some(types) = release_types.remove(&a.id) {
                    let mut v: Vec<String> = types.into_iter().collect();
                    v.sort();
                    a.release_types = v;
                }
            }
            let mut s = c.prepare(
                "SELECT track_uid, at, utc_offset_min, device, source, source_id, completed, skipped
                 FROM play_events ORDER BY at, id",
            )?;
            let mut plays = Vec::new();
            let mut rows = s.query([])?;
            while let Some(r) = rows.next()? {
                let uid: String = r.get(0)?;
                let Some(&track) = by_uid.get(&uid) else { continue };
                plays.push(Play {
                    track,
                    at: r.get(1)?,
                    utc_offset_min: r.get(2)?,
                    device: r.get(3)?,
                    source: r.get(4)?,
                    source_id: r.get(5)?,
                    completed: r.get(6)?,
                    skipped: r.get(7)?,
                });
            }
            // Past editions, newest first, with their tracks as local uids.
            let mut past: HashMap<String, Vec<PastEdition>> = HashMap::new();
            {
                let mut s = c.prepare(
                    "SELECT e.id, e.mix_id, e.period, e.created_at, e.topic FROM mix_editions e
                     ORDER BY e.created_at DESC",
                )?;
                let editions: Vec<(i64, String, String, i64, Option<String>)> = s
                    .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?
                    .collect::<rusqlite::Result<_>>()?;
                let mut items = c.prepare("SELECT audio_hash FROM mix_items WHERE edition_id = ? ORDER BY pos")?;
                for (id, mix, period, created, topic) in editions {
                    let hashes: Vec<String> =
                        items.query_map([id], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
                    past.entry(mix).or_default().push(PastEdition {
                        period,
                        // Editions keep ms; the engine counts in seconds.
                        created_at: created / 1000,
                        track_uids: hashes
                            .iter()
                            .filter_map(|h| by_hash.get(h).map(|&i| tracks[i].uid.clone()))
                            .collect(),
                        topic,
                    });
                }
            }
            let mut never_in: HashMap<String, HashSet<String>> = HashMap::new();
            {
                let mut s = c.prepare("SELECT mix_id, audio_hash FROM mix_feedback")?;
                let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
                for row in rows {
                    let (mix, hash) = row?;
                    if let Some(&i) = by_hash.get(&hash) {
                        never_in.entry(mix).or_default().insert(tracks[i].uid.clone());
                    }
                }
            }
            Ok(Snapshot {
                tracks,
                albums,
                plays,
                now,
                utc_offset_min,
                past,
                never_in,
                exclusions,
            })
        })
    }

    /// Stores an edition. For a (mix, period) that already has one, the one made first stays
    /// (unless the stored one is replaced by a refresh from this device: `replace`). Then each mix
    /// keeps its newest `keep` editions plus pinned ones. The stored edition's id, or none if an
    /// earlier one was kept.
    pub fn store_edition(&self, e: NewEdition, replace: bool, keep: usize) -> Result<Option<i64>> {
        self.db.write(move |tx| {
            let existing: Option<(i64, i64)> = tx
                .query_row(
                    "SELECT id, created_at FROM mix_editions WHERE mix_id = ? AND period = ?",
                    params![e.mix_id, e.period],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .optional()?;
            let mut pinned = false;
            if let Some((id, created)) = existing {
                if !replace && created <= e.created_at {
                    return Ok(None);
                }
                pinned = tx.query_row("SELECT pinned FROM mix_editions WHERE id = ?", [id], |r| r.get(0))?;
                tx.execute("DELETE FROM mix_editions WHERE id = ?", [id])?;
            }
            tx.execute(
                "INSERT INTO mix_editions (mix_id, period, title, subtitle, header, tint, topic,
                    still_learning, params, art, duration_ms, created_at, pinned, synced)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    e.mix_id,
                    e.period,
                    e.title,
                    e.subtitle,
                    e.header,
                    e.tint,
                    e.topic,
                    e.still_learning,
                    e.params,
                    serde_json::to_string(&e.art).unwrap_or_else(|_| "[]".into()),
                    e.duration_ms,
                    e.created_at,
                    pinned,
                    e.synced
                ],
            )?;
            let id = tx.last_insert_rowid();
            let mut ins = tx.prepare_cached(
                "INSERT INTO mix_items (edition_id, pos, audio_hash, reason) VALUES (?, ?, ?, ?)",
            )?;
            for (pos, (hash, reason)) in e.items.iter().enumerate() {
                ins.execute(params![id, pos as i64, hash, reason])?;
            }
            // Older editions beyond the newest `keep` go, unless pinned.
            tx.execute(
                "DELETE FROM mix_editions WHERE mix_id = ?1 AND pinned = 0 AND id NOT IN (
                    SELECT id FROM mix_editions WHERE mix_id = ?1 ORDER BY created_at DESC LIMIT ?2)",
                params![e.mix_id, keep as i64],
            )?;
            Ok(Some(id))
        })
    }

    /// Editions of one mix (or all), newest first.
    pub fn editions(&self, mix_id: Option<&str>) -> Result<Vec<EditionSummary>> {
        let mix = mix_id.map(str::to_owned);
        self.db.read(move |c| {
            let sql = format!(
                "SELECT {SUMMARY_COLUMNS} FROM mix_editions e
                 WHERE (?1 IS NULL OR e.mix_id = ?1) ORDER BY e.created_at DESC"
            );
            let mut s = c.prepare(&sql)?;
            let rows = s.query_map([mix], summary_row)?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// An edition with its tracks (removed ones left out).
    pub fn edition(&self, id: i64) -> Result<EditionDetail> {
        self.db.read(move |c| {
            let edition = c.query_row(
                &format!("SELECT {SUMMARY_COLUMNS} FROM mix_editions e WHERE e.id = ?"),
                [id],
                summary_row,
            )?;
            let mut s = c.prepare(
                "SELECT pos, audio_hash, reason FROM mix_items WHERE edition_id = ? AND removed = 0 ORDER BY pos",
            )?;
            let items: Vec<(i64, String, String)> = s
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                .collect::<rusqlite::Result<_>>()?;
            let mut row = c.prepare(&format!(
                "SELECT {TRACK_COLUMNS} FROM tracks t LEFT JOIN user_data u ON u.track_uid = t.uid
                 WHERE t.audio_hash = ? AND t.missing_since IS NULL ORDER BY t.id LIMIT 1"
            ))?;
            let mut tracks = Vec::new();
            for (pos, hash, reason) in items {
                let track = row.query_row([&hash], track_row).optional()?;
                tracks.push(EditionTrack {
                    pos,
                    audio_hash: hash,
                    reason,
                    track,
                });
            }
            Ok(EditionDetail { edition, tracks })
        })
    }

    pub fn set_edition_pinned(&self, id: i64, pinned: bool) -> Result<()> {
        self.db.write(move |tx| {
            tx.execute(
                "UPDATE mix_editions SET pinned = ? WHERE id = ?",
                params![pinned, id],
            )?;
            Ok(())
        })
    }

    /// Pins the edition of (mix, period), when it's here (from sync).
    pub fn set_edition_pinned_by_period(
        &self,
        mix: &str,
        period: &str,
        pinned: bool,
    ) -> Result<()> {
        let (mix, period) = (mix.to_owned(), period.to_owned());
        self.db.write(move |tx| {
            tx.execute(
                "UPDATE mix_editions SET pinned = ? WHERE mix_id = ? AND period = ?",
                params![pinned, mix, period],
            )?;
            Ok(())
        })
    }

    /// Takes a track out of this edition only.
    pub fn remove_from_edition(&self, id: i64, pos: i64) -> Result<()> {
        self.db.write(move |tx| {
            tx.execute(
                "UPDATE mix_items SET removed = 1 WHERE edition_id = ? AND pos = ?",
                params![id, pos],
            )?;
            Ok(())
        })
    }

    /// "Never suggest in this mix" (or taken back).
    pub fn set_never_in_mix(&self, mix_id: &str, audio_hash: &str, never: bool) -> Result<()> {
        let (mix, hash) = (mix_id.to_owned(), audio_hash.to_owned());
        self.db.write(move |tx| {
            if never {
                tx.execute(
                    "INSERT OR IGNORE INTO mix_feedback (mix_id, audio_hash, at) VALUES (?, ?, ?)",
                    params![mix, hash, crate::db::now()],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM mix_feedback WHERE mix_id = ? AND audio_hash = ?",
                    params![mix, hash],
                )?;
            }
            Ok(())
        })
    }

    /// Exclusions with what they name.
    pub fn exclusions(&self) -> Result<Vec<Exclusion>> {
        self.db.read(|c| {
            let mut s = c.prepare(
                "SELECT x.kind, x.value, x.scope,
                    CASE x.kind
                      WHEN 'track' THEN (SELECT t.title || ' — ' || t.artist FROM tracks t WHERE t.audio_hash = x.value LIMIT 1)
                      WHEN 'album' THEN (SELECT a.title || ' — ' || a.albumartist FROM albums a WHERE a.id = CAST(x.value AS INTEGER))
                      ELSE x.value END
                 FROM exclusions x ORDER BY x.scope, x.kind, 4",
            )?;
            let rows = s.query_map([], |r| {
                Ok(Exclusion {
                    kind: r.get(0)?,
                    value: r.get(1)?,
                    scope: r.get(2)?,
                    label: r.get::<_, Option<String>>(3)?.unwrap_or_default(),
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    pub fn set_exclusion(&self, x: &Exclusion, on: bool) -> Result<()> {
        let x = x.clone();
        self.db.write(move |tx| {
            if on {
                tx.execute(
                    "INSERT OR IGNORE INTO exclusions (kind, value, scope) VALUES (?, ?, ?)",
                    params![x.kind, x.value, x.scope],
                )?;
            } else {
                tx.execute(
                    "DELETE FROM exclusions WHERE kind = ? AND value = ? AND scope = ?",
                    params![x.kind, x.value, x.scope],
                )?;
            }
            Ok(())
        })
    }

    /// Of `ids`, those marked "skip when shuffling".
    pub fn skipped_when_shuffling(&self, ids: &[i64]) -> Result<HashSet<i64>> {
        let ids = ids.to_vec();
        self.db.read(move |c| {
            let mut s = c.prepare(
                "SELECT t.id FROM tracks t JOIN exclusions x
                   ON x.kind = 'track' AND x.scope = 'shuffle' AND x.value = t.audio_hash",
            )?;
            let marked: HashSet<i64> = s
                .query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?;
            Ok(ids.into_iter().filter(|i| marked.contains(i)).collect())
        })
    }

    /// Editions made here and not yet sent to other devices.
    pub fn unsynced_editions(&self) -> Result<Vec<i64>> {
        self.db.read(|c| {
            let mut s =
                c.prepare("SELECT id FROM mix_editions WHERE synced = 0 ORDER BY created_at")?;
            let rows = s.query_map([], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<i64>>>()?)
        })
    }

    pub fn mark_edition_synced(&self, id: i64) -> Result<()> {
        self.db.write(move |tx| {
            tx.execute("UPDATE mix_editions SET synced = 1 WHERE id = ?", [id])?;
            Ok(())
        })
    }

    /// The edition's items as stored (all, removed ones too), for syncing.
    pub fn edition_items(&self, id: i64) -> Result<Vec<(String, String)>> {
        self.db.read(move |c| {
            let mut s = c.prepare(
                "SELECT audio_hash, reason FROM mix_items WHERE edition_id = ? ORDER BY pos",
            )?;
            let rows = s.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }
}
