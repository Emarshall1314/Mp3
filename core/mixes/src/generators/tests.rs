//! Every generator against the synthetic three-year library (`testlib`): who it selects, who it
//! leaves out, and how it orders them.

use std::collections::{HashMap, HashSet};

use super::*;
use crate::config::MixConfig;
use crate::engine::{Edition, Hidden, run};
use crate::snapshot::{PastEdition, Snapshot};
use crate::testlib::{self, NOW, Planted};
use crate::time::{DAY, Local};

fn lib() -> (Snapshot, Planted) {
    testlib::library()
}

fn make(
    s: &Snapshot,
    id: &str,
    period: &str,
    params: serde_json::Value,
) -> Result<Edition, Hidden> {
    let g = by_id(id).expect("generator");
    let idx = s.index();
    let params = params.as_object().cloned().unwrap_or_default();
    run(
        g.as_ref(),
        s,
        &idx,
        &MixConfig::default(),
        id,
        period,
        &params,
    )
}

fn track<'a>(s: &'a Snapshot, uid: &str) -> &'a crate::snapshot::Track {
    s.tracks.iter().find(|t| t.uid == uid).expect("track")
}

fn share_in(e: &Edition, set: &[String]) -> f32 {
    let set: HashSet<&str> = set.iter().map(String::as_str).collect();
    e.items
        .iter()
        .filter(|i| set.contains(i.uid.as_str()))
        .count() as f32
        / e.items.len() as f32
}

#[test]
fn every_mix_is_listed_once() {
    let ids: Vec<&str> = all().iter().map(|g| g.id()).collect();
    let unique: HashSet<&&str> = ids.iter().collect();
    assert_eq!(unique.len(), ids.len());
    assert_eq!(
        ids.len(),
        16,
        "twelve mixes (Mornings and Late Night are two, Rising and Fading two) plus the two Rediscover ones"
    );
    assert!(by_id("common-thread-3").is_some());
}

#[test]
fn mornings_and_late_night_learn_their_windows() {
    let (s, p) = lib();
    let m = make(&s, "mornings", "2026-12-12", serde_json::json!({})).expect("mornings");
    assert!(!m.still_learning);
    let learned = share_in(&m, &p.mornings);
    assert!(
        (0.6..=0.8).contains(&learned),
        "about 70% learned: {learned}"
    );
    assert!(
        m.items
            .iter()
            .any(|i| i.reason.starts_with("You play this mostly in the morning"))
    );
    assert!(
        m.items
            .iter()
            .any(|i| i.reason.starts_with("Fits your mornings"))
    );
    // Late-night tracks don't leak in as learned morning tracks.
    assert!(share_in(&m, &p.late_night) < 0.1);
    let l = make(&s, "late-night", "2026-12-12", serde_json::json!({})).expect("late");
    assert!(share_in(&l, &p.late_night) >= 0.6);
    // All-day favourites (comfort tracks played in the afternoon) don't take over.
    assert!(share_in(&m, &p.comfort) < 0.1);
}

#[test]
fn mornings_cold_start_says_still_learning() {
    let (mut s, _) = lib();
    s.plays.truncate(50);
    s.now = s.plays.last().map_or(NOW, |p| p.at) + DAY;
    let m = make(&s, "mornings", "2026-12-12", serde_json::json!({})).expect("cold start");
    assert!(m.still_learning);
    assert!(m.subtitle.starts_with("Still learning"));
    for it in &m.items {
        let t = track(&s, &it.uid);
        assert!(t.f.brightness.unwrap_or(0.0) >= 0.5);
        let bpm = t.f.bpm.unwrap_or(0.0);
        assert!((90.0..=130.0).contains(&bpm));
    }
}

#[test]
fn on_this_day_is_oldest_first_with_dates() {
    let (s, _) = lib();
    let e = make(&s, "on-this-day", "2026-12-12", serde_json::json!({})).expect("on this day");
    let years: Vec<i64> = e
        .items
        .iter()
        .map(|i| {
            i.reason
                .rsplit(' ')
                .next()
                .and_then(|y| y.parse().ok())
                .unwrap_or(0)
        })
        .collect();
    assert!(years.windows(2).all(|w| w[0] <= w[1]), "{years:?}");
    assert!(years.iter().all(|&y| (2023..2026).contains(&y)));
    assert!(e.items[0].reason.starts_with("Played on Dec "));
}

#[test]
fn history_mixes_hide_without_enough_history() {
    let (mut s, _) = lib();
    let since = NOW - 100 * DAY;
    s.plays.retain(|p| p.at >= since);
    for id in [
        "on-this-day",
        "this-time-last-year",
        "rising",
        "fading",
        "comfort-rotation",
    ] {
        let e = make(&s, id, "p", serde_json::json!({}));
        assert!(e.is_err(), "{id} hidden with 100 days of history");
        assert!(e.unwrap_err().0.contains("history"));
    }
}

#[test]
fn this_time_last_year_brings_december_back() {
    let (s, p) = lib();
    let e = make(&s, "this-time-last-year", "2026-W50", serde_json::json!({})).expect("mix");
    assert!(
        share_in(&e, &p.december) > 0.5,
        "{}",
        share_in(&e, &p.december)
    );
    // Nothing played often in the last month.
    let idx = s.index();
    for it in &e.items {
        let t = idx.by_uid[&it.uid];
        let recent = idx.plays_of[t]
            .iter()
            .filter(|&&pl| s.plays[pl].at >= NOW - 30 * DAY)
            .count();
        assert!(recent < 3, "{} played {recent} times this month", it.uid);
    }
}

#[test]
fn rising_and_fading_find_their_tracks() {
    let (s, p) = lib();
    let r = make(&s, "rising", "2026-W50", serde_json::json!({})).expect("rising");
    // December songs rise every December too: both are rising, nothing else is.
    let up: Vec<String> = [p.rising.clone(), p.december.clone()].concat();
    assert!(share_in(&r, &up) >= 0.9, "{}", share_in(&r, &up));
    assert!(
        share_in(&r, &p.rising) >= 0.25,
        "{}",
        share_in(&r, &p.rising)
    );
    let f = make(&s, "fading", "2026-W50", serde_json::json!({})).expect("fading");
    assert!(
        share_in(&f, &p.fading) >= 0.8,
        "{}",
        share_in(&f, &p.fading)
    );
    assert!(share_in(&f, &p.rising) == 0.0);
}

#[test]
fn comfort_rotation_ranks_steadiness_and_changes_slowly() {
    let (mut s, p) = lib();
    let first = make(&s, "comfort-rotation", "2026-12", serde_json::json!({})).expect("comfort");
    // Comfort tracks, and the daily morning and late-night ones, are played nearly every month;
    // ranking is by months with a play, so those fill it rather than one-off heavy rotation.
    let steady: Vec<String> =
        [p.comfort.clone(), p.mornings.clone(), p.late_night.clone()].concat();
    assert!(
        share_in(&first, &steady) >= 0.9,
        "{}",
        share_in(&first, &steady)
    );
    assert!(
        share_in(&first, &p.comfort) >= 0.25,
        "{}",
        share_in(&first, &p.comfort)
    );
    assert!(
        share_in(&first, &p.fading) == 0.0,
        "two-year-old rotation isn't steady"
    );
    s.past.insert(
        "comfort-rotation".into(),
        vec![PastEdition {
            period: "2026-11".into(),
            created_at: NOW - 30 * DAY,
            track_uids: first.items.iter().map(|i| i.uid.clone()).collect(),
            topic: None,
        }],
    );
    let next = make(&s, "comfort-rotation", "2027-01", serde_json::json!({})).expect("next");
    let before: HashSet<&str> = first.items.iter().map(|i| i.uid.as_str()).collect();
    let new = next
        .items
        .iter()
        .filter(|i| !before.contains(i.uid.as_str()))
        .count();
    assert!(
        new <= MixConfig::default().history.comfort_swap,
        "{new} new tracks"
    );
}

#[test]
fn unfinished_business_picks_up_where_it_stopped() {
    let (s, p) = lib();
    let e = make(&s, "unfinished-business", "2026-W50", serde_json::json!({})).expect("mix");
    let idx = s.index();
    let mut seen_albums = Vec::new();
    for it in &e.items {
        let t = &s.tracks[idx.by_uid[&it.uid]];
        let a = t.album_id.expect("album");
        if seen_albums.last() != Some(&a) {
            seen_albums.push(a);
            // The first track of each album here is the one after those already played.
            let started = p
                .unfinished
                .iter()
                .find(|u| u.0 == a)
                .map(|u| u.1)
                .expect("planted");
            assert_eq!(t.track_no, Some(started as i32 + 1), "album {a}");
        }
    }
    assert!((3..=4).contains(&seen_albums.len()), "{seen_albums:?}");
    // Each album's tracks in order.
    for w in e.items.windows(2) {
        let (a, b) = (
            &s.tracks[idx.by_uid[&w[0].uid]],
            &s.tracks[idx.by_uid[&w[1].uid]],
        );
        if a.album_id == b.album_id {
            assert!(a.track_no < b.track_no);
        }
    }
}

#[test]
fn the_backlog_plays_whole_albums_oldest_first_and_moves_on() {
    let (mut s, p) = lib();
    let e = make(&s, "backlog", "2026-W50", serde_json::json!({})).expect("backlog");
    let idx = s.index();
    let albums: Vec<i64> = {
        let mut v: Vec<i64> = Vec::new();
        for it in &e.items {
            let a = s.tracks[idx.by_uid[&it.uid]].album_id.expect("album");
            if v.last() != Some(&a) {
                v.push(a);
            }
        }
        v
    };
    assert!(albums.iter().all(|a| p.backlog.contains(a)));
    let added: Vec<i64> = albums
        .iter()
        .map(|a| {
            s.albums
                .iter()
                .find(|x| x.id == *a)
                .map_or(0, |x| x.added_at)
        })
        .collect();
    assert!(added.windows(2).all(|w| w[0] <= w[1]), "oldest first");
    // Once the first album has been played, the next edition starts after it.
    let first = albums[0];
    let t = idx.by_album[&first][0];
    s.plays.push(crate::snapshot::Play {
        track: t,
        at: NOW - DAY,
        completed: true,
        ..Default::default()
    });
    let next = make(&s, "backlog", "2026-W51", serde_json::json!({})).expect("next");
    let idx2 = s.index();
    assert!(
        next.items
            .iter()
            .all(|i| s.tracks[idx2.by_uid[&i.uid]].album_id != Some(first))
    );
}

#[test]
fn common_thread_titles_its_thread_and_keeps_to_it() {
    let (s, _) = lib();
    let mut topics = HashSet::new();
    for n in 1..=3 {
        let id = if n == 1 {
            "common-thread".to_owned()
        } else {
            format!("common-thread-{n}")
        };
        let e = make(&s, &id, "2026-12-12", serde_json::json!({})).expect("thread");
        let topic = e.topic.clone().expect("topic");
        assert!(
            topics.insert(topic.clone()),
            "three different threads a day"
        );
        // Every track shares the thread, and reasons say so.
        let reason = &e.items[0].reason;
        assert!(e.items.iter().all(|i| &i.reason == reason));
        assert!(!topic.starts_with("album"), "album is never a thread");
        let albums: HashSet<Option<i64>> =
            e.items.iter().map(|i| track(&s, &i.uid).album_id).collect();
        let artists: HashSet<&str> = e
            .items
            .iter()
            .map(|i| track(&s, &i.uid).artist.as_str())
            .collect();
        assert!(albums.len() >= 3 || artists.len() >= 3);
    }
    // A thread used in the last 30 days isn't picked again.
    let first = make(&s, "common-thread", "2026-12-12", serde_json::json!({})).expect("thread");
    let mut s2 = s.clone();
    s2.past.insert(
        "common-thread".into(),
        vec![PastEdition {
            period: "2026-12-11".into(),
            created_at: NOW - DAY,
            track_uids: vec![],
            topic: first.topic.clone(),
        }],
    );
    let again = make(&s2, "common-thread", "2026-12-12", serde_json::json!({})).expect("thread");
    assert_ne!(again.topic, first.topic);
    // On demand: the threads a track belongs to, and a mix around one.
    let idx = s.index();
    let i = idx.by_uid[&first.items[0].uid];
    let threads = theme::threads_of(&s, &MixConfig::default(), i);
    let topic = first.topic.clone().expect("topic");
    assert!(threads.iter().any(|t| t.0 == topic), "{threads:?}");
    let on_demand = make(
        &s,
        "common-thread",
        "on-demand",
        serde_json::json!({ "thread": topic }),
    )
    .expect("on demand");
    assert_eq!(on_demand.topic, first.topic);
}

#[test]
fn featured_artists_are_read_from_names() {
    assert_eq!(
        theme::featured("Artist feat. Guest & Other"),
        ["Guest", "Other"]
    );
    assert_eq!(theme::featured("Song (ft. Guest)"), ["Guest"]);
    assert!(theme::featured("Plain").is_empty());
}

#[test]
fn career_retrospective_is_chronological_studio_albums() {
    let (s, _) = lib();
    let e = make(
        &s,
        "career-retrospective",
        "2026-W50",
        serde_json::json!({ "artist": "Artist 03" }),
    )
    .expect("career");
    let idx = s.index();
    let mut last = (0, 0);
    for it in &e.items {
        let t = &s.tracks[idx.by_uid[&it.uid]];
        let a = &s.albums[idx.albums[&t.album_id.expect("album")]];
        assert_eq!(a.albumartist, "Artist 03");
        assert!(
            !a.release_types
                .iter()
                .any(|x| x == "live" || x == "ep" || x == "compilation")
        );
        let key = (a.original_year.unwrap_or(0), t.track_no.unwrap_or(0));
        assert!(key >= last, "chronological");
        last = key;
    }
    let header = e.header.clone().expect("year span");
    assert!(header.contains('–') || header.len() == 4);
    let minutes = e.duration_ms / 60_000;
    assert!(minutes <= 105, "{minutes} minutes");
    // Scheduled: an artist with at least four releases.
    let sched = make(
        &s,
        "career-retrospective",
        "2026-W50",
        serde_json::json!({}),
    )
    .expect("scheduled");
    let artist = sched.topic.expect("artist");
    assert!(theme::releases(&s, &idx, &MixConfig::default(), &artist).len() >= 4);
}

#[test]
fn colour_mix_keeps_to_one_colour_and_tints() {
    let (s, _) = lib();
    let e = make(
        &s,
        "colour-mix",
        "2026-W50",
        serde_json::json!({ "family": "blue" }),
    )
    .expect("colour");
    assert_eq!(e.title, "Blue Covers");
    assert!(e.tint.as_deref().is_some_and(|t| t.starts_with("oklch")));
    let mut per_album: HashMap<Option<i64>, usize> = HashMap::new();
    for it in &e.items {
        let t = track(&s, &it.uid);
        assert_eq!(t.f.colour_family.as_deref(), Some("blue"));
        assert!(
            t.f.colour_share.unwrap_or(0.0) >= 0.35,
            "a large share of the cover"
        );
        *per_album.entry(t.album_id).or_default() += 1;
    }
    assert!(per_album.values().all(|&n| n <= 2));
    let g = make(
        &s,
        "colour-mix",
        "2026-W50",
        serde_json::json!({ "family": "blue", "gradient": true }),
    )
    .expect("gradient");
    let l: Vec<f32> = g
        .items
        .iter()
        .map(|i| track(&s, &i.uid).f.colour_l.unwrap_or(0.0))
        .collect();
    assert!(l.windows(2).all(|w| w[0] <= w[1]), "drifts through shades");
}

#[test]
fn steady_tempo_holds_its_range() {
    let (s, _) = lib();
    let run_mix = make(
        &s,
        "steady-tempo",
        "run-30",
        serde_json::json!({ "preset": "run", "minutes": 30 }),
    )
    .expect("run");
    for it in &run_mix.items {
        let t = track(&s, &it.uid);
        let bpm = t.f.bpm.unwrap_or(0.0);
        assert!(t.f.bpm_conf >= 0.5, "confident estimates only");
        assert_ne!(t.f.tempo_steady, Some(false), "no drifting tempos");
        let felt = [bpm, bpm * 2.0, bpm / 2.0];
        assert!(felt.iter().any(|b| (160.0..=180.0).contains(b)), "{bpm}");
    }
    assert!(
        run_mix
            .items
            .iter()
            .any(|i| i.reason.contains("double time")),
        "half/double time on for Run"
    );
    assert!(run_mix.duration_ms <= 30 * 60_000);
    let custom = make(&s, "steady-tempo", "custom", serde_json::json!({ "preset": "custom", "target": 128, "tolerance": 3, "halfDouble": false })).expect("custom");
    for it in &custom.items {
        let bpm = track(&s, &it.uid).f.bpm.unwrap_or(0.0);
        assert!((125.0..=131.0).contains(&bpm), "{bpm}");
    }
}

#[test]
fn wind_down_eases_down_with_familiar_music() {
    let (s, _) = lib();
    let e = make(&s, "wind-down", "2026-12-12", serde_json::json!({})).expect("wind down");
    let energies: Vec<f32> = e
        .items
        .iter()
        .map(|i| track(&s, &i.uid).f.energy.unwrap_or(0.0))
        .collect();
    // Falls overall: the first quarter is clearly livelier than the last.
    let q = energies.len() / 4;
    let first: f32 = energies[..q].iter().sum::<f32>() / q as f32;
    let last: f32 = energies[energies.len() - q..].iter().sum::<f32>() / q as f32;
    assert!(first > last + 0.1, "{energies:?}");
    let idx = s.index();
    let familiar = e
        .items
        .iter()
        .filter(|i| {
            let t = idx.by_uid[&i.uid];
            s.tracks[t].favourite || !idx.plays_of[t].is_empty()
        })
        .count();
    assert!(familiar as f32 / e.items.len() as f32 >= 0.7);
    for it in &e.items {
        assert!(
            track(&s, &it.uid).f.lra.unwrap_or(99.0) <= 12.0,
            "no jarring dynamics"
        );
    }
    assert!(e.duration_ms <= 45 * 60_000);
}

#[test]
fn rediscover_mixes_still_work() {
    let (s, _) = lib();
    let f = make(
        &s,
        "forgotten-favourites",
        "2026-12-12",
        serde_json::json!({}),
    )
    .expect("forgotten");
    let idx = s.index();
    for it in &f.items {
        let t = idx.by_uid[&it.uid];
        let last = idx.plays_of[t]
            .iter()
            .map(|&p| s.plays[p].at)
            .max()
            .unwrap_or(0);
        assert!(last < NOW - 42 * DAY);
    }
    let d = make(&s, "deep-cuts", "2026-12-12", serde_json::json!({})).expect("deep cuts");
    for it in &d.items {
        assert!(idx.plays_of[idx.by_uid[&it.uid]].is_empty());
    }
}

#[test]
fn all_mixes_generate_within_the_budget() {
    let (s, _) = lib();
    let started = std::time::Instant::now();
    let now = Local::at(NOW, -300);
    let cfg = MixConfig::default();
    let mut made = 0;
    for g in all() {
        for n in 1..=g.instances(&cfg) {
            let id = if n == 1 {
                g.id().to_owned()
            } else {
                format!("{}-{n}", g.id())
            };
            let period = g.schedule(&cfg).period(&now);
            if make(&s, &id, &period, serde_json::json!({})).is_ok() {
                made += 1;
            }
        }
    }
    assert!(made >= 14, "{made} mixes made");
    assert!(started.elapsed().as_secs() < 20, "{:?}", started.elapsed());
}
