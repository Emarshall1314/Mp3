//! Rediscover (D59): albums picked from the owner's own library and listening, on this device.
//! Each pick is fixed for its day (or week) and changes with the next, so Home is stable while you
//! use it but has something new each morning.
//!
//! - **Album of the Day**: an album not played for three months (or never), unplayed ones
//!   favoured.
//! - **Still Unplayed** (weekly): albums added a while ago that have never been played through.
//!
//! Rediscover's mixes (Forgotten Favourites, Deep Cuts, On This Day, the time-of-day mixes) moved
//! to the auto-mix engine (`cadenza-mixes`, docs/AUTO_MIXES.md).
//!
//! Picking is a pure function of the gathered rows and the time (`build`), so it is tested
//! without a database; `gather` only reads.

use std::collections::{HashMap, HashSet};

use rusqlite::Connection;
use serde::Serialize;

use crate::{ALBUM_COLUMNS, AlbumRow, Library, Result, album_row};

const DAY: i64 = 86_400;
/// Albums in the weekly Still Unplayed shelf.
const UNPLAYED_SIZE: usize = 10;

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Rediscover {
    pub album_of_the_day: Option<AlbumRow>,
    pub unplayed: Vec<AlbumRow>,
}

/// One present track, as picking needs it.
#[derive(Debug, Clone)]
pub(crate) struct Song {
    pub album_id: Option<i64>,
    pub plays: i64,
    pub last_played: Option<i64>,
}

/// Everything picking reads.
#[derive(Debug, Clone, Default)]
pub(crate) struct Gathered {
    pub songs: Vec<Song>,
    pub albums: Vec<AlbumRow>,
}

/// A number from 0 (exclusive) to 1, fixed for `key` and `seed` (FNV-1a, then the top 53 bits).
fn chance(key: &str, seed: i64) -> f64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in key.bytes().chain(seed.to_le_bytes()) {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    // Mix the bits a little more so nearby seeds differ everywhere.
    h ^= h >> 33;
    h = h.wrapping_mul(0xff51_afd7_ed55_8ccd);
    h ^= h >> 33;
    ((h >> 11) as f64 + 1.0) / (1u64 << 53) as f64
}

/// Up to `n` items, drawn without replacement with chances in proportion to their weights, the
/// same for the same seed (Efraimidis–Spirakis: the smallest −ln(u)/w win).
fn pick<T: Clone>(items: &[(T, &str, f64)], n: usize, seed: i64) -> Vec<T> {
    let mut keyed: Vec<(f64, &T)> = items
        .iter()
        .filter(|(_, _, w)| *w > 0.0)
        .map(|(t, key, w)| (-chance(key, seed).ln() / w, t))
        .collect();
    keyed.sort_by(|a, b| a.0.total_cmp(&b.0));
    keyed.into_iter().take(n).map(|(_, t)| t.clone()).collect()
}

/// The local day number (days since 1970-01-01 where the owner is).
fn local_day(at: i64, offset_min: i32) -> i64 {
    (at + i64::from(offset_min) * 60).div_euclid(DAY)
}

/// Picks today's Rediscover from what was gathered. `now` in seconds; `offset_min` is the
/// owner's time zone (minutes east of UTC), so days and hours are theirs.
pub(crate) fn build(g: &Gathered, now: i64, offset_min: i32) -> Rediscover {
    let today = local_day(now, offset_min);
    // Weeks start on Monday: day 0 (1970-01-01) was a Thursday.
    let week = (today + 3).div_euclid(7);
    // Albums: when each was last played, and whether ever.
    let mut last: HashMap<i64, i64> = HashMap::new();
    let mut ever: HashSet<i64> = HashSet::new();
    for s in &g.songs {
        if let Some(a) = s.album_id {
            if s.plays > 0 {
                ever.insert(a);
            }
            if let Some(t) = s.last_played {
                let e = last.entry(a).or_insert(t);
                *e = (*e).max(t);
            }
        }
    }
    let keys: Vec<String> = g.albums.iter().map(|a| format!("album:{}", a.id)).collect();
    let resting: Vec<(AlbumRow, &str, f64)> = g
        .albums
        .iter()
        .zip(&keys)
        .filter(|(a, _)| last.get(&a.id).is_none_or(|t| *t < now - 90 * DAY))
        .map(|(a, k)| {
            (
                a.clone(),
                k.as_str(),
                if ever.contains(&a.id) { 1.0 } else { 3.0 },
            )
        })
        .collect();
    let album_of_the_day = pick(&resting, 1, today).into_iter().next();
    let unplayed: Vec<(AlbumRow, &str, f64)> = g
        .albums
        .iter()
        .zip(&keys)
        .filter(|(a, _)| !ever.contains(&a.id) && a.added_at < now - 14 * DAY)
        .filter(|(a, _)| album_of_the_day.as_ref().is_none_or(|d| d.id != a.id))
        .map(|(a, k)| (a.clone(), k.as_str(), 1.0))
        .collect();
    Rediscover {
        album_of_the_day,
        unplayed: pick(&unplayed, UNPLAYED_SIZE, week),
    }
}

fn gather(c: &Connection) -> Result<Gathered> {
    let mut s = c.prepare_cached(
        "SELECT t.album_id, COALESCE(u.play_count, 0), u.last_played
         FROM tracks t LEFT JOIN user_data u ON u.track_uid = t.uid
         WHERE t.missing_since IS NULL",
    )?;
    let songs = s
        .query_map([], |r| {
            Ok(Song {
                album_id: r.get(0)?,
                plays: r.get(1)?,
                last_played: r.get(2)?,
            })
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let mut s = c.prepare_cached(&format!("SELECT {ALBUM_COLUMNS} FROM albums a"))?;
    let albums = s
        .query_map([], album_row)?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    Ok(Gathered { songs, albums })
}

impl Library {
    /// Today's Rediscover; `offset_min` is the owner's time zone in minutes east of UTC.
    pub fn rediscover(&self, now: i64, offset_min: i32) -> Result<Rediscover> {
        let g = self.db.read(gather)?;
        Ok(build(&g, now, offset_min))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_792_728_000; // 2026-10-23, a Friday, 04:00 UTC

    fn song(album: i64, plays: i64, last: Option<i64>) -> Song {
        Song {
            album_id: Some(album),
            plays,
            last_played: last,
        }
    }

    fn album(id: i64, added_at: i64) -> AlbumRow {
        AlbumRow {
            id,
            title: format!("Album {id}"),
            albumartist: "Someone".into(),
            year: None,
            genre: None,
            track_count: 10,
            duration_ms: 0,
            quality: None,
            art_hash: Some(format!("art{id}")),
            compilation: false,
            added_at,
        }
    }

    #[test]
    fn picks_are_weighted_fixed_for_the_seed_and_change_with_it() {
        let items: Vec<(i64, String, f64)> = (0..200)
            .map(|i| (i, format!("k{i}"), if i < 10 { 50.0 } else { 1.0 }))
            .collect();
        let items: Vec<(i64, &str, f64)> =
            items.iter().map(|(i, k, w)| (*i, k.as_str(), *w)).collect();
        let a = pick(&items, 10, 1);
        assert_eq!(a, pick(&items, 10, 1));
        assert_ne!(a, pick(&items, 10, 2));
        // The heavy ten dominate.
        assert!(a.iter().filter(|i| **i < 10).count() >= 6, "{a:?}");
        let set: HashSet<_> = a.iter().collect();
        assert_eq!(set.len(), 10, "no repeats");
    }

    #[test]
    fn albums_rest_before_coming_back_and_unplayed_ones_wait_a_fortnight() {
        let mut g = Gathered::default();
        g.albums.push(album(1, NOW - 400 * DAY)); // played yesterday
        g.albums.push(album(2, NOW - 400 * DAY)); // played long ago
        g.albums.push(album(3, NOW - 400 * DAY)); // never played
        g.albums.push(album(4, NOW - 3 * DAY)); // new, never played
        g.songs.push(song(1, 3, Some(NOW - DAY)));
        g.songs.push(song(2, 3, Some(NOW - 200 * DAY)));
        g.songs.push(song(3, 0, None));
        g.songs.push(song(4, 0, None));
        let r = build(&g, NOW, 0);
        let day = r.album_of_the_day.as_ref().expect("an album").id;
        assert_ne!(day, 1, "not one played yesterday");
        let unplayed: Vec<i64> = r.unplayed.iter().map(|a| a.id).collect();
        assert!(!unplayed.contains(&1) && !unplayed.contains(&2) && !unplayed.contains(&4));
        assert!(!unplayed.contains(&day), "not twice");
        // Fixed for the day, and for the week.
        let again = build(&g, NOW + 3600, 0);
        assert_eq!(again.album_of_the_day.map(|a| a.id), Some(day));
    }
}
