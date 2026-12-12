//! A synthetic library with three years of listening across three devices and time zones
//! (docs/AUTO_MIXES.md §6), deterministic, for testing every generator's selection and ordering.
//! Patterns are planted so each history mix has something to find:
//!
//! - **mornings** (40 tracks) played 06:00–10:00 local, **late night** (40) 22:00–02:00;
//! - **december** (30) played mostly in December each year;
//! - **comfort** (25) played at least once nearly every month for three years;
//! - **fading** (30) played heavily two to one years ago, not in the last 120 days;
//! - **rising** (15) a few plays before, many in the last 30 days;
//! - **unfinished** albums (5): their first one to three tracks played from the album, no more;
//! - **backlog** albums (6): added, never played;
//! - everything else: background listening at random times.
//!
//! Devices: `laptop` and `phone` in UTC−5 (the phone travels to UTC+1 for two weeks each June),
//! `desktop` in UTC+0. Times are listens' local times in their own offsets.

use std::collections::HashMap;

use crate::keys::Key;
use crate::snapshot::{Album, Feat, Play, Snapshot, Track};
use crate::time::{DAY, Local, days_from_civil};

/// 2026-12-12 10:30 UTC (05:30 in UTC−5), a Saturday.
pub const NOW: i64 = 1_797_071_400;

pub const FAMILIES: [&str; 10] = [
    "red",
    "orange",
    "yellow",
    "green",
    "teal",
    "blue",
    "purple",
    "pink",
    "earth",
    "monochrome",
];

/// What was planted, by track uid, so tests can check the mixes find it.
#[derive(Debug, Clone, Default)]
pub struct Planted {
    pub mornings: Vec<String>,
    pub late_night: Vec<String>,
    pub december: Vec<String>,
    pub comfort: Vec<String>,
    pub fading: Vec<String>,
    pub rising: Vec<String>,
    /// Album id → how many of its first tracks were played.
    pub unfinished: Vec<(i64, usize)>,
    pub backlog: Vec<i64>,
    /// Producer → the albums they produced.
    pub producers: HashMap<String, Vec<i64>>,
}

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn f(&mut self) -> f32 {
        (self.next() >> 40) as f32 / (1u64 << 24) as f32
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }
}

/// The library and its listening.
pub fn library() -> (Snapshot, Planted) {
    let mut rng = Rng(0x5eed_cafe_f00d_1234);
    let mut tracks = Vec::new();
    let mut albums = Vec::new();
    let mut planted = Planted::default();
    let producers: Vec<String> = (0..24).map(|i| format!("Producer {i}")).collect();
    let labels: Vec<String> = (0..12).map(|i| format!("Label {i}")).collect();
    let composers: Vec<String> = (0..80).map(|i| format!("Composer {i}")).collect();
    let genres = [
        "Jazz",
        "Electronic",
        "Folk",
        "Rock",
        "Ambient",
        "Soul",
        "Classical",
        "Hip-Hop",
    ];
    let added = NOW - 4 * 365 * DAY;
    let mut album_id = 0i64;
    let mut track_id = 0i64;
    for artist_n in 0..30 {
        let artist = format!("Artist {artist_n:02}");
        let n_albums = 4 + rng.below(3);
        let first_year = 1965 + rng.below(40) as i32;
        let genre = genres[artist_n % genres.len()];
        for a in 0..n_albums {
            album_id += 1;
            let year = first_year + a as i32 * (2 + rng.below(4) as i32);
            let types = match rng.below(12) {
                0 => vec!["ep".to_owned()],
                1 => vec!["album".to_owned(), "live".to_owned()],
                2 => vec!["album".to_owned(), "compilation".to_owned()],
                _ => vec!["album".to_owned()],
            };
            let producer = &producers[rng.below(producers.len())];
            planted
                .producers
                .entry(producer.clone())
                .or_default()
                .push(album_id);
            let label = &labels[rng.below(labels.len())];
            let family = FAMILIES[rng.below(FAMILIES.len())];
            let share = 0.2 + rng.f() * 0.7;
            let n_tracks = 8 + rng.below(5);
            let colour_l = 0.3 + rng.f() * 0.5;
            albums.push(Album {
                id: album_id,
                title: format!("{artist} Album {a}"),
                albumartist: artist.clone(),
                year: Some(year),
                original_year: Some(year),
                original_date: None,
                track_count: n_tracks as i32,
                compilation: types.iter().any(|t| t == "compilation"),
                release_types: types,
                release_group: Some(format!("rg{album_id}")),
                added_at: added,
            });
            for n in 0..n_tracks {
                track_id += 1;
                let bpm = 60.0 + rng.f() * 130.0;
                let low_conf = rng.below(10) == 0;
                let lufs = -22.0 + rng.f() * 14.0;
                let brightness = rng.f();
                let mut credits = HashMap::new();
                credits.insert("producer".to_owned(), vec![producer.clone()]);
                credits.insert("label".to_owned(), vec![label.clone()]);
                credits.insert(
                    "composer".to_owned(),
                    vec![composers[rng.below(composers.len())].clone()],
                );
                if rng.below(5) == 0 {
                    credits.insert(
                        "mood".to_owned(),
                        vec![["Melancholy", "Joyful", "Dreamy"][rng.below(3)].to_owned()],
                    );
                }
                let energy = crate::energy::energy(
                    crate::energy::EnergyInputs {
                        bpm: Some(bpm),
                        lufs: Some(lufs),
                        onset_rate: Some(rng.f() * 6.0),
                        brightness: Some(brightness),
                    },
                    &crate::config::EnergyWeights::default(),
                );
                tracks.push(Track {
                    id: track_id,
                    uid: format!("t{track_id}"),
                    audio_hash: format!("{track_id:08x}"),
                    title: format!("Song {track_id}"),
                    artist: artist.clone(),
                    album: format!("{artist} Album {a}"),
                    album_id: Some(album_id),
                    albumartist: artist.clone(),
                    genre: genre.to_owned(),
                    year: Some(year),
                    track_no: Some(n as i32 + 1),
                    disc_no: Some(1),
                    duration_ms: 150_000 + rng.below(240) as i64 * 1000,
                    added_at: added,
                    favourite: rng.below(40) == 0,
                    art: Some(format!("art{album_id}")),
                    f: Feat {
                        bpm: Some(bpm),
                        bpm_conf: if low_conf { 0.2 } else { 0.85 },
                        tempo_steady: Some(rng.below(8) != 0),
                        key: Some(Key {
                            tonic: rng.below(12) as u8,
                            minor: rng.below(2) == 0,
                        }),
                        key_conf: if low_conf { 0.1 } else { 0.7 },
                        energy,
                        lra: Some(3.0 + rng.f() * 17.0),
                        brightness: Some(brightness),
                        colour_family: Some(family.to_owned()),
                        colour_share: Some(share),
                        colour_l: Some(colour_l),
                        colour_h: Some(rng.f() * 360.0),
                        original_year: Some(year),
                        original_date: None,
                        broken: false,
                    },
                    credits,
                    skip_shuffle: false,
                });
            }
        }
    }
    // Backlog: the last six albums were added three months ago and never played.
    let backlog: Vec<i64> = albums.iter().rev().take(6).map(|a| a.id).collect();
    for a in &mut albums {
        if backlog.contains(&a.id) {
            a.added_at = NOW - 90 * DAY + a.id * 3600;
        }
    }
    for t in &mut tracks {
        if t.album_id.is_some_and(|a| backlog.contains(&a)) {
            t.added_at = NOW - 90 * DAY + t.album_id.unwrap_or(0) * 3600;
        }
    }
    planted.backlog = backlog.clone();

    // Who's in which pattern (by index into tracks), skipping backlog albums.
    let playable: Vec<usize> = (0..tracks.len())
        .filter(|&i| !tracks[i].album_id.is_some_and(|a| backlog.contains(&a)))
        .collect();
    let mut pool = playable.clone();
    // A fixed shuffle.
    for i in (1..pool.len()).rev() {
        let j = rng.below(i + 1);
        pool.swap(i, j);
    }
    // Unfinished albums: five albums from the end of the pool's albums, kept out of other plays.
    let mut unfinished_albums: Vec<i64> = Vec::new();
    for &i in &pool {
        let a = tracks[i].album_id.unwrap_or(0);
        if !unfinished_albums.contains(&a) && unfinished_albums.len() < 5 {
            unfinished_albums.push(a);
        }
    }
    let take = |n: usize, pool: &mut Vec<usize>| -> Vec<usize> {
        let mut out = Vec::new();
        while out.len() < n {
            let Some(i) = pool.pop() else { break };
            if !tracks[i]
                .album_id
                .is_some_and(|a| unfinished_albums.contains(&a))
            {
                out.push(i);
            }
        }
        out
    };
    let mornings = take(40, &mut pool);
    let late = take(40, &mut pool);
    let december = take(30, &mut pool);
    let comfort = take(25, &mut pool);
    let fading = take(30, &mut pool);
    let rising = take(15, &mut pool);
    let background: Vec<usize> = pool
        .iter()
        .copied()
        .filter(|&i| {
            !tracks[i]
                .album_id
                .is_some_and(|a| unfinished_albums.contains(&a))
        })
        .collect();
    let uids = |v: &[usize]| v.iter().map(|&i| tracks[i].uid.clone()).collect::<Vec<_>>();
    planted.mornings = uids(&mornings);
    planted.late_night = uids(&late);
    planted.december = uids(&december);
    planted.comfort = uids(&comfort);
    planted.fading = uids(&fading);
    planted.rising = uids(&rising);

    let mut plays: Vec<Play> = Vec::new();
    let start_day = (NOW - 3 * 365 * DAY).div_euclid(DAY);
    let end_day = NOW.div_euclid(DAY);
    // A listen at local day/hour/minute on a device; the phone is in UTC+1 two weeks each June.
    let push = |plays: &mut Vec<Play>,
                track: usize,
                day: i64,
                hour: i64,
                minute: i64,
                device: usize,
                rng: &mut Rng| {
        let (_, m, d) = crate::time::civil_from_days(day);
        let offset = match device {
            1 if m == 6 && (1..=14).contains(&d) => 60,
            0 | 1 => -300,
            _ => 0,
        };
        let local = day * DAY + hour * 3600 + minute * 60;
        let at = local - offset as i64 * 60;
        if at >= NOW {
            return;
        }
        plays.push(Play {
            track,
            at,
            utc_offset_min: Some(offset),
            device: Some(["laptop", "phone", "desktop"][device].to_owned()),
            source: Some(
                if rng.below(3) == 0 {
                    "album"
                } else {
                    "shuffle"
                }
                .to_owned(),
            ),
            source_id: None,
            completed: true,
            skipped: Some(false),
        });
    };
    for day in start_day..end_day {
        let l = Local::at(day * DAY, 0);
        // Mornings: three a day.
        for _ in 0..3 {
            let t = mornings[rng.below(mornings.len())];
            push(
                &mut plays,
                t,
                day,
                6 + rng.below(4) as i64,
                rng.below(60) as i64,
                rng.below(2),
                &mut rng,
            );
        }
        // Late nights: two a day.
        for _ in 0..2 {
            let t = late[rng.below(late.len())];
            let hour = [22, 23, 0, 1][rng.below(4)];
            push(
                &mut plays,
                t,
                day,
                hour,
                rng.below(60) as i64,
                rng.below(3),
                &mut rng,
            );
        }
        // Background: three a day at daytime hours, outside the windows.
        for _ in 0..3 {
            let t = background[rng.below(background.len())];
            push(
                &mut plays,
                t,
                day,
                12 + rng.below(9) as i64,
                rng.below(60) as i64,
                rng.below(3),
                &mut rng,
            );
        }
        // December favourites.
        if l.month == 12 {
            for _ in 0..6 {
                let t = december[rng.below(december.len())];
                push(
                    &mut plays,
                    t,
                    day,
                    12 + rng.below(8) as i64,
                    rng.below(60) as i64,
                    0,
                    &mut rng,
                );
            }
        }
        // Comfort: each about every 12 days.
        for &t in &comfort {
            if rng.below(12) == 0 {
                push(
                    &mut plays,
                    t,
                    day,
                    14 + rng.below(6) as i64,
                    rng.below(60) as i64,
                    2,
                    &mut rng,
                );
            }
        }
        // Fading: heavy two to one years ago, nothing in the last 120 days.
        let age = end_day - day;
        if (365..730).contains(&age) {
            for _ in 0..2 {
                let t = fading[rng.below(fading.len())];
                push(
                    &mut plays,
                    t,
                    day,
                    15 + rng.below(5) as i64,
                    rng.below(60) as i64,
                    0,
                    &mut rng,
                );
            }
        } else if (120..365).contains(&age) && rng.below(10) == 0 {
            let t = fading[rng.below(fading.len())];
            push(&mut plays, t, day, 15, 0, 0, &mut rng);
        }
        // Rising: a trickle 120–30 days ago, then lots.
        if (30..120).contains(&age) && rng.below(15) == 0 {
            let t = rising[rng.below(rising.len())];
            push(&mut plays, t, day, 17, 0, 1, &mut rng);
        } else if age < 30 {
            for _ in 0..2 {
                let t = rising[rng.below(rising.len())];
                push(
                    &mut plays,
                    t,
                    day,
                    17 + rng.below(3) as i64,
                    rng.below(60) as i64,
                    1,
                    &mut rng,
                );
            }
        }
    }
    // Unfinished albums: the first one to three tracks, played from the album, two months ago.
    for (k, &a) in unfinished_albums.iter().enumerate() {
        let mut ts: Vec<usize> = (0..tracks.len())
            .filter(|&i| tracks[i].album_id == Some(a))
            .collect();
        ts.sort_by_key(|&i| tracks[i].track_no);
        let started = 1 + k % 3;
        for (n, &t) in ts.iter().take(started).enumerate() {
            let day = end_day - 60 + k as i64;
            push(&mut plays, t, day, 20, n as i64 * 5, 0, &mut rng);
            if let Some(p) = plays.last_mut() {
                p.source = Some("album".into());
                p.source_id = Some(a.to_string());
            }
        }
        planted.unfinished.push((a, started));
    }
    plays.sort_by_key(|p| p.at);
    let snap = Snapshot {
        tracks,
        albums,
        plays,
        now: NOW,
        utc_offset_min: -300,
        ..Default::default()
    };
    (snap, planted)
}

/// The day number of a local date (tests).
pub fn day(y: i64, m: i64, d: i64) -> i64 {
    days_from_civil(y, m, d)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn three_years_across_devices_and_zones() {
        let (s, p) = library();
        assert!(s.tracks.len() > 1000, "{} tracks", s.tracks.len());
        assert!(s.history_days() >= 3 * 365 - 1);
        let devices: std::collections::HashSet<_> =
            s.plays.iter().filter_map(|p| p.device.clone()).collect();
        assert_eq!(devices.len(), 3);
        let offsets: std::collections::HashSet<_> =
            s.plays.iter().filter_map(|p| p.utc_offset_min).collect();
        assert_eq!(offsets.len(), 3, "{offsets:?}");
        assert_eq!(p.mornings.len(), 40);
        assert_eq!(p.unfinished.len(), 5);
        assert!(s.plays.windows(2).all(|w| w[0].at <= w[1].at));
        assert!(s.plays.iter().all(|pl| pl.at < NOW));
    }
}
