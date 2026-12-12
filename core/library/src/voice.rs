//! What voice control needs from the library: every name it might hear, and albums played in a
//! window of time (for "the album with the blue cover I had on last week").

use rusqlite::params;
use serde::Serialize;

use crate::{Library, Result};

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct VoiceNames {
    /// (name, sort name, plays)
    pub artists: Vec<(String, String, i64)>,
    pub albums: Vec<VoiceAlbum>,
    /// (id, title, artist, plays)
    pub tracks: Vec<(i64, String, String, i64)>,
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct VoiceAlbum {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub year: Option<i64>,
    pub tracks: i64,
    pub plays: i64,
}

/// An album played within a window, with its cover's colour family.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PlayedAlbum {
    pub id: i64,
    pub title: String,
    pub artist: String,
    pub plays: i64,
    pub last_at: i64,
    pub family: Option<String>,
}

impl Library {
    pub fn voice_names(&self) -> Result<VoiceNames> {
        self.db.read(|c| {
            let mut names = VoiceNames::default();
            let mut s = c.prepare(
                "SELECT t.artist, MIN(t.sort_artist), COALESCE(SUM(u.play_count), 0)
                 FROM tracks t LEFT JOIN user_data u ON u.track_uid = t.uid
                 WHERE t.missing_since IS NULL AND t.artist <> ''
                 GROUP BY t.artist
                 UNION
                 SELECT t.albumartist, COALESCE(MIN(a.sort_artist), ''), COALESCE(SUM(u.play_count), 0)
                 FROM tracks t LEFT JOIN user_data u ON u.track_uid = t.uid
                 LEFT JOIN albums a ON a.id = t.album_id
                 WHERE t.missing_since IS NULL AND t.albumartist <> '' AND t.albumartist <> t.artist
                 GROUP BY t.albumartist",
            )?;
            let mut seen = std::collections::HashMap::<String, usize>::new();
            for row in s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, i64>(2)?)))? {
                let (name, sort, plays) = row?;
                match seen.get(&name) {
                    Some(&i) => names.artists[i].2 += plays,
                    None => {
                        seen.insert(name.clone(), names.artists.len());
                        names.artists.push((name, sort, plays));
                    }
                }
            }
            let mut s = c.prepare(
                "SELECT a.id, a.title, a.albumartist, a.year, a.track_count,
                    COALESCE((SELECT SUM(u.play_count) FROM tracks t JOIN user_data u ON u.track_uid = t.uid
                              WHERE t.album_id = a.id), 0)
                 FROM albums a
                 WHERE EXISTS (SELECT 1 FROM tracks t WHERE t.album_id = a.id AND t.missing_since IS NULL)",
            )?;
            for row in s.query_map([], |r| {
                Ok(VoiceAlbum {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    artist: r.get(2)?,
                    year: r.get(3)?,
                    tracks: r.get(4)?,
                    plays: r.get(5)?,
                })
            })? {
                names.albums.push(row?);
            }
            let mut s = c.prepare(
                "SELECT t.id, t.title, t.artist, COALESCE(u.play_count, 0)
                 FROM tracks t LEFT JOIN user_data u ON u.track_uid = t.uid
                 WHERE t.missing_since IS NULL AND t.title <> ''",
            )?;
            for row in s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))? {
                names.tracks.push(row?);
            }
            let mut s = c.prepare(
                "SELECT DISTINCT genre FROM tracks WHERE missing_since IS NULL AND genre <> '' ORDER BY genre",
            )?;
            for row in s.query_map([], |r| r.get(0))? {
                names.genres.push(row?);
            }
            Ok(names)
        })
    }

    /// Albums with listens between `from` and `to` (unix seconds), most played first.
    pub fn albums_played_between(&self, from: i64, to: i64) -> Result<Vec<PlayedAlbum>> {
        self.db.read(move |c| {
            let mut s = c.prepare(
                "SELECT a.id, a.title, a.albumartist, COUNT(*), MAX(p.at), ac.family
                 FROM play_events p
                 JOIN tracks t ON t.uid = p.track_uid
                 JOIN albums a ON a.id = t.album_id
                 LEFT JOIN art_colours ac ON ac.art_hash = a.art_hash
                 WHERE p.at >= ?1 AND p.at < ?2 AND t.missing_since IS NULL
                 GROUP BY a.id
                 ORDER BY COUNT(*) DESC, MAX(p.at) DESC",
            )?;
            let rows = s.query_map(params![from, to], |r| {
                Ok(PlayedAlbum {
                    id: r.get(0)?,
                    title: r.get(1)?,
                    artist: r.get(2)?,
                    plays: r.get(3)?,
                    last_at: r.get(4)?,
                    family: r.get(5)?,
                })
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    /// Present songs by an artist (as artist or album artist), album by album.
    pub fn songs_of_artist(&self, name: &str) -> Result<Vec<i64>> {
        let name = name.to_owned();
        self.db.read(move |c| {
            let mut s = c.prepare(
                "SELECT t.id FROM tracks t
                 WHERE t.missing_since IS NULL AND (t.artist = ?1 OR t.albumartist = ?1)
                 ORDER BY t.year, t.sort_album, t.disc_no, t.track_no",
            )?;
            let rows = s.query_map(params![name], |r| r.get(0))?;
            rows.collect::<std::result::Result<Vec<i64>, _>>()
                .map_err(Into::into)
        })
    }

    /// Albums first added after `since` (seconds since 1970) that still have songs, oldest
    /// first: what the Library Repair inbox checks.
    pub fn albums_added_since(&self, since: i64) -> Result<Vec<i64>> {
        self.db.read(move |c| {
            let mut s = c.prepare(
                "SELECT a.id FROM albums a
                 WHERE a.added_at > ?1
                   AND EXISTS (SELECT 1 FROM tracks t
                               WHERE t.album_id = a.id AND t.missing_since IS NULL)
                 ORDER BY a.added_at, a.id",
            )?;
            let rows = s.query_map(params![since], |r| r.get(0))?;
            rows.collect::<std::result::Result<Vec<i64>, _>>()
                .map_err(Into::into)
        })
    }

    /// Present songs of an album, in order.
    pub fn songs_of_album(&self, album_id: i64) -> Result<Vec<i64>> {
        self.db.read(move |c| {
            let mut s = c.prepare(
                "SELECT t.id FROM tracks t
                 WHERE t.missing_since IS NULL AND t.album_id = ?1
                 ORDER BY t.disc_no, t.track_no, t.title",
            )?;
            let rows = s.query_map(params![album_id], |r| r.get(0))?;
            rows.collect::<std::result::Result<Vec<i64>, _>>()
                .map_err(Into::into)
        })
    }

    /// Present songs in a genre (case-insensitive) and decade, for "play some 90s jazz".
    /// Songs that fit a loose request, with what the queue builder needs to spread them
    /// out: a genre, a decade, and a feeling as measured ranges (energy, tempo, key). Songs
    /// not yet analysed can't be matched to a feeling, so a feeling only finds analysed ones.
    pub fn voice_pool(
        &self,
        genre: Option<&str>,
        decade: Option<i64>,
        feel: Option<Feel>,
    ) -> Result<Vec<PoolRow>> {
        let genre = genre.map(str::to_owned);
        self.db.read(move |c| {
            let (e0, e1, b0, b1, minor) = match feel {
                Some(f) => (
                    Some(f.energy.0),
                    Some(f.energy.1),
                    Some(f.bpm.0),
                    Some(f.bpm.1),
                    f.minor,
                ),
                None => (None, None, None, None, None),
            };
            let mut s = c.prepare(
                "SELECT t.id, t.artist, t.album_id, t.duration_ms FROM tracks t
                 LEFT JOIN track_features f ON f.audio_hash = t.audio_hash
                 WHERE t.missing_since IS NULL
                   AND (?1 IS NULL OR t.genre = ?1 COLLATE NOCASE)
                   AND (?2 IS NULL OR (t.year >= ?2 AND t.year < ?2 + 10))
                   AND (?3 IS NULL OR (f.energy IS NOT NULL AND f.broken = 0
                        AND f.energy BETWEEN ?3 AND ?4))
                   AND (?5 IS NULL OR f.bpm IS NULL OR f.bpm BETWEEN ?5 AND ?6)
                   AND (?7 IS NULL OR f.key IS NULL OR (f.key LIKE '%m') = ?7)",
            )?;
            let rows = s.query_map(params![genre, decade, e0, e1, b0, b1, minor], |r| {
                Ok(PoolRow {
                    id: r.get(0)?,
                    artist: r.get(1)?,
                    album_id: r.get(2)?,
                    duration_ms: r.get(3)?,
                })
            })?;
            rows.collect::<std::result::Result<Vec<_>, _>>()
                .map_err(Into::into)
        })
    }

    /// How many songs have been analysed (for "still learning your library" answers).
    pub fn analysed_songs(&self) -> Result<i64> {
        self.db.read(|c| {
            Ok(c.query_row(
                "SELECT COUNT(*) FROM tracks t JOIN track_features f ON f.audio_hash = t.audio_hash
                 WHERE t.missing_since IS NULL AND f.energy IS NOT NULL",
                [],
                |r| r.get(0),
            )?)
        })
    }

    pub fn songs_by_genre_and_decade(
        &self,
        genre: Option<&str>,
        decade: Option<i64>,
    ) -> Result<Vec<i64>> {
        let genre = genre.map(str::to_owned);
        self.db.read(move |c| {
            let mut s = c.prepare(
                "SELECT t.id FROM tracks t
                 WHERE t.missing_since IS NULL
                   AND (?1 IS NULL OR t.genre = ?1 COLLATE NOCASE)
                   AND (?2 IS NULL OR (t.year >= ?2 AND t.year < ?2 + 10))
                 ORDER BY t.sort_artist, t.sort_album, t.disc_no, t.track_no",
            )?;
            let rows = s.query_map(params![genre, decade], |r| r.get(0))?;
            rows.collect::<std::result::Result<Vec<i64>, _>>()
                .map_err(Into::into)
        })
    }
}

/// A feeling as measured ranges: energy 0–1, tempo in BPM, and minor (or major) keys only.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Feel {
    pub energy: (f64, f64),
    pub bpm: (f64, f64),
    pub minor: Option<bool>,
}

/// A song for a loose request's queue.
#[derive(Debug, Clone, PartialEq, Serialize)]
pub struct PoolRow {
    pub id: i64,
    pub artist: String,
    pub album_id: Option<i64>,
    pub duration_ms: i64,
}

/// What a song's tags and file say, for spoken answers.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct SongFacts {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub album_id: Option<i64>,
    pub year: Option<i64>,
    pub genre: String,
    pub composer: String,
    pub codec: String,
    pub sample_rate: i64,
    pub bit_depth: Option<i64>,
    pub lossless: bool,
    pub bitrate: i64,
    /// Every tag as (field, value), lowercase field names.
    pub tags: Vec<(String, String)>,
}

impl Library {
    pub fn song_facts(&self, track_id: i64) -> Result<Option<SongFacts>> {
        self.db.read(move |c| {
            use rusqlite::OptionalExtension;
            let facts = c
                .query_row(
                    "SELECT title, artist, album, album_id, year, genre, composer, codec, sample_rate,
                        bit_depth, lossless, bitrate FROM tracks WHERE id = ?",
                    [track_id],
                    |r| {
                        Ok(SongFacts {
                            title: r.get(0)?,
                            artist: r.get(1)?,
                            album: r.get(2)?,
                            album_id: r.get(3)?,
                            year: r.get(4)?,
                            genre: r.get(5)?,
                            composer: r.get(6)?,
                            codec: r.get(7)?,
                            sample_rate: r.get(8)?,
                            bit_depth: r.get(9)?,
                            lossless: r.get(10)?,
                            bitrate: r.get(11)?,
                            tags: Vec::new(),
                        })
                    },
                )
                .optional()?;
            let Some(mut facts) = facts else {
                return Ok(None);
            };
            let mut s = c.prepare("SELECT field, value FROM tags WHERE track_id = ? ORDER BY field, idx")?;
            for row in s.query_map([track_id], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))? {
                let (f, v) = row?;
                facts.tags.push((f.to_lowercase(), v));
            }
            Ok(Some(facts))
        })
    }

    /// Album ids of the queue's tracks, for "stop after this album".
    pub fn album_ids_of(&self, ids: &[i64]) -> Result<Vec<(i64, Option<i64>)>> {
        let ids = ids.to_vec();
        self.db.read(move |c| {
            let mut s = c.prepare("SELECT album_id FROM tracks WHERE id = ?")?;
            let mut out = Vec::with_capacity(ids.len());
            for id in ids {
                let album: Option<i64> = s.query_row([id], |r| r.get(0)).unwrap_or(None);
                out.push((id, album));
            }
            Ok(out)
        })
    }
}
