//! A queue for a loose request ("music from the 2000s", "some rock", "something chill"): about
//! an hour, a couple of songs from each of many albums and artists, never the same artist twice
//! in a row. Not every matching song in the library.

use std::collections::HashMap;

/// A song that fits the request.
#[derive(Debug, Clone, PartialEq)]
pub struct PoolSong {
    pub id: i64,
    pub artist: String,
    pub album: Option<i64>,
    pub duration_ms: i64,
}

/// Songs shorter than this (skits, intros) aren't picked.
const SHORTEST_MS: i64 = 60_000;
/// At most this many songs from one album, and (while there's variety) one artist.
const PER_ALBUM: usize = 2;
const PER_ARTIST: usize = 3;

/// A small, seeded shuffle (xorshift): the caller passes a random seed, tests a fixed one.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0.max(1);
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.0 = x;
        x
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = (self.next() % (i as u64 + 1)) as usize;
            v.swap(i, j);
        }
    }
}

/// About `minutes` of music from `pool`, spread across albums and artists, in play order.
pub fn station(pool: &[PoolSong], minutes: u32, seed: u64) -> Vec<i64> {
    let mut rng = Rng(seed ^ 0x9e37_79b9_7f4a_7c15);
    let target = i64::from(minutes) * 60_000;
    let mut songs: Vec<&PoolSong> = pool
        .iter()
        .filter(|s| s.duration_ms >= SHORTEST_MS)
        .collect();
    if songs.is_empty() {
        songs = pool.iter().collect();
    }
    rng.shuffle(&mut songs);

    // With few artists in the pool, each may give more so the hour still fills.
    let artists = songs
        .iter()
        .map(|s| s.artist.to_lowercase())
        .collect::<std::collections::HashSet<_>>()
        .len()
        .max(1);
    let per_artist = PER_ARTIST.max(20usize.div_ceil(artists));

    let mut picked: Vec<&PoolSong> = Vec::new();
    let mut total = 0;
    let mut by_album: HashMap<i64, usize> = HashMap::new();
    let mut by_artist: HashMap<String, usize> = HashMap::new();
    let mut taken = vec![false; songs.len()];
    // First with the limits; then, if the pool is small, without them.
    for limited in [true, false] {
        for (i, s) in songs.iter().enumerate() {
            if total >= target {
                break;
            }
            if taken[i] {
                continue;
            }
            let artist = s.artist.to_lowercase();
            let full = s
                .album
                .is_some_and(|a| by_album.get(&a).copied().unwrap_or(0) >= PER_ALBUM)
                || by_artist.get(&artist).copied().unwrap_or(0) >= per_artist;
            if limited && full {
                continue;
            }
            taken[i] = true;
            if let Some(a) = s.album {
                *by_album.entry(a).or_default() += 1;
            }
            *by_artist.entry(artist).or_default() += 1;
            total += s.duration_ms;
            picked.push(s);
        }
    }
    spread(picked, &mut rng)
}

/// Orders the picks so the same artist doesn't play twice in a row where it can be helped.
fn spread(mut left: Vec<&PoolSong>, rng: &mut Rng) -> Vec<i64> {
    rng.shuffle(&mut left);
    let mut out: Vec<&PoolSong> = Vec::with_capacity(left.len());
    while !left.is_empty() {
        let last = out.last().map(|s| s.artist.to_lowercase());
        let i = left
            .iter()
            .position(|s| Some(s.artist.to_lowercase()) != last)
            .unwrap_or(0);
        out.push(left.remove(i));
    }
    out.into_iter().map(|s| s.id).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pool(artists: usize, albums_each: usize, songs_each: usize) -> Vec<PoolSong> {
        let mut v = Vec::new();
        let mut id = 0;
        for a in 0..artists {
            for b in 0..albums_each {
                for _ in 0..songs_each {
                    id += 1;
                    v.push(PoolSong {
                        id,
                        artist: format!("Artist {a}"),
                        album: Some((a * 100 + b) as i64),
                        duration_ms: 210_000,
                    });
                }
            }
        }
        v
    }

    fn of(p: &[PoolSong], id: i64) -> &PoolSong {
        p.iter().find(|s| s.id == id).unwrap()
    }

    #[test]
    fn about_an_hour_from_many_albums_and_artists() {
        // 1,200 songs: the queue is an hour, not all of them.
        let p = pool(20, 5, 12);
        let q = station(&p, 60, 7);
        let ms: i64 = q.iter().map(|&id| of(&p, id).duration_ms).sum();
        assert!((60 * 60_000..60 * 60_000 + 210_000).contains(&ms), "{ms}");
        let mut albums = HashMap::new();
        let mut artists = HashMap::new();
        for &id in &q {
            let s = of(&p, id);
            *albums.entry(s.album).or_insert(0) += 1;
            *artists.entry(s.artist.clone()).or_insert(0) += 1;
        }
        assert!(albums.values().all(|&n| n <= PER_ALBUM), "{albums:?}");
        assert!(artists.values().all(|&n| n <= PER_ARTIST), "{artists:?}");
        assert!(artists.len() >= 6, "{artists:?}");
        // Never the same artist twice running.
        for w in q.windows(2) {
            assert_ne!(of(&p, w[0]).artist, of(&p, w[1]).artist);
        }
        // Different each time.
        assert_ne!(q, station(&p, 60, 8));
    }

    #[test]
    fn skits_are_left_out_and_small_pools_still_fill() {
        let mut p = pool(1, 2, 10);
        p.push(PoolSong {
            id: 999,
            artist: "Artist 0".into(),
            album: Some(0),
            duration_ms: 6_000,
        });
        let q = station(&p, 60, 3);
        assert!(!q.contains(&999));
        // One artist, two albums of ten: everything long enough is used rather than stopping at
        // two per album.
        assert_eq!(q.len(), 18);
    }
}
