//! The shared mix engine (docs/AUTO_MIXES.md §3): every mix is a [`Generator`]; the engine gives it
//! a [`Context`] (the snapshot, a seed, its parameters, what's excluded), takes back a [`Draft`]
//! (scored candidates with reasons, how to select and order them) and applies the rules every mix
//! shares: exclusions, variety, length, avoiding recent editions, ordering and the minimum size.

use std::collections::{HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::config::MixConfig;
use crate::order;
use crate::snapshot::{Index, Play, Snapshot, Track};
use crate::time::Local;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Group {
    Theme,
    TempoEnergy,
    TimeOfDay,
    History,
    Rediscover,
}

/// When a mix refreshes (local time).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Schedule {
    /// Every day at this hour.
    Daily { hour: u32 },
    /// Every week, on this weekday (0 = Monday) at this hour.
    Weekly { weekday: u32, hour: u32 },
    /// The first of every month.
    Monthly,
    /// Before a daily window: generated `lead_min` minutes before `start`, shown during it.
    Window { start: u32, end: u32, lead_min: u32 },
    /// Only when asked.
    OnDemand,
}

impl Schedule {
    /// Whether an edition should be made now: windowed mixes only from `lead_min` before their
    /// window until it ends; the others whenever their period has none yet.
    pub fn due(&self, now: &Local) -> bool {
        match *self {
            Schedule::Window {
                start,
                end,
                lead_min,
            } => {
                let minutes = now.hour * 60 + now.minute;
                let until = (i64::from(start) * 60 - minutes).rem_euclid(24 * 60);
                crate::time::in_window(now.hour, (start, end)) || until <= i64::from(lead_min)
            }
            Schedule::OnDemand => false,
            _ => true,
        }
    }

    /// The period an edition made now belongs to: a new period means a new edition.
    pub fn period(&self, now: &Local) -> String {
        match *self {
            // Before the refresh hour, the period is still yesterday's.
            Schedule::Daily { hour } => {
                let day = if now.hour < i64::from(hour) {
                    now.day - 1
                } else {
                    now.day
                };
                Local::at(day * crate::time::DAY, 0).date()
            }
            Schedule::Weekly { weekday, hour } => {
                let mut day = now.day - (now.weekday - i64::from(weekday)).rem_euclid(7);
                if day == now.day && now.hour < i64::from(hour) {
                    day -= 7;
                }
                Local::at(day * crate::time::DAY, 0).iso_week()
            }
            Schedule::Monthly => now.month_id(),
            Schedule::Window { start, end, .. } => {
                // The window on now, else the next one; named by the day it starts.
                let hour = now.hour;
                let (s, e) = (i64::from(start), i64::from(end));
                let day = if crate::time::in_window(hour, (start, end)) {
                    if s > e && hour < e {
                        now.day - 1
                    } else {
                        now.day
                    }
                } else if hour < s {
                    now.day
                } else {
                    now.day + 1
                };
                Local::at(day * crate::time::DAY, 0).date()
            }
            Schedule::OnDemand => "on-demand".into(),
        }
    }
}

/// A parameter of a mix, for its Tune sheet.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ParamDef {
    pub key: String,
    pub label: String,
    pub kind: ParamKind,
    pub default: serde_json::Value,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum ParamKind {
    Number { min: f64, max: f64, step: f64 },
    Bool,
    Choice { options: Vec<(String, String)> },
    Text,
}

/// One candidate track, its score (higher first) and why it's there.
#[derive(Debug, Clone, PartialEq)]
pub struct Cand {
    pub track: usize,
    pub score: f64,
    pub reason: String,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Select {
    /// Highest scores first, under the variety caps.
    Best,
    /// In the order given (albums played through, release order), only exclusions and length.
    AsGiven,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Order {
    Flow,
    Strict,
    EnergyCurve { from: f32, to: f32 },
    Gradient,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Variety {
    /// The usual rules: artists spaced, per-artist and per-album caps.
    Normal,
    /// About one artist or album: no caps, no spacing.
    About,
}

/// What a generator returns.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub title: String,
    pub subtitle: String,
    /// Extra header text (a career's year span).
    pub header: Option<String>,
    /// A CSS colour to tint the card and page (Colour Mix).
    pub tint: Option<String>,
    /// What the edition is about, so it isn't repeated too soon.
    pub topic: Option<String>,
    /// Built from simple rules while there's too little history ("Still learning").
    pub still_learning: bool,
    pub candidates: Vec<Cand>,
    pub select: Select,
    pub order: Order,
    pub variety: Variety,
    pub max_tracks: Option<usize>,
    pub max_minutes: Option<u32>,
    /// Looser per-album and per-artist caps for mixes whose theme spans few albums (a thread).
    pub max_per_album: Option<usize>,
    pub max_per_artist: Option<usize>,
}

impl Draft {
    pub fn new(
        title: impl Into<String>,
        subtitle: impl Into<String>,
        candidates: Vec<Cand>,
    ) -> Self {
        Self {
            title: title.into(),
            subtitle: subtitle.into(),
            header: None,
            tint: None,
            topic: None,
            still_learning: false,
            candidates,
            select: Select::Best,
            order: Order::Flow,
            variety: Variety::Normal,
            max_tracks: None,
            max_minutes: None,
            max_per_album: None,
            max_per_artist: None,
        }
    }
}

/// Why a mix isn't published now.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hidden(pub String);

pub trait Generator: Send + Sync {
    fn id(&self) -> &'static str;
    fn name(&self) -> &'static str;
    fn description(&self) -> &'static str;
    fn group(&self) -> Group;
    fn params(&self, _cfg: &MixConfig) -> Vec<ParamDef> {
        Vec::new()
    }
    fn schedule(&self, cfg: &MixConfig) -> Schedule;
    /// How many editions it makes per period (Common Thread makes three: `id`, `id-2`, `id-3`).
    fn instances(&self, _cfg: &MixConfig) -> usize {
        1
    }
    /// Whether its current edition belongs on Home right now (time-based mixes: in their window).
    fn on_home(&self, _now: &Local, _cfg: &MixConfig) -> bool {
        true
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden>;
}

/// FNV-1a: stable across devices and runs.
pub fn hash(text: &str) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in text.bytes() {
        h ^= u64::from(b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// What a generator sees.
pub struct Context<'a> {
    pub snap: &'a Snapshot,
    pub idx: &'a Index,
    pub cfg: &'a MixConfig,
    pub mix_id: &'a str,
    pub period: &'a str,
    pub seed: u64,
    pub params: &'a serde_json::Map<String, serde_json::Value>,
    pub now: Local,
    /// Per track: may it be used (not excluded, broken, "skip when shuffling", or never in this
    /// mix)?
    pub usable: Vec<bool>,
}

impl std::fmt::Debug for Context<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Context")
            .field("mix_id", &self.mix_id)
            .field("period", &self.period)
            .finish_non_exhaustive()
    }
}

impl<'a> Context<'a> {
    pub fn new(
        snap: &'a Snapshot,
        idx: &'a Index,
        cfg: &'a MixConfig,
        mix_id: &'a str,
        period: &'a str,
        params: &'a serde_json::Map<String, serde_json::Value>,
    ) -> Self {
        let never = snap.never_in.get(mix_id);
        let ex = &snap.exclusions;
        let usable = snap
            .tracks
            .iter()
            .map(|t| {
                !t.f.broken
                    && !t.skip_shuffle
                    && !ex.tracks.contains(&t.uid)
                    && !ex.artists.contains(&t.artist)
                    && !ex.artists.contains(&t.albumartist)
                    && !t.album_id.is_some_and(|a| ex.albums.contains(&a))
                    && !ex.genres.contains(&t.genre)
                    && !never.is_some_and(|n| n.contains(&t.uid))
            })
            .collect();
        Self {
            snap,
            idx,
            cfg,
            mix_id,
            period,
            seed: hash(&format!("{mix_id}/{period}")),
            params,
            now: Local::at(snap.now, snap.utc_offset_min),
            usable,
        }
    }

    pub fn track(&self, i: usize) -> &Track {
        &self.snap.tracks[i]
    }

    /// A number in [0, 1), fixed for this edition and `key`.
    pub fn chance(&self, key: &str) -> f64 {
        (hash(key) ^ self.seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) as f64 / u64::MAX as f64
    }

    /// The local time of a listen (its own offset, else this device's).
    pub fn local(&self, p: &Play) -> Local {
        Local::at(p.at, p.utc_offset_min.unwrap_or(self.snap.utc_offset_min))
    }

    /// Listens of a track, oldest first.
    pub fn plays(&self, i: usize) -> impl Iterator<Item = &Play> + '_ {
        self.idx.plays_of[i].iter().map(|&p| &self.snap.plays[p])
    }

    /// Completed listens of a track since `since` (seconds since the epoch).
    pub fn plays_since(&self, i: usize, since: i64) -> usize {
        self.plays(i)
            .filter(|p| p.completed && p.at >= since)
            .count()
    }

    pub fn play_count(&self, i: usize) -> usize {
        self.plays(i).filter(|p| p.completed).count()
    }

    pub fn param_f64(&self, key: &str, default: f64) -> f64 {
        self.params
            .get(key)
            .and_then(serde_json::Value::as_f64)
            .unwrap_or(default)
    }

    pub fn param_bool(&self, key: &str, default: bool) -> bool {
        self.params
            .get(key)
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(default)
    }

    pub fn param_str(&self, key: &str) -> Option<&str> {
        self.params.get(key).and_then(serde_json::Value::as_str)
    }

    /// Topics of this mix's editions within `days`.
    pub fn recent_topics(&self, days: i64) -> HashSet<String> {
        let since = self.snap.now - days * crate::time::DAY;
        self.snap
            .past
            .get(base_id(self.mix_id))
            .into_iter()
            .flatten()
            .chain(self.snap.past.get(self.mix_id).into_iter().flatten())
            .filter(|e| e.created_at >= since)
            .filter_map(|e| e.topic.clone())
            .collect()
    }
}

/// The mix an instance id belongs to: `common-thread-2` → `common-thread`.
pub fn base_id(mix_id: &str) -> &str {
    match mix_id.rsplit_once('-') {
        Some((base, n)) if n.chars().all(|c| c.is_ascii_digit()) && !n.is_empty() => base,
        _ => mix_id,
    }
}

/// One track of an edition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub track_id: i64,
    pub uid: String,
    pub audio_hash: String,
    pub reason: String,
}

/// A finished edition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Edition {
    pub mix_id: String,
    pub period: String,
    pub title: String,
    pub subtitle: String,
    pub header: Option<String>,
    pub tint: Option<String>,
    pub topic: Option<String>,
    pub still_learning: bool,
    pub items: Vec<Item>,
    /// Up to four different covers, for the mosaic.
    pub art: Vec<String>,
    pub duration_ms: i64,
}

/// Runs a generator and applies the shared rules. `Err` when the mix isn't published now.
pub fn run(
    generator: &dyn Generator,
    snap: &Snapshot,
    idx: &Index,
    cfg: &MixConfig,
    mix_id: &str,
    period: &str,
    params: &serde_json::Map<String, serde_json::Value>,
) -> Result<Edition, Hidden> {
    let ctx = Context::new(snap, idx, cfg, mix_id, period, params);
    let draft = generator.generate(&ctx)?;
    finish(&ctx, draft)
}

fn finish(ctx: &Context, draft: Draft) -> Result<Edition, Hidden> {
    let cfg = &ctx.cfg.engine;
    let max_tracks = draft.max_tracks.unwrap_or(cfg.max_tracks);
    let max_ms = i64::from(draft.max_minutes.unwrap_or(cfg.max_minutes)) * 60_000;
    // Tracks in this mix's recent editions are avoided (used only to make up the numbers).
    let recent: HashSet<&str> = ctx
        .snap
        .past
        .get(ctx.mix_id)
        .into_iter()
        .flatten()
        .filter(|e| e.period != ctx.period)
        .take(cfg.avoid_editions)
        .flat_map(|e| e.track_uids.iter().map(String::as_str))
        .collect();
    let mut cands: Vec<&crate::engine::Cand> = Vec::new();
    let mut seen = HashSet::new();
    for c in &draft.candidates {
        if ctx.usable.get(c.track).copied().unwrap_or(false) && seen.insert(c.track) {
            cands.push(c);
        }
    }
    if draft.select == Select::Best {
        cands.sort_by(|a, b| {
            b.score.total_cmp(&a.score).then_with(|| {
                let ka = ctx.chance(&ctx.track(a.track).uid);
                let kb = ctx.chance(&ctx.track(b.track).uid);
                ka.total_cmp(&kb)
            })
        });
    }
    let capped = draft.variety == Variety::Normal && draft.select == Select::Best;
    let cap_album = draft.max_per_album.unwrap_or(cfg.max_per_album);
    let cap_artist = draft.max_per_artist.unwrap_or(cfg.max_per_artist);
    let mut chosen: Vec<&Cand> = Vec::new();
    let mut ms = 0i64;
    let mut per_artist: HashMap<&str, usize> = HashMap::new();
    let mut per_album: HashMap<i64, usize> = HashMap::new();
    for pass in 0..2 {
        for c in &cands {
            if chosen.len() >= max_tracks || chosen.iter().any(|x| x.track == c.track) {
                continue;
            }
            let t = ctx.track(c.track);
            if pass == 0 && recent.contains(t.uid.as_str()) && draft.select == Select::Best {
                continue;
            }
            if capped {
                if per_artist.get(t.artist.as_str()).copied().unwrap_or(0) >= cap_artist {
                    continue;
                }
                if t.album_id
                    .is_some_and(|a| per_album.get(&a).copied().unwrap_or(0) >= cap_album)
                {
                    continue;
                }
            }
            if ms + t.duration_ms > max_ms && !chosen.is_empty() {
                if draft.select == Select::AsGiven {
                    break;
                }
                continue;
            }
            ms += t.duration_ms;
            *per_artist.entry(t.artist.as_str()).or_default() += 1;
            if let Some(a) = t.album_id {
                *per_album.entry(a).or_default() += 1;
            }
            chosen.push(c);
        }
        if chosen.len() >= cfg.min_tracks || draft.select == Select::AsGiven {
            break;
        }
    }
    // A mix the owner sized themselves (a 30-minute run) is full when its time is.
    let full_by_time = draft.max_minutes.is_some() && ms * 10 >= max_ms * 9;
    if chosen.len() < cfg.min_tracks && !full_by_time {
        return Err(Hidden(format!(
            "Only {} good {} for now (a mix needs {}).",
            chosen.len(),
            if chosen.len() == 1 { "track" } else { "tracks" },
            cfg.min_tracks
        )));
    }
    let tracks: Vec<&Track> = chosen.iter().map(|c| ctx.track(c.track)).collect();
    let order: Vec<usize> = match draft.order {
        Order::Flow => order::flow(&tracks, ctx.seed),
        Order::Strict => (0..tracks.len()).collect(),
        Order::EnergyCurve { from, to } => order::energy_curve(&tracks, from, to),
        Order::Gradient => order::gradient(&tracks),
    };
    let mut ordered: Vec<&Track> = order.iter().map(|&i| tracks[i]).collect();
    if draft.variety == Variety::Normal && !matches!(draft.order, Order::Strict | Order::Gradient) {
        order::space_artists(&mut ordered, cfg.artist_gap, true);
    }
    let reason_of: HashMap<i64, &str> = chosen
        .iter()
        .map(|c| (ctx.track(c.track).id, c.reason.as_str()))
        .collect();
    let mut art = Vec::new();
    for t in &ordered {
        if let Some(a) = &t.art
            && !art.contains(a)
            && art.len() < 4
        {
            art.push(a.clone());
        }
    }
    Ok(Edition {
        mix_id: ctx.mix_id.to_owned(),
        period: ctx.period.to_owned(),
        title: draft.title,
        subtitle: draft.subtitle,
        header: draft.header,
        tint: draft.tint,
        topic: draft.topic,
        still_learning: draft.still_learning,
        duration_ms: ordered.iter().map(|t| t.duration_ms).sum(),
        items: ordered
            .iter()
            .map(|t| Item {
                track_id: t.id,
                uid: t.uid.clone(),
                audio_hash: t.audio_hash.clone(),
                reason: reason_of.get(&t.id).copied().unwrap_or("").to_owned(),
            })
            .collect(),
        art,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::snapshot::{Exclusions, PastEdition};

    /// Every track, scored by id, with a reason.
    struct All;
    impl Generator for All {
        fn id(&self) -> &'static str {
            "all"
        }
        fn name(&self) -> &'static str {
            "All"
        }
        fn description(&self) -> &'static str {
            "Everything"
        }
        fn group(&self) -> Group {
            Group::Theme
        }
        fn schedule(&self, _: &MixConfig) -> Schedule {
            Schedule::Daily { hour: 6 }
        }
        fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
            Ok(Draft::new(
                "All",
                "Everything",
                (0..ctx.snap.tracks.len())
                    .map(|i| Cand {
                        track: i,
                        score: ctx.track(i).id as f64,
                        reason: format!("Track {}", ctx.track(i).id),
                    })
                    .collect(),
            ))
        }
    }

    /// `n` tracks by `artists` artists, two albums each, four minutes long.
    fn snap(n: usize, artists: usize) -> Snapshot {
        Snapshot {
            tracks: (0..n)
                .map(|i| Track {
                    id: i as i64,
                    uid: format!("u{i}"),
                    audio_hash: format!("h{i}"),
                    artist: format!("artist {}", i % artists),
                    album_id: Some((i % (artists * 2)) as i64),
                    track_no: Some((i / (artists * 2)) as i32 + 1),
                    duration_ms: 240_000,
                    art: Some(format!("art{}", i % 7)),
                    ..Default::default()
                })
                .collect(),
            now: 1_797_071_400,
            ..Default::default()
        }
    }

    fn go(s: &Snapshot, period: &str) -> Result<Edition, Hidden> {
        let idx = s.index();
        run(
            &All,
            s,
            &idx,
            &MixConfig::default(),
            "all",
            period,
            &Default::default(),
        )
    }

    #[test]
    fn the_shared_rules_hold() {
        let s = snap(200, 20);
        let e = go(&s, "p1").expect("edition");
        let cfg = MixConfig::default().engine;
        // 25 tracks or 90 minutes: at 4 minutes each, 22 tracks.
        assert_eq!(e.items.len(), 22);
        assert!(e.duration_ms <= 90 * 60_000);
        let artist = |it: &Item| s.tracks[it.track_id as usize].artist.clone();
        let album = |it: &Item| s.tracks[it.track_id as usize].album_id;
        for w in e.items.windows(cfg.artist_gap) {
            let mut a: Vec<String> = w.iter().map(artist).collect();
            a.sort();
            a.dedup();
            assert_eq!(a.len(), w.len(), "no artist twice within four tracks");
        }
        let mut per_artist: HashMap<String, usize> = HashMap::new();
        let mut per_album: HashMap<Option<i64>, usize> = HashMap::new();
        for it in &e.items {
            *per_artist.entry(artist(it)).or_default() += 1;
            *per_album.entry(album(it)).or_default() += 1;
        }
        assert!(per_artist.values().all(|&n| n <= cfg.max_per_artist));
        assert!(per_album.values().all(|&n| n <= cfg.max_per_album));
        assert!(e.items.iter().all(|i| i.reason.starts_with("Track ")));
        assert_eq!(e.art.len(), 4);
        // Deterministic: the same period gives the same edition.
        assert_eq!(go(&s, "p1"), Ok(e));
    }

    #[test]
    fn exclusions_feedback_and_recent_editions_apply() {
        let mut s = snap(200, 20);
        let first = go(&s, "p1").expect("edition");
        s.past.insert(
            "all".into(),
            vec![PastEdition {
                period: "p1".into(),
                created_at: s.now - 86_400,
                track_uids: first.items.iter().map(|i| i.uid.clone()).collect(),
                topic: None,
            }],
        );
        s.tracks[199].skip_shuffle = true;
        s.tracks[198].f.broken = true;
        s.exclusions = Exclusions {
            artists: ["artist 17".to_owned()].into(),
            ..Default::default()
        };
        s.never_in.insert("all".into(), ["u196".to_owned()].into());
        let second = go(&s, "p2").expect("edition");
        let uids: HashSet<&str> = second.items.iter().map(|i| i.uid.as_str()).collect();
        for u in ["u199", "u198", "u196", "u197"] {
            assert!(!uids.contains(u), "{u} left out");
        }
        assert!(
            first.items.iter().all(|i| !uids.contains(i.uid.as_str())),
            "the previous edition's tracks are avoided while others are available"
        );
    }

    #[test]
    fn too_few_tracks_hide_the_mix() {
        let s = snap(11, 11);
        let err = go(&s, "p1").expect_err("hidden");
        assert!(err.0.contains("11"));
    }

    #[test]
    fn periods_follow_the_schedule() {
        // Saturday 2026-12-12 05:30 local.
        let now = Local::at(1_797_071_400, -300);
        assert_eq!(Schedule::Daily { hour: 6 }.period(&now), "2026-12-11");
        assert_eq!(Schedule::Daily { hour: 4 }.period(&now), "2026-12-12");
        assert_eq!(
            Schedule::Weekly {
                weekday: 0,
                hour: 6
            }
            .period(&now),
            "2026-W50"
        );
        assert_eq!(Schedule::Monthly.period(&now), "2026-12");
        // Mornings start at 5: generated an hour before, it's today's.
        let w = Schedule::Window {
            start: 5,
            end: 11,
            lead_min: 60,
        };
        assert_eq!(w.period(&now), "2026-12-12");
        assert!(w.due(&now));
        // Late night (22:00) at 05:30: the next one is tonight's, not due yet.
        let late = Schedule::Window {
            start: 22,
            end: 3,
            lead_min: 60,
        };
        assert_eq!(late.period(&now), "2026-12-12");
        assert!(!late.due(&now));
        // At 01:00 the window that started last night is on.
        let night = Local::at(1_797_071_400 - 4 * 3600 - 30 * 60, -300);
        assert_eq!(late.period(&night), "2026-12-11");
        assert!(late.due(&night));
        assert_eq!(base_id("common-thread-2"), "common-thread");
        assert_eq!(base_id("wind-down"), "wind-down");
    }
}
