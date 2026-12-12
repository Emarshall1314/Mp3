//! Importing listening history from another player (docs/AUTO_MIXES.md §2), so history mixes
//! have something to go on from the start. Two formats:
//!
//! - Spotify's extended streaming history (`Streaming_History_Audio_*.json`): `ts`, `ms_played`,
//!   `master_metadata_track_name`, `master_metadata_album_artist_name`,
//!   `master_metadata_album_album_name`, `skipped`.
//! - CSV with a header naming `artist`, `title` (or `track`), optional `album`, a time column
//!   (`timestamp`, `date`, `played_at` or `ts`: ISO 8601 or Unix seconds) and optional `ms_played`
//!   (Last.fm scrobble exports have this shape).
//!
//! Plays are matched to library songs by artist and title, ignoring case, accents and punctuation
//! (and the album when given). Imported plays have source `import`, are counted like any other
//! listen, sync like local ones, and importing the same file twice adds nothing.

use std::collections::HashMap;

use rusqlite::params;
use serde::Serialize;
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::{Library, Result};

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportReport {
    /// Plays read from the file.
    pub read: usize,
    /// Plays matched to a song in the library.
    pub matched: usize,
    /// Of those, plays not already there.
    pub added: usize,
    /// Some of the songs that couldn't be matched ("Artist – Title"), for the owner to see.
    pub unmatched: Vec<String>,
}

/// One play as read.
#[derive(Debug, Clone, PartialEq)]
struct Row {
    artist: String,
    title: String,
    album: Option<String>,
    at: i64,
    utc_offset_min: Option<i32>,
    ms_played: Option<i64>,
    skipped: Option<bool>,
}

/// Lower case, no accents, letters and digits only, single spaces.
fn key(s: &str) -> String {
    let folded: String = s
        .nfkd()
        .filter(|c| !is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase();
    folded
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Days since 1970-01-01 of a civil date.
fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Parses "2023-12-11T08:15:30Z", "2023-12-11 08:15:30+01:00", "2023-12-11 08:15", "11 Dec 2023
/// 08:15" (Last.fm) or Unix seconds; the UTC time and, when given, the offset (minutes east).
pub(crate) fn parse_time(text: &str) -> Option<(i64, Option<i32>)> {
    let t = text.trim();
    if !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit()) {
        let n: i64 = t.parse().ok()?;
        // Milliseconds when it's that long.
        return Some((if n > 100_000_000_000 { n / 1000 } else { n }, None));
    }
    const MONTHS: [&str; 12] = [
        "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
    ];
    let (date, rest) = if t.len() >= 10 && t.as_bytes()[4] == b'-' {
        let y: i64 = t[0..4].parse().ok()?;
        let m: i64 = t[5..7].parse().ok()?;
        let d: i64 = t[8..10].parse().ok()?;
        ((y, m, d), &t[10..])
    } else {
        // "11 Dec 2023 08:15"
        let mut parts = t.splitn(4, ' ');
        let d: i64 = parts.next()?.parse().ok()?;
        let mon = parts.next()?.to_ascii_lowercase();
        let m = MONTHS.iter().position(|x| mon.starts_with(x))? as i64 + 1;
        let y: i64 = parts.next()?.trim_end_matches(',').parse().ok()?;
        ((y, m, d), parts.next().map_or("", |r| r))
    };
    if !(1..=12).contains(&date.1) || !(1..=31).contains(&date.2) {
        return None;
    }
    let rest = rest.trim_start_matches(['T', ' ', ',']);
    let (clock, zone) = match rest.find(['Z', '+', '-']) {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let mut hms = clock
        .split(':')
        .map(|p| p.trim().split('.').next().unwrap_or("0"));
    let h: i64 = hms
        .next()
        .filter(|s| !s.is_empty())
        .map_or(Some(0), |s| s.parse().ok())?;
    let mi: i64 = hms.next().map_or(Some(0), |s| s.parse().ok())?;
    let s: i64 = hms.next().map_or(Some(0), |s| s.parse().ok())?;
    let offset = if zone.is_empty() {
        None
    } else if zone.starts_with('Z') {
        Some(0)
    } else {
        let sign = if zone.starts_with('-') { -1 } else { 1 };
        let digits: String = zone[1..].chars().filter(char::is_ascii_digit).collect();
        let (oh, om) = match digits.len() {
            4 => (
                digits[..2].parse::<i32>().ok()?,
                digits[2..].parse::<i32>().ok()?,
            ),
            2 => (digits.parse::<i32>().ok()?, 0),
            _ => return None,
        };
        Some(sign * (oh * 60 + om))
    };
    let local = days_from_civil(date.0, date.1, date.2) * 86_400 + h * 3600 + mi * 60 + s;
    Some((local - i64::from(offset.unwrap_or(0)) * 60, offset))
}

/// Splits one CSV line, honouring double quotes.
fn csv_fields(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            '"' => quoted = !quoted,
            ',' if !quoted => out.push(std::mem::take(&mut cur)),
            c => cur.push(c),
        }
    }
    out.push(cur);
    out.into_iter().map(|f| f.trim().to_owned()).collect()
}

fn parse(text: &str) -> Vec<Row> {
    let t = text.trim_start_matches('\u{feff}').trim();
    if t.starts_with('[') {
        let Ok(items) = serde_json::from_str::<Vec<serde_json::Value>>(t) else {
            return Vec::new();
        };
        return items
            .iter()
            .filter_map(|v| {
                let s = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_owned);
                let title = s("master_metadata_track_name").or_else(|| s("trackName"))?;
                let artist = s("master_metadata_album_artist_name").or_else(|| s("artistName"))?;
                let (at, _) = parse_time(&s("ts").or_else(|| s("endTime"))?)?;
                Some(Row {
                    artist,
                    title,
                    album: s("master_metadata_album_album_name"),
                    at,
                    // Spotify's times are UTC; the listener's local offset isn't known.
                    utc_offset_min: None,
                    ms_played: v
                        .get("ms_played")
                        .or_else(|| v.get("msPlayed"))
                        .and_then(serde_json::Value::as_i64),
                    skipped: v.get("skipped").and_then(serde_json::Value::as_bool),
                })
            })
            .collect();
    }
    let mut lines = t.lines();
    let Some(header) = lines.next() else {
        return Vec::new();
    };
    let names: Vec<String> = csv_fields(header)
        .into_iter()
        .map(|h| h.to_ascii_lowercase())
        .collect();
    let col = |options: &[&str]| names.iter().position(|n| options.contains(&n.as_str()));
    let (Some(artist), Some(title), Some(time)) = (
        col(&["artist", "artist name", "artistname"]),
        col(&["title", "track", "track name", "trackname", "song"]),
        col(&["timestamp", "date", "played_at", "ts", "time", "utc_time"]),
    ) else {
        return Vec::new();
    };
    let album = col(&["album", "album name"]);
    let ms = col(&["ms_played", "msplayed", "duration_ms"]);
    lines
        .filter_map(|line| {
            let f = csv_fields(line);
            let get = |i: usize| f.get(i).filter(|v| !v.is_empty()).cloned();
            let (at, offset) = parse_time(&get(time)?)?;
            Some(Row {
                artist: get(artist)?,
                title: get(title)?,
                album: album.and_then(get),
                at,
                utc_offset_min: offset,
                ms_played: ms.and_then(get).and_then(|v| v.parse().ok()),
                skipped: None,
            })
        })
        .collect()
}

impl Library {
    /// Imports plays from another player's history (see the module docs for the formats).
    pub fn import_history(&self, text: &str) -> Result<ImportReport> {
        let rows = parse(text);
        let mut report = ImportReport {
            read: rows.len(),
            ..Default::default()
        };
        // Present songs by (artist, title), with album and duration.
        // (uid, artist, title, album, duration)
        #[allow(clippy::type_complexity)]
        let songs: Vec<(String, String, String, String, i64)> = self.db.read(|c| {
            let mut s = c.prepare(
                "SELECT uid, artist, title, album, duration_ms FROM tracks WHERE missing_since IS NULL",
            )?;
            let rows = s.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?)))?;
            Ok(rows.collect::<rusqlite::Result<Vec<_>>>()?)
        })?;
        // (artist, title) → (uid, album, duration)
        type Candidates = Vec<(String, String, i64)>;
        let mut by_name: HashMap<(String, String), Candidates> = HashMap::new();
        for (uid, artist, title, album, duration) in songs {
            by_name
                .entry((key(&artist), key(&title)))
                .or_default()
                .push((uid, key(&album), duration));
        }
        let mut matched: Vec<(String, Row, bool)> = Vec::new();
        for row in rows {
            let candidates = by_name.get(&(key(&row.artist), key(&row.title)));
            let pick = candidates.and_then(|list| {
                let album = row.album.as_deref().map(key);
                list.iter()
                    .find(|(_, a, _)| album.as_ref() == Some(a))
                    .or_else(|| list.first())
            });
            match pick {
                Some((uid, _, duration)) => {
                    // Listened to: half the song, or 30 s, when the history says how long.
                    let completed = row
                        .ms_played
                        .is_none_or(|ms| ms >= 30_000 || ms * 2 >= *duration);
                    matched.push((uid.clone(), row, completed));
                }
                None => {
                    if report.unmatched.len() < 50 {
                        let name = format!("{} – {}", row.artist, row.title);
                        if !report.unmatched.contains(&name) {
                            report.unmatched.push(name);
                        }
                    }
                }
            }
        }
        report.matched = matched.len();
        report.added = self.db.write(move |tx| {
            let mut exists = tx.prepare_cached(
                "SELECT 1 FROM play_events WHERE track_uid = ? AND at = ? LIMIT 1",
            )?;
            let mut ins = tx.prepare_cached(
                "INSERT INTO play_events (track_uid, at, played_ms, completed, utc_offset_min,
                    source, skipped) VALUES (?, ?, ?, ?, ?, 'import', ?)",
            )?;
            let mut count = tx.prepare_cached(
                "INSERT INTO user_data (track_uid, play_count, last_played) VALUES (?, 1, ?)
                 ON CONFLICT(track_uid) DO UPDATE SET play_count = play_count + 1,
                   last_played = MAX(COALESCE(last_played, 0), excluded.last_played)",
            )?;
            let mut added = 0;
            for (uid, row, completed) in &matched {
                if exists.exists(params![uid, row.at])? {
                    continue;
                }
                ins.execute(params![
                    uid,
                    row.at,
                    row.ms_played.unwrap_or(0),
                    completed,
                    row.utc_offset_min,
                    row.skipped
                ])?;
                if *completed {
                    count.execute(params![uid, row.at])?;
                }
                added += 1;
            }
            Ok(added)
        })?;
        Ok(report)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_parse_in_every_shape() {
        assert_eq!(
            parse_time("2023-12-11T08:15:30Z"),
            Some((1_702_282_530, Some(0)))
        );
        assert_eq!(
            parse_time("2023-12-11 09:15:30+01:00"),
            Some((1_702_282_530, Some(60)))
        );
        assert_eq!(parse_time("2023-12-11 08:15"), Some((1_702_282_500, None)));
        assert_eq!(parse_time("11 Dec 2023 08:15"), Some((1_702_282_500, None)));
        assert_eq!(parse_time("1702282530"), Some((1_702_282_530, None)));
        assert_eq!(parse_time("1702282530000"), Some((1_702_282_530, None)));
        assert_eq!(parse_time("2023-13-11"), None);
        assert_eq!(parse_time("yesterday"), None);
    }

    #[test]
    fn both_formats_read() {
        let json = r#"[{"ts":"2023-12-11T08:15:30Z","ms_played":200000,
            "master_metadata_track_name":"Song","master_metadata_album_artist_name":"Band",
            "master_metadata_album_album_name":"Album","skipped":false},
            {"ts":"2023-12-11T09:00:00Z","ms_played":0,"master_metadata_track_name":null}]"#;
        let rows = parse(json);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].title, "Song");
        assert_eq!(rows[0].ms_played, Some(200_000));
        let csv =
            "Artist,Album,Title,Date\n\"Band, The\",Album,\"Song \"\"Two\"\"\",11 Dec 2023 08:15\n";
        let rows = parse(csv);
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].artist, "Band, The");
        assert_eq!(rows[0].title, "Song \"Two\"");
        assert_eq!(key("Björk – Jóga!"), "bjork joga");
    }
}
