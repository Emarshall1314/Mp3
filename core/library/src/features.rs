//! The feature table auto mixes read instead of files (docs/AUTO_MIXES.md §2): BPM and key (from
//! tags, else from analysis), loudness, loudness range, onsets, brightness, energy, the album
//! artwork's dominant colour, and original release dates. One row per audio hash.

use std::collections::HashMap;

use cadenza_mixes::MixConfig;
use cadenza_mixes::analysis::{Analysis, parse_bpm};
use cadenza_mixes::colour::{self, Colour};
use cadenza_mixes::energy::{EnergyInputs, energy};
use cadenza_mixes::keys::Key;
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

use crate::db::now;
use crate::{Error, GainTarget, Library, PLAYABLE_COLUMNS, Result, playable_row};

/// Analysis results are redone when this changes.
pub const ANALYSIS_VERSION: i64 = 1;

/// What analysis measured for one audio.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    pub audio_hash: String,
    pub analysis: Analysis,
    pub loudness_lufs: Option<f32>,
    pub lra: Option<f32>,
}

/// One row of the feature table.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Features {
    pub audio_hash: String,
    pub bpm: Option<f32>,
    pub bpm_conf: Option<f32>,
    pub bpm_source: Option<String>,
    pub tempo_steady: Option<bool>,
    pub key: Option<String>,
    pub key_conf: Option<f32>,
    pub key_source: Option<String>,
    pub loudness_lufs: Option<f32>,
    pub lra: Option<f32>,
    pub onset_rate: Option<f32>,
    pub brightness: Option<f32>,
    pub energy: Option<f32>,
    pub colour_family: Option<String>,
    pub colour_share: Option<f32>,
    pub colour_l: Option<f32>,
    pub colour_c: Option<f32>,
    pub colour_h: Option<f32>,
    pub original_year: Option<i32>,
    pub original_date: Option<String>,
    pub broken: bool,
}

/// The year at the start of a date tag ("1994", "1994-05-02").
fn year_of(date: &str) -> Option<i32> {
    let y: String = date.trim().chars().take(4).collect();
    (y.len() == 4).then(|| y.parse().ok()).flatten()
}

impl Library {
    /// Brings every present track's tag-derived features up to date: BPM and key from tags (which
    /// win over analysis), original release dates, the album artwork's colour, and energy.
    /// Cheap (no files are read); run after scans, edits and analysis.
    pub fn refresh_features(&self, cfg: &MixConfig) -> Result<()> {
        let cfg = cfg.clone();
        self.db.write(move |tx| {
            // Earliest year of each release group: reissues share the original's group.
            let mut group_year: HashMap<String, i32> = HashMap::new();
            {
                let mut s = tx.prepare(
                    "SELECT release_group_mbid, MIN(year) FROM albums
                     WHERE release_group_mbid IS NOT NULL AND year IS NOT NULL GROUP BY 1",
                )?;
                for row in s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i32>(1)?)))? {
                    let (g, y) = row?;
                    group_year.insert(g, y);
                }
            }
            let colours: HashMap<String, Colour> = {
                let mut s = tx.prepare("SELECT art_hash, colours FROM art_colours")?;
                let rows = s.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
                let mut out = HashMap::new();
                for row in rows {
                    let (hash, json) = row?;
                    let list: Vec<Colour> = serde_json::from_str(&json).unwrap_or_default();
                    if let Some((family, share)) = colour::main_family(&list, &cfg.colour) {
                        // The family's biggest colour stands for it.
                        if let Some(c) = list
                            .iter()
                            .filter(|c| colour::family_of(c, &cfg.colour) == family)
                            .max_by(|a, b| a.share.total_cmp(&b.share))
                        {
                            out.insert(hash, Colour { share, ..*c });
                        }
                    }
                }
                out
            };
            let mut s = tx.prepare(
                "SELECT t.audio_hash,
                    (SELECT value FROM tags WHERE track_id = t.id AND field = 'bpm' LIMIT 1),
                    (SELECT value FROM tags WHERE track_id = t.id AND field = 'key' LIMIT 1),
                    (SELECT value FROM tags WHERE track_id = t.id AND field = 'originaldate' LIMIT 1),
                    a.year, a.date, a.release_group_mbid, COALESCE(a.art_hash, t.art_hash), t.year
                 FROM tracks t LEFT JOIN albums a ON a.id = t.album_id
                 WHERE t.missing_since IS NULL GROUP BY t.audio_hash",
            )?;
            #[allow(clippy::type_complexity)]
            let rows: Vec<(
                String,
                Option<String>,
                Option<String>,
                Option<String>,
                Option<i32>,
                Option<String>,
                Option<String>,
                Option<String>,
                Option<i32>,
            )> = s
                .query_map([], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                    ))
                })?
                .collect::<rusqlite::Result<_>>()?;
            drop(s);
            let mut up = tx.prepare_cached(
                "INSERT INTO track_features (audio_hash) VALUES (?) ON CONFLICT DO NOTHING",
            )?;
            let mut read = tx.prepare_cached(
                "SELECT bpm, bpm_source, key, key_source, loudness_lufs, onset_rate, brightness,
                    bpm_conf, key_conf
                 FROM track_features WHERE audio_hash = ?",
            )?;
            let mut write = tx.prepare_cached(
                "UPDATE track_features SET bpm = ?, bpm_conf = ?, bpm_source = ?, key = ?,
                    key_conf = ?, key_source = ?, energy = ?, colour_family = ?, colour_share = ?,
                    colour_l = ?, colour_c = ?, colour_h = ?, original_year = ?, original_date = ?
                 WHERE audio_hash = ?",
            )?;
            for (hash, bpm_tag, key_tag, original, a_year, a_date, group, art, t_year) in rows {
                up.execute([&hash])?;
                #[allow(clippy::type_complexity)]
                let (bpm, bpm_src, key, key_src, lufs, onsets, bright, old_bpm_conf, old_key_conf): (
                    Option<f32>,
                    Option<String>,
                    Option<String>,
                    Option<String>,
                    Option<f32>,
                    Option<f32>,
                    Option<f32>,
                    Option<f32>,
                    Option<f32>,
                ) = read.query_row([&hash], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                        r.get(6)?,
                        r.get(7)?,
                        r.get(8)?,
                    ))
                })?;
                let tagged_bpm = bpm_tag.as_deref().and_then(parse_bpm);
                let (bpm, bpm_conf, bpm_src) = match tagged_bpm {
                    Some(b) => (Some(b), Some(1.0), Some("tag".to_owned())),
                    None if bpm_src.as_deref() == Some("tag") => (None, None, None),
                    None => (bpm, old_bpm_conf, bpm_src),
                };
                let tagged_key = key_tag.as_deref().and_then(Key::parse);
                let (key, key_conf, key_src) = match tagged_key {
                    Some(k) => (Some(k.name()), Some(1.0), Some("tag".to_owned())),
                    None if key_src.as_deref() == Some("tag") => (None, None, None),
                    None => (key, old_key_conf, key_src),
                };
                let e = energy(
                    EnergyInputs {
                        bpm,
                        lufs,
                        onset_rate: onsets,
                        brightness: bright,
                    },
                    &cfg.energy,
                );
                let colour = art.as_ref().and_then(|a| colours.get(a));
                let family = colour.map(|c| colour::family_of(c, &cfg.colour).id());
                let original_year = original
                    .as_deref()
                    .and_then(year_of)
                    .or_else(|| group.as_ref().and_then(|g| group_year.get(g).copied()))
                    .or(a_year)
                    .or(t_year);
                let original_date = original.clone().filter(|o| year_of(o).is_some()).or_else(|| {
                    // The album's own date only when it is the original (same year).
                    a_date.clone().filter(|d| year_of(d) == original_year)
                });
                write.execute(params![
                    bpm,
                    bpm_conf,
                    bpm_src,
                    key,
                    key_conf,
                    key_src,
                    e,
                    family,
                    colour.map(|c| c.share),
                    colour.map(|c| c.l),
                    colour.map(|c| c.c),
                    colour.map(|c| c.h),
                    original_year,
                    original_date,
                    hash
                ])?;
            }
            Ok(())
        })
    }

    /// Tracks whose audio hasn't been analysed (or was, by an older version), one per audio.
    pub fn tracks_to_analyse(&self) -> Result<Vec<GainTarget>> {
        let sql = format!(
            "SELECT {PLAYABLE_COLUMNS}, t.audio_hash
             FROM tracks t JOIN roots r ON r.id = t.root_id
             LEFT JOIN track_features f ON f.audio_hash = t.audio_hash
             WHERE t.missing_since IS NULL
               AND (f.audio_hash IS NULL OR f.analysed_at IS NULL OR f.version < {ANALYSIS_VERSION})
               AND COALESCE(f.broken, 0) = 0
             GROUP BY t.audio_hash ORDER BY t.album_id, t.disc_no, t.track_no"
        );
        self.db.read(move |c| {
            let mut s = c.prepare(&sql)?;
            let rows = s.query_map([], |r| {
                Ok(GainTarget {
                    track: playable_row(r)?,
                    audio_hash: r.get(11)?,
                })
            })?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })
    }

    /// Stores what analysis measured. Tags keep winning for BPM and key; analysis confidence is
    /// kept with its estimate.
    pub fn store_analysis(&self, measured: Vec<Measured>, cfg: &MixConfig) -> Result<()> {
        let weights = cfg.energy.clone();
        self.db.write(move |tx| {
            let mut ins = tx.prepare_cached(
                "INSERT INTO track_features (audio_hash) VALUES (?) ON CONFLICT DO NOTHING",
            )?;
            let mut sources = tx.prepare_cached(
                "SELECT bpm, bpm_source, key_source FROM track_features WHERE audio_hash = ?",
            )?;
            let mut up = tx.prepare_cached(
                "UPDATE track_features SET
                    bpm = CASE WHEN bpm_source = 'tag' THEN bpm ELSE ?1 END,
                    bpm_conf = CASE WHEN bpm_source = 'tag' THEN bpm_conf ELSE ?2 END,
                    bpm_source = CASE WHEN bpm_source = 'tag' THEN bpm_source
                                      WHEN ?1 IS NULL THEN NULL ELSE 'analysis' END,
                    tempo_steady = ?3,
                    key = CASE WHEN key_source = 'tag' THEN key ELSE ?4 END,
                    key_conf = CASE WHEN key_source = 'tag' THEN key_conf ELSE ?5 END,
                    key_source = CASE WHEN key_source = 'tag' THEN key_source
                                      WHEN ?4 IS NULL THEN NULL ELSE 'analysis' END,
                    loudness_lufs = ?6, lra = ?7, onset_rate = ?8, brightness = ?9,
                    energy = ?10, broken = 0, analysed_at = ?11, version = ?12
                 WHERE audio_hash = ?13",
            )?;
            for m in &measured {
                ins.execute([&m.audio_hash])?;
                let (tag_bpm, bpm_src, _key_src): (Option<f32>, Option<String>, Option<String>) =
                    sources
                        .query_row([&m.audio_hash], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
                let bpm_for_energy = if bpm_src.as_deref() == Some("tag") {
                    tag_bpm
                } else {
                    m.analysis.bpm
                };
                let e = energy(
                    EnergyInputs {
                        bpm: bpm_for_energy,
                        lufs: m.loudness_lufs,
                        onset_rate: Some(m.analysis.onset_rate),
                        brightness: Some(m.analysis.brightness),
                    },
                    &weights,
                );
                up.execute(params![
                    m.analysis.bpm,
                    m.analysis.bpm_conf,
                    m.analysis.tempo_steady,
                    m.analysis.key.map(Key::name),
                    m.analysis.key_conf,
                    m.loudness_lufs,
                    m.lra,
                    m.analysis.onset_rate,
                    m.analysis.brightness,
                    e,
                    now(),
                    ANALYSIS_VERSION,
                    m.audio_hash
                ])?;
            }
            Ok(())
        })
    }

    /// A file that couldn't be decoded: mixes leave it out until it's fixed (a rescan that finds
    /// different audio gives it a new hash).
    pub fn mark_broken(&self, audio_hash: &str) -> Result<()> {
        let hash = audio_hash.to_owned();
        self.db.write(move |tx| {
            tx.execute(
                "INSERT INTO track_features (audio_hash, broken, analysed_at, version)
                 VALUES (?1, 1, ?2, ?3)
                 ON CONFLICT(audio_hash) DO UPDATE SET broken = 1, analysed_at = ?2, version = ?3",
                params![hash, now(), ANALYSIS_VERSION],
            )?;
            Ok(())
        })
    }

    /// Artwork used by albums or tracks whose colours haven't been measured.
    pub fn art_without_colours(&self) -> Result<Vec<String>> {
        self.db.read(|c| {
            let mut s = c.prepare(
                "SELECT DISTINCT h FROM (
                    SELECT art_hash AS h FROM albums WHERE art_hash IS NOT NULL
                    UNION SELECT art_hash FROM tracks WHERE art_hash IS NOT NULL AND missing_since IS NULL)
                 WHERE h NOT IN (SELECT art_hash FROM art_colours)",
            )?;
            let rows = s.query_map([], |r| r.get(0))?;
            Ok(rows.collect::<rusqlite::Result<Vec<String>>>()?)
        })
    }

    /// Measures one artwork's dominant colours (from its 128 px thumbnail) and stores them.
    pub fn measure_art_colours(&self, hash: &str, cfg: &MixConfig) -> Result<Vec<Colour>> {
        let path = self.art.thumbnail(hash, 128)?;
        let img = image::open(&path)
            .map_err(|e| Error::Image(e.to_string()))?
            .to_rgb8();
        let (w, h) = (img.width() as usize, img.height() as usize);
        let colours = colour::dominant(w, h, img.as_raw(), &cfg.colour);
        let main = colour::main_family(&colours, &cfg.colour);
        let json = serde_json::to_string(&colours).unwrap_or_else(|_| "[]".into());
        let hash = hash.to_owned();
        self.db.write(move |tx| {
            tx.execute(
                "INSERT INTO art_colours (art_hash, colours, family, family_share) VALUES (?, ?, ?, ?)
                 ON CONFLICT(art_hash) DO UPDATE SET colours = excluded.colours,
                   family = excluded.family, family_share = excluded.family_share",
                params![hash, json, main.map(|m| m.0.id()), main.map(|m| m.1)],
            )?;
            Ok(())
        })?;
        Ok(colours)
    }

    /// The feature row of a track's audio.
    pub fn features(&self, track_id: i64) -> Result<Option<Features>> {
        self.db.read(move |c| {
            Ok(c.query_row(
                "SELECT f.audio_hash, bpm, bpm_conf, bpm_source, tempo_steady, key, key_conf,
                    key_source, loudness_lufs, lra, onset_rate, brightness, energy, colour_family,
                    colour_share, colour_l, colour_c, colour_h, original_year, original_date, broken
                 FROM tracks t JOIN track_features f ON f.audio_hash = t.audio_hash WHERE t.id = ?",
                [track_id],
                |r| {
                    Ok(Features {
                        audio_hash: r.get(0)?,
                        bpm: r.get(1)?,
                        bpm_conf: r.get(2)?,
                        bpm_source: r.get(3)?,
                        tempo_steady: r.get(4)?,
                        key: r.get(5)?,
                        key_conf: r.get(6)?,
                        key_source: r.get(7)?,
                        loudness_lufs: r.get(8)?,
                        lra: r.get(9)?,
                        onset_rate: r.get(10)?,
                        brightness: r.get(11)?,
                        energy: r.get(12)?,
                        colour_family: r.get(13)?,
                        colour_share: r.get(14)?,
                        colour_l: r.get(15)?,
                        colour_c: r.get(16)?,
                        colour_h: r.get(17)?,
                        original_year: r.get(18)?,
                        original_date: r.get(19)?,
                        broken: r.get(20)?,
                    })
                },
            )
            .optional()?)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn years_come_from_the_start_of_a_date() {
        assert_eq!(year_of("1994-05-02"), Some(1994));
        assert_eq!(year_of("2001"), Some(2001));
        assert_eq!(year_of("94"), None);
    }
}
