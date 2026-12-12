//! History mixes (docs/AUTO_MIXES.md §4): each hidden until there's enough listening.

use std::collections::{HashMap, HashSet};

use crate::config::MixConfig;
use crate::engine::{
    Cand, Context, Draft, Generator, Group, Hidden, Order, Schedule, Select, Variety,
};
use crate::time::{DAY, Local, month_name, short_date};

fn need(ctx: &Context, days: i64, what: &str) -> Result<(), Hidden> {
    let have = ctx.snap.history_days();
    if have < days {
        return Err(Hidden(format!(
            "Needs {what} of listening history (there's {} so far).",
            if have < 60 {
                format!("{have} days")
            } else {
                format!("{} months", have / 30)
            }
        )));
    }
    Ok(())
}

fn times(n: usize) -> String {
    if n == 1 {
        "once".into()
    } else {
        format!("{n} times")
    }
}

// ---- On This Day ------------------------------------------------------------------------

#[derive(Debug)]
pub struct OnThisDay;

impl Generator for OnThisDay {
    fn id(&self) -> &'static str {
        "on-this-day"
    }
    fn name(&self) -> &'static str {
        "On This Day"
    }
    fn description(&self) -> &'static str {
        "Songs you played on today's date in earlier years."
    }
    fn group(&self) -> Group {
        Group::History
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Daily { hour: 4 }
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        need(ctx, ctx.cfg.history.need_year_days, "a year")?;
        let today = ctx.now;
        let pick = |widen: i64| -> Vec<(usize, Local)> {
            let mut out: Vec<(usize, Local)> = Vec::new();
            let mut seen = HashSet::new();
            for p in &ctx.snap.plays {
                let l = ctx.local(p);
                if l.year >= today.year || !p.completed {
                    continue;
                }
                // The same month and day in that year, give or take `widen` days.
                let anniversary = crate::time::days_from_civil(l.year, today.month, today.dom);
                if (l.day - anniversary).abs() <= widen && seen.insert(p.track) {
                    out.push((p.track, l));
                }
            }
            out
        };
        let mut found = pick(0);
        let mut widened = false;
        if found.len() < ctx.cfg.engine.min_tracks {
            found = pick(ctx.cfg.history.on_this_day_widen);
            widened = true;
        }
        // Oldest year first, then by time.
        found.sort_by_key(|(_, l)| (l.year, l.day, l.hour, l.minute));
        let cands = found
            .into_iter()
            .map(|(t, l)| Cand {
                track: t,
                score: 0.0,
                reason: format!("Played on {}", short_date(&l)),
            })
            .collect();
        let mut d = Draft::new(
            "On This Day",
            if widened {
                format!(
                    "Around {} {} in earlier years",
                    month_name(today.month),
                    today.dom
                )
            } else {
                format!("{} {} in earlier years", month_name(today.month), today.dom)
            },
            cands,
        );
        d.select = Select::AsGiven;
        d.order = Order::Strict;
        d.variety = Variety::About;
        Ok(d)
    }
}

// ---- This Time Last Year ----------------------------------------------------------------

#[derive(Debug)]
pub struct ThisTimeLastYear;

impl Generator for ThisTimeLastYear {
    fn id(&self) -> &'static str {
        "this-time-last-year"
    }
    fn name(&self) -> &'static str {
        "This Time Last Year"
    }
    fn description(&self) -> &'static str {
        "What you played most in these weeks a year ago, leaving out what you play now."
    }
    fn group(&self) -> Group {
        Group::History
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Weekly {
            weekday: 0,
            hour: 4,
        }
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let h = &ctx.cfg.history;
        need(ctx, h.need_year_days, "a year")?;
        let centre = ctx.snap.now - 365 * DAY;
        let (from, to) = (
            centre - h.last_year_window * DAY,
            centre + h.last_year_window * DAY,
        );
        let recent_since = ctx.snap.now - 30 * DAY;
        let mut counts: HashMap<usize, usize> = HashMap::new();
        for p in &ctx.snap.plays {
            if p.completed && (from..=to).contains(&p.at) {
                *counts.entry(p.track).or_default() += 1;
            }
        }
        let month = month_name(Local::at(centre, ctx.snap.utc_offset_min).month);
        let cands = counts
            .into_iter()
            .filter(|&(t, n)| n >= 2 && ctx.plays_since(t, recent_since) < h.last_year_recent_plays)
            .map(|(t, n)| Cand {
                track: t,
                score: n as f64,
                reason: format!("Played {} around this time last {month}", times(n)),
            })
            .collect();
        Ok(Draft::new(
            "This Time Last Year",
            format!("Your {month} a year ago, brought back"),
            cands,
        ))
    }
}

// ---- Rising / Fading --------------------------------------------------------------------

#[derive(Debug)]
pub struct Rising;

impl Generator for Rising {
    fn id(&self) -> &'static str {
        "rising"
    }
    fn name(&self) -> &'static str {
        "Rising"
    }
    fn description(&self) -> &'static str {
        "Songs you've been playing far more lately."
    }
    fn group(&self) -> Group {
        Group::History
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Weekly {
            weekday: 0,
            hour: 4,
        }
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let h = &ctx.cfg.history;
        need(ctx, h.need_rising_days, "four months")?;
        let now = ctx.snap.now;
        let recent_from = now - h.rising_recent_days * DAY;
        let before_from = recent_from - h.rising_before_days * DAY;
        let cands = (0..ctx.snap.tracks.len())
            .filter_map(|t| {
                let recent = ctx
                    .plays(t)
                    .filter(|p| p.completed && p.at >= recent_from)
                    .count();
                if recent < h.rising_min_plays {
                    return None;
                }
                let before = ctx
                    .plays(t)
                    .filter(|p| p.completed && (before_from..recent_from).contains(&p.at))
                    .count();
                let rate_recent = recent as f32 / h.rising_recent_days as f32;
                let rate_before = before as f32 / h.rising_before_days as f32;
                (rate_recent >= h.rising_ratio * rate_before.max(1.0 / h.rising_before_days as f32))
                    .then(|| Cand {
                        track: t,
                        score: f64::from(rate_recent / rate_before.max(0.01)),
                        reason: format!(
                            "{} in the last month, {} in the three before",
                            times(recent),
                            times(before)
                        ),
                    })
            })
            .collect();
        Ok(Draft::new(
            "Rising",
            "What you've been playing lately",
            cands,
        ))
    }
}

#[derive(Debug)]
pub struct Fading;

impl Generator for Fading {
    fn id(&self) -> &'static str {
        "fading"
    }
    fn name(&self) -> &'static str {
        "Fading"
    }
    fn description(&self) -> &'static str {
        "Old favourites you've stopped playing."
    }
    fn group(&self) -> Group {
        Group::History
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Weekly {
            weekday: 0,
            hour: 4,
        }
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let h = &ctx.cfg.history;
        need(ctx, h.need_rising_days, "four months")?;
        let now = ctx.snap.now;
        let since = now - 730 * DAY;
        let quiet = now - h.fading_quiet_days * DAY;
        let mut counts: Vec<(usize, usize)> = (0..ctx.snap.tracks.len())
            .map(|t| {
                (
                    t,
                    ctx.plays(t)
                        .filter(|p| p.completed && p.at >= since)
                        .count(),
                )
            })
            .filter(|&(_, n)| n > 0)
            .collect();
        counts.sort_by_key(|c| std::cmp::Reverse(c.1));
        let top = ((counts.len() as f32 * h.fading_top).ceil() as usize).max(1);
        let cands = counts
            .into_iter()
            .take(top)
            .filter(|&(t, _)| ctx.plays_since(t, quiet) <= h.fading_max_quiet_plays)
            .map(|(t, n)| {
                let last = ctx
                    .plays(t)
                    .filter(|p| p.completed)
                    .map(|p| p.at)
                    .max()
                    .unwrap_or(0);
                let l = Local::at(last, ctx.snap.utc_offset_min);
                Cand {
                    track: t,
                    score: n as f64,
                    reason: format!(
                        "Played {} in two years; last in {} {}",
                        times(n),
                        month_name(l.month),
                        l.year
                    ),
                }
            })
            .collect();
        Ok(Draft::new(
            "Fading",
            "Favourites you haven't played in a while",
            cands,
        ))
    }
}

// ---- Comfort Rotation -------------------------------------------------------------------

#[derive(Debug)]
pub struct ComfortRotation;

impl Generator for ComfortRotation {
    fn id(&self) -> &'static str {
        "comfort-rotation"
    }
    fn name(&self) -> &'static str {
        "Comfort Rotation"
    }
    fn description(&self) -> &'static str {
        "Songs you come back to month after month."
    }
    fn group(&self) -> Group {
        Group::History
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Monthly
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let h = &ctx.cfg.history;
        need(ctx, h.need_comfort_days, "two years")?;
        let since = ctx.snap.now - h.comfort_months * 30 * DAY;
        let months_total = h.comfort_months.max(1) as f64;
        let mut ranked: Vec<(usize, usize)> = (0..ctx.snap.tracks.len())
            .map(|t| {
                let months: HashSet<(i64, i64)> = ctx
                    .plays(t)
                    .filter(|p| p.completed && p.at >= since)
                    .map(|p| {
                        let l = ctx.local(p);
                        (l.year, l.month)
                    })
                    .collect();
                (t, months.len())
            })
            .filter(|&(_, m)| m >= 6)
            .collect();
        ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
        // Slow change: the previous edition's tracks keep their places, and only a handful of new
        // ones come in.
        let prev: Vec<String> = ctx
            .snap
            .past
            .get(ctx.mix_id)
            .and_then(|p| p.iter().find(|e| e.period != ctx.period))
            .map(|e| e.track_uids.clone())
            .unwrap_or_default();
        let keep: HashSet<&str> = prev.iter().map(String::as_str).collect();
        let mut fresh = 0;
        let cands: Vec<Cand> = ranked
            .into_iter()
            .filter(|&(t, _)| {
                if keep.is_empty() || keep.contains(ctx.track(t).uid.as_str()) {
                    return true;
                }
                fresh += 1;
                fresh <= h.comfort_swap
            })
            .map(|(t, m)| Cand {
                track: t,
                score: m as f64
                    + if keep.contains(ctx.track(t).uid.as_str()) {
                        100.0
                    } else {
                        0.0
                    },
                reason: format!("Played in {m} of the last {} months", months_total as i64),
            })
            .collect();
        let mut d = Draft::new("Comfort Rotation", "Your steady favourites", cands);
        // The previous edition's tracks are the point here, not something to avoid.
        d.select = Select::Best;
        Ok(d)
    }
}

// ---- Unfinished Business ----------------------------------------------------------------

#[derive(Debug)]
pub struct UnfinishedBusiness;

impl Generator for UnfinishedBusiness {
    fn id(&self) -> &'static str {
        "unfinished-business"
    }
    fn name(&self) -> &'static str {
        "Unfinished Business"
    }
    fn description(&self) -> &'static str {
        "Albums you started and never finished, picked up where you stopped."
    }
    fn group(&self) -> Group {
        Group::History
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Weekly {
            weekday: 0,
            hour: 4,
        }
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let h = &ctx.cfg.history;
        // Per album: the furthest track position reached when played from the album itself, and
        // whether any later track was ever played at all.
        let mut albums: Vec<(i64, usize, i64)> = Vec::new();
        for (&album, list) in &ctx.idx.by_album {
            if list.len() <= h.unfinished_max_started {
                continue;
            }
            let pos_played: Vec<bool> = list
                .iter()
                .map(|&t| ctx.plays(t).any(|p| p.source.as_deref() == Some("album")))
                .collect();
            let any_played: Vec<bool> = list
                .iter()
                .map(|&t| ctx.plays(t).next().is_some())
                .collect();
            let started = pos_played.iter().take_while(|&&p| p).count();
            if started == 0 || started > h.unfinished_max_started {
                continue;
            }
            if any_played[started..].iter().any(|&p| p) {
                continue;
            }
            let last = list[..started]
                .iter()
                .flat_map(|&t| ctx.plays(t).map(|p| p.at))
                .max()
                .unwrap_or(0);
            albums.push((album, started, last));
        }
        // Most recently started first; a few albums per edition.
        albums.sort_by(|a, b| b.2.cmp(&a.2).then(a.0.cmp(&b.0)));
        let mut cands = Vec::new();
        for (taken, (album, started, last)) in albums.into_iter().enumerate() {
            if taken >= h.unfinished_albums && cands.len() >= ctx.cfg.engine.min_tracks {
                break;
            }
            let when = Local::at(last, ctx.snap.utc_offset_min);
            for &t in ctx.idx.by_album[&album][started..]
                .iter()
                .filter(|&&t| ctx.usable[t])
            {
                cands.push(Cand {
                    track: t,
                    score: 0.0,
                    reason: format!(
                        "You played the first {} in {} {}",
                        if started == 1 {
                            "track".to_owned()
                        } else {
                            format!("{started} tracks")
                        },
                        month_name(when.month),
                        when.year
                    ),
                });
            }
        }
        let mut d = Draft::new(
            "Unfinished Business",
            "Albums picked up where you stopped",
            cands,
        );
        d.select = Select::AsGiven;
        d.order = Order::Strict;
        d.variety = Variety::About;
        d.max_tracks = Some(80);
        d.max_minutes = Some(240);
        Ok(d)
    }
}

// ---- The Backlog ------------------------------------------------------------------------

#[derive(Debug)]
pub struct Backlog;

impl Generator for Backlog {
    fn id(&self) -> &'static str {
        "backlog"
    }
    fn name(&self) -> &'static str {
        "The Backlog"
    }
    fn description(&self) -> &'static str {
        "Albums you added and never played, oldest first."
    }
    fn group(&self) -> Group {
        Group::History
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Weekly {
            weekday: 0,
            hour: 4,
        }
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let mut albums: Vec<(i64, i64)> = ctx
            .idx
            .by_album
            .iter()
            .filter(|(_, list)| list.iter().all(|&t| ctx.plays(t).next().is_none()))
            .map(|(&a, list)| {
                (
                    a,
                    list.iter()
                        .map(|&t| ctx.track(t).added_at)
                        .min()
                        .unwrap_or(0),
                )
            })
            .collect();
        // Oldest additions first: each edition continues past what's been played since (played
        // albums drop out above).
        albums.sort_by_key(|&(a, added)| (added, a));
        let mut cands = Vec::new();
        // A few albums, more when they're short, to reach a full mix.
        for (taken, (album, added)) in albums.into_iter().enumerate() {
            if taken >= ctx.cfg.history.backlog_albums && cands.len() >= ctx.cfg.engine.min_tracks {
                break;
            }
            let l = Local::at(added, ctx.snap.utc_offset_min);
            for &t in ctx.idx.by_album[&album].iter().filter(|&&t| ctx.usable[t]) {
                cands.push(Cand {
                    track: t,
                    score: 0.0,
                    reason: format!("Added {} {}, never played", month_name(l.month), l.year),
                });
            }
        }
        let mut d = Draft::new("The Backlog", "Albums you haven't got to yet", cands);
        d.select = Select::AsGiven;
        d.order = Order::Strict;
        d.variety = Variety::About;
        d.max_tracks = Some(80);
        d.max_minutes = Some(240);
        Ok(d)
    }
}
