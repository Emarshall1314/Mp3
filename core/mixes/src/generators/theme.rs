//! Theme mixes (docs/AUTO_MIXES.md §4): each built around one shared trait named in its title.

use std::collections::{HashMap, HashSet};

use crate::colour::Family;
use crate::config::MixConfig;
use crate::engine::{
    Cand, Context, Draft, Generator, Group, Hidden, Order, ParamDef, ParamKind, Schedule, Select,
    Variety, base_id, hash,
};
use crate::snapshot::{Index, Snapshot};

// ---- Common Thread ----------------------------------------------------------------------

/// The credits threads are drawn from, with how titles and reasons name them.
const CREDITS: &[(&str, &str, &str)] = &[
    ("producer", "Produced by", "Also produced by"),
    ("composer", "Composed by", "Also composed by"),
    ("lyricist", "Words by", "Also with words by"),
    ("conductor", "Conducted by", "Also conducted by"),
    ("performer:orchestra", "Played by", "Also played by"),
    ("label", "On", "Also on"),
    ("mood", "Feeling", "Also feeling"),
    ("releasecountry", "Released in", "Also released in"),
];

/// Lower case, letters and digits only: for matching names and titles.
fn norm(s: &str) -> String {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join(" ")
}

/// Featured artists named in an artist or title field: "A feat. B & C", "(ft. B)", "featuring B".
pub fn featured(text: &str) -> Vec<String> {
    let lower = text.to_lowercase();
    for marker in [
        " featuring ",
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        "(feat. ",
        "(ft. ",
        "(featuring ",
    ] {
        if let Some(i) = lower.find(marker) {
            let rest = &text[i + marker.len()..];
            let rest = rest.split([')', ']']).next().unwrap_or(rest);
            return rest
                .split([',', '&'])
                .flat_map(|p| p.split(" and "))
                .map(|p| p.trim().to_owned())
                .filter(|p| !p.is_empty())
                .collect();
        }
    }
    Vec::new()
}

/// A thread: its id ("producer:Nigel Godrich"), its title, the reason each track gets, and its
/// tracks.
#[derive(Debug, Clone, PartialEq)]
pub struct Thread {
    pub id: String,
    pub title: String,
    pub reason: String,
    pub tracks: Vec<usize>,
}

/// Every trait shared by tracks of the library, before the size rules.
fn all_threads(snap: &Snapshot, cfg: &MixConfig) -> HashMap<String, Thread> {
    let mut threads: HashMap<String, Thread> = HashMap::new();
    let mut add = |id: String, title: String, reason: String, t: usize| {
        threads
            .entry(id.clone())
            .or_insert_with(|| Thread {
                id,
                title,
                reason,
                tracks: Vec::new(),
            })
            .tracks
            .push(t);
    };
    // Same song title by different artists: grouped by normalised title.
    let mut titles: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, t) in snap.tracks.iter().enumerate() {
        for &(field, title, reason) in CREDITS {
            for v in t.credits.get(field).into_iter().flatten() {
                let v = v.trim();
                if v.is_empty() {
                    continue;
                }
                add(
                    format!("{field}:{}", norm(v)),
                    format!("{title} {v}"),
                    format!("{reason} {v}"),
                    i,
                );
            }
        }
        for name in featured(&t.artist).into_iter().chain(featured(&t.title)) {
            add(
                format!("featuring:{}", norm(&name)),
                format!("Featuring {name}"),
                format!("Also featuring {name}"),
                i,
            );
        }
        if let Some(y) = t.f.original_year.or(t.year) {
            add(
                format!("year:{y}"),
                format!("All from {y}"),
                format!("From {y}"),
                i,
            );
        }
        if let Some(k) =
            t.f.key
                .filter(|_| t.f.key_conf >= cfg.analysis.min_key_conf)
        {
            add(
                format!("key:{}", k.name()),
                format!("All in {}", k.long_name()),
                format!("In {}", k.long_name()),
                i,
            );
        }
        if !t.genre.trim().is_empty() {
            add(
                format!("genre:{}", norm(&t.genre)),
                format!("All {}", t.genre.trim()),
                format!("Also {}", t.genre.trim()),
                i,
            );
        }
        let title_key = norm(&t.title);
        if title_key.len() >= 3 {
            titles.entry(title_key).or_default().push(i);
        }
    }
    for (key, list) in titles {
        let artists: HashSet<&str> = list
            .iter()
            .map(|&i| snap.tracks[i].artist.as_str())
            .collect();
        if artists.len() >= 2 {
            let shown = snap.tracks[list[0]].title.clone();
            for i in list {
                add(
                    format!("title:{key}"),
                    format!("Versions of “{shown}”"),
                    format!("Another “{shown}”"),
                    i,
                );
            }
        }
    }
    threads
}

/// Whether a thread is a good one: 12–60 tracks, from ≥ 3 albums or ≥ 3 artists, under 2 % of the
/// library. Album and album artist are never threads (they aren't collected).
fn qualifies(t: &Thread, snap: &Snapshot, cfg: &MixConfig) -> bool {
    let c = &cfg.common_thread;
    let n = t.tracks.len();
    let albums: HashSet<Option<i64>> = t.tracks.iter().map(|&i| snap.tracks[i].album_id).collect();
    let artists: HashSet<&str> = t
        .tracks
        .iter()
        .map(|&i| snap.tracks[i].artist.as_str())
        .collect();
    (c.min_tracks..=c.max_tracks).contains(&n)
        && (albums.len() >= c.min_albums || artists.len() >= c.min_artists)
        && (n as f32) < c.max_share * snap.tracks.len() as f32
}

/// The good threads a track belongs to, for its "Common Thread" menu.
pub fn threads_of(snap: &Snapshot, cfg: &MixConfig, track: usize) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = all_threads(snap, cfg)
        .into_values()
        .filter(|t| t.tracks.contains(&track) && qualifies(t, snap, cfg))
        .map(|t| (t.id, t.title))
        .collect();
    out.sort();
    out
}

#[derive(Debug)]
pub struct CommonThread;

impl Generator for CommonThread {
    fn id(&self) -> &'static str {
        "common-thread"
    }
    fn name(&self) -> &'static str {
        "Common Thread"
    }
    fn description(&self) -> &'static str {
        "Songs that share one thing: a producer, a year, a key, a label…"
    }
    fn group(&self) -> Group {
        Group::Theme
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Daily { hour: 4 }
    }
    fn instances(&self, cfg: &MixConfig) -> usize {
        cfg.common_thread.per_day
    }
    fn params(&self, _: &MixConfig) -> Vec<ParamDef> {
        vec![ParamDef {
            key: "thread".into(),
            label: "Thread".into(),
            kind: ParamKind::Text,
            default: serde_json::Value::Null,
        }]
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let c = &ctx.cfg.common_thread;
        let mut threads = all_threads(ctx.snap, ctx.cfg);
        let chosen = if let Some(id) = ctx.param_str("thread") {
            threads
                .remove(id)
                .ok_or_else(|| Hidden("That thread isn't in the library any more.".into()))?
        } else {
            // All instances rank the same way (seeded by the mix, not the instance), and
            // instance n takes the n-th thread, so a day's three are different.
            let instance: usize = ctx
                .mix_id
                .rsplit_once('-')
                .and_then(|(_, n)| n.parse().ok())
                .unwrap_or(1);
            let seed = hash(&format!("{}/{}", base_id(ctx.mix_id), ctx.period));
            let recent = ctx.recent_topics(c.repeat_days);
            let mut ranked: Vec<(f64, Thread)> = threads
                .into_values()
                .filter(|t| qualifies(t, ctx.snap, ctx.cfg) && !recent.contains(&t.id))
                .map(|t| {
                    // Music the owner plays or loves counts; chance keeps it varied.
                    let liked: f64 = t
                        .tracks
                        .iter()
                        .map(|&i| {
                            ctx.play_count(i).min(20) as f64
                                + if ctx.track(i).favourite { 10.0 } else { 0.0 }
                        })
                        .sum::<f64>()
                        / t.tracks.len() as f64;
                    let luck = (hash(&t.id) ^ seed).wrapping_mul(0x9E37_79B9_7F4A_7C15) as f64
                        / u64::MAX as f64;
                    (liked.ln_1p() + luck * 2.0, t)
                })
                .collect();
            ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.id.cmp(&b.1.id)));
            ranked
                .into_iter()
                .nth(instance.saturating_sub(1))
                .map(|r| r.1)
                .ok_or_else(|| Hidden("No more good threads today.".into()))?
        };
        // Favourites and much-played first, with a share of rarely played tracks kept in.
        let quota = ctx.cfg.engine.max_tracks;
        let rare_quota = (quota as f32 * c.rare_share).ceil() as usize;
        let mut rare_rank = 0;
        let mut tracks = chosen.tracks.clone();
        tracks.sort_by(|&a, &b| {
            ctx.chance(&ctx.track(a).uid)
                .total_cmp(&ctx.chance(&ctx.track(b).uid))
        });
        let cands = tracks
            .into_iter()
            .map(|t| {
                let plays = ctx.play_count(t);
                let rare = plays <= 1;
                let score = if rare {
                    rare_rank += 1;
                    if rare_rank <= rare_quota { 50.0 } else { 0.5 }
                } else {
                    plays.min(40) as f64 + if ctx.track(t).favourite { 20.0 } else { 0.0 }
                };
                Cand {
                    track: t,
                    score,
                    reason: chosen.reason.clone(),
                }
            })
            .collect();
        // A thread from three albums would make only six tracks at two per album, so the caps
        // stretch to let it reach a full mix (spacing artists still applies).
        let albums: HashSet<Option<i64>> = chosen
            .tracks
            .iter()
            .map(|&i| ctx.track(i).album_id)
            .collect();
        let artists: HashSet<&str> = chosen
            .tracks
            .iter()
            .map(|&i| ctx.track(i).artist.as_str())
            .collect();
        let need = ctx.cfg.engine.min_tracks;
        let mut d = Draft::new(chosen.title.clone(), "A Common Thread", cands);
        d.max_per_album = Some(
            ctx.cfg
                .engine
                .max_per_album
                .max(need.div_ceil(albums.len().max(1))),
        );
        d.max_per_artist = Some(
            ctx.cfg
                .engine
                .max_per_artist
                .max(need.div_ceil(artists.len().max(1))),
        );
        d.topic = Some(chosen.id.clone());
        d.order = Order::Flow;
        Ok(d)
    }
}

// ---- Career Retrospective ---------------------------------------------------------------

/// A title with edition words removed: "OK Computer (Remastered 2017)" and "OK Computer OKNOTOK
/// Deluxe" fold into "ok computer".
fn release_key(title: &str) -> String {
    let lower = title.to_lowercase();
    let cut = lower
        .find(['(', '['])
        .map_or(lower.as_str(), |i| &lower[..i]);
    let words: Vec<&str> = cut
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            !w.is_empty()
                && ![
                    "remastered",
                    "remaster",
                    "deluxe",
                    "expanded",
                    "edition",
                    "anniversary",
                    "reissue",
                ]
                .contains(w)
        })
        .collect();
    words.join(" ")
}

/// An artist's releases, oldest first: (representative album id, original year, its tracks).
pub fn releases(
    snap: &Snapshot,
    idx: &Index,
    cfg: &MixConfig,
    artist: &str,
) -> Vec<(i64, i32, Vec<usize>)> {
    let c = &cfg.career;
    let mut groups: HashMap<String, (i64, i32, Vec<usize>)> = HashMap::new();
    for a in &snap.albums {
        // Guest appearances (someone else's album) don't count.
        if a.albumartist != artist {
            continue;
        }
        let types = &a.release_types;
        let is = |t: &str| types.iter().any(|x| x == t);
        let ok = (!is("ep") || c.include_eps)
            && (!is("single") || c.include_singles)
            && (!is("live") || c.include_live)
            && (!(is("compilation") || a.compilation) || c.include_compilations);
        if !ok {
            continue;
        }
        let Some(tracks) = idx.by_album.get(&a.id) else {
            continue;
        };
        let year = a.original_year.or(a.year).unwrap_or(9999);
        let key = a
            .release_group
            .clone()
            .unwrap_or_else(|| release_key(&a.title));
        let entry = groups.entry(key).or_insert((a.id, year, tracks.clone()));
        // The earliest edition stands for the release.
        if year < entry.1 {
            *entry = (a.id, year, tracks.clone());
        }
    }
    let mut out: Vec<(i64, i32, Vec<usize>)> = groups.into_values().collect();
    out.sort_by_key(|r| (r.1, r.0));
    out
}

#[derive(Debug)]
pub struct CareerRetrospective;

impl Generator for CareerRetrospective {
    fn id(&self) -> &'static str {
        "career-retrospective"
    }
    fn name(&self) -> &'static str {
        "Career Retrospective"
    }
    fn description(&self) -> &'static str {
        "One artist from first release to last, in order."
    }
    fn group(&self) -> Group {
        Group::Theme
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Weekly {
            weekday: 3,
            hour: 4,
        }
    }
    fn params(&self, _: &MixConfig) -> Vec<ParamDef> {
        vec![ParamDef {
            key: "artist".into(),
            label: "Artist".into(),
            kind: ParamKind::Text,
            default: serde_json::Value::Null,
        }]
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let c = &ctx.cfg.career;
        let artist = match ctx.param_str("artist") {
            Some(a) => a.to_owned(),
            None => self.pick(ctx)?,
        };
        let rel = releases(ctx.snap, ctx.idx, ctx.cfg, &artist);
        if rel.is_empty() {
            return Err(Hidden(format!("No releases by {artist} in the library.")));
        }
        // Long careers get one track per release; aim for 60–90 minutes.
        let avg_ms = {
            let all: Vec<i64> = rel
                .iter()
                .flat_map(|r| r.2.iter().map(|&t| ctx.track(t).duration_ms))
                .collect();
            (all.iter().sum::<i64>() / all.len().max(1) as i64).max(60_000)
        };
        let target_tracks = (i64::from(c.max_minutes) * 60_000 / avg_ms).max(1) as usize;
        let per = (target_tracks / rel.len()).clamp(1, c.max_per_release);
        let mut cands = Vec::new();
        for (_, year, tracks) in &rel {
            let mut by_love: Vec<usize> = tracks.clone();
            by_love.sort_by(|&a, &b| {
                let s = |t: usize| ctx.play_count(t) + if ctx.track(t).favourite { 100 } else { 0 };
                s(b).cmp(&s(a)).then(a.cmp(&b))
            });
            let mut picks: Vec<usize> = by_love
                .iter()
                .take(per.saturating_sub(1).max(1))
                .copied()
                .collect();
            // With room for more than one, one rarely played track too.
            if per >= 2
                && let Some(&rare) = by_love.iter().rev().find(|t| !picks.contains(t))
            {
                picks.push(rare);
            }
            picks.sort_by_key(|&t| {
                (
                    ctx.track(t).disc_no.unwrap_or(1),
                    ctx.track(t).track_no.unwrap_or(0),
                )
            });
            for t in picks {
                let tr = ctx.track(t);
                cands.push(Cand {
                    track: t,
                    score: 0.0,
                    reason: format!(
                        "From {} ({year}){}",
                        tr.album,
                        if ctx.play_count(t) <= 1 {
                            ", rarely played"
                        } else {
                            ""
                        }
                    ),
                });
            }
        }
        let first = rel.first().map_or(0, |r| r.1);
        let last = rel.last().map_or(0, |r| r.1);
        let mut d = Draft::new(
            format!("Career Retrospective: {artist}"),
            format!("{} releases, start to finish", rel.len()),
            cands,
        );
        d.header = Some(if first == last {
            first.to_string()
        } else {
            format!("{first}–{last}")
        });
        d.topic = Some(artist);
        d.select = Select::AsGiven;
        d.order = Order::Strict;
        d.variety = Variety::About;
        d.max_tracks = Some(60);
        d.max_minutes = Some(c.max_minutes + 15);
        Ok(d)
    }
}

impl CareerRetrospective {
    /// The scheduled pick: artists with enough releases, favouring ones played a lot once and not
    /// lately, not repeated within a month.
    fn pick(&self, ctx: &Context) -> Result<String, Hidden> {
        let c = &ctx.cfg.career;
        let recent = ctx.recent_topics(30);
        let year_ago = ctx.snap.now - 365 * crate::time::DAY;
        let half_year = ctx.snap.now - 182 * crate::time::DAY;
        let artists: HashSet<&str> = ctx
            .snap
            .albums
            .iter()
            .map(|a| a.albumartist.as_str())
            .collect();
        let mut best: Option<(f64, String)> = None;
        for artist in artists {
            if recent.contains(artist) || artist.is_empty() {
                continue;
            }
            if releases(ctx.snap, ctx.idx, ctx.cfg, artist).len() < c.min_releases {
                continue;
            }
            let mut old = 0usize;
            let mut lately = 0usize;
            for a in ctx.snap.albums.iter().filter(|a| a.albumartist == artist) {
                for &t in ctx.idx.by_album.get(&a.id).into_iter().flatten() {
                    for p in ctx.plays(t) {
                        if p.at < year_ago {
                            old += 1;
                        } else if p.at >= half_year {
                            lately += 1;
                        }
                    }
                }
            }
            let score =
                (old as f64).ln_1p() - (lately as f64).ln_1p() * 0.7 + ctx.chance(artist) * 1.5;
            if best
                .as_ref()
                .is_none_or(|b| score > b.0 || (score == b.0 && artist < b.1.as_str()))
            {
                best = Some((score, artist.to_owned()));
            }
        }
        best.map(|b| b.1).ok_or_else(|| {
            Hidden(format!(
                "No artist has {} releases in the library yet.",
                c.min_releases
            ))
        })
    }
}

// ---- Colour Mix -------------------------------------------------------------------------

#[derive(Debug)]
pub struct ColourMix;

impl Generator for ColourMix {
    fn id(&self) -> &'static str {
        "colour-mix"
    }
    fn name(&self) -> &'static str {
        "Colour Mix"
    }
    fn description(&self) -> &'static str {
        "Albums whose covers share a colour."
    }
    fn group(&self) -> Group {
        Group::Theme
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Weekly {
            weekday: 5,
            hour: 4,
        }
    }
    fn params(&self, cfg: &MixConfig) -> Vec<ParamDef> {
        vec![
            ParamDef {
                key: "family".into(),
                label: "Colour".into(),
                kind: ParamKind::Choice {
                    options: Family::ALL
                        .iter()
                        .map(|f| (f.id().to_owned(), f.title().to_owned()))
                        .collect(),
                },
                default: serde_json::Value::Null,
            },
            ParamDef {
                key: "gradient".into(),
                label: "Order by shade instead of flow".into(),
                kind: ParamKind::Bool,
                default: cfg.colour_mix.gradient.into(),
            },
        ]
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let share = ctx.cfg.colour.family_share;
        let qualifies = |t: usize, fam: Family| {
            let f = &ctx.track(t).f;
            f.colour_family.as_deref() == Some(fam.id())
                && f.colour_share.is_some_and(|s| s >= share)
        };
        let albums_of = |fam: Family| {
            (0..ctx.snap.tracks.len())
                .filter(|&t| qualifies(t, fam))
                .filter_map(|t| ctx.track(t).album_id)
                .collect::<HashSet<i64>>()
                .len()
        };
        let family = match ctx.param_str("family").and_then(Family::from_id) {
            Some(f) => f,
            None => {
                // Rotate week by week through the families that have enough covers, skipping
                // ones used in the last month.
                let recent = ctx.recent_topics(28);
                let week = ctx.now.day.div_euclid(7);
                let n = Family::ALL.len() as i64;
                (0..n)
                    .map(|k| Family::ALL[((week + k).rem_euclid(n)) as usize])
                    .find(|f| {
                        !recent.contains(f.id())
                            && albums_of(*f) * ctx.cfg.colour_mix.max_per_album
                                >= ctx.cfg.engine.min_tracks
                    })
                    .ok_or_else(|| Hidden("Not enough covers share a colour yet.".into()))?
            }
        };
        let cands = (0..ctx.snap.tracks.len())
            .filter(|&t| qualifies(t, family))
            .map(|t| Cand {
                track: t,
                score: ctx.play_count(t).min(10) as f64 * 0.1 + ctx.chance(&ctx.track(t).uid),
                reason: format!(
                    "Cover {:.0}% {}",
                    ctx.track(t).f.colour_share.unwrap_or(0.0) * 100.0,
                    family.title().to_lowercase()
                ),
            })
            .collect();
        let title = match family {
            Family::Earth => "Earth Tones".to_owned(),
            Family::Monochrome => "Black and White".to_owned(),
            f => format!("{} Covers", f.title()),
        };
        let mut d = Draft::new(title, "A Colour Mix", cands);
        d.tint = Some(family.css().to_owned());
        d.topic = Some(family.id().to_owned());
        d.order = if ctx.param_bool("gradient", ctx.cfg.colour_mix.gradient) {
            Order::Gradient
        } else {
            Order::Flow
        };
        Ok(d)
    }
}
