//! Mornings and Late Night (docs/AUTO_MIXES.md §4): learned from what's actually played in each
//! window, in each listen's local time. Tracks are scored by how much more often they're played in
//! the window than overall (lift), not by raw counts, so all-day favourites don't take over.

use std::collections::HashMap;

use crate::config::MixConfig;
use crate::engine::{Cand, Context, Draft, Generator, Group, Hidden, Schedule};
use crate::order::tempo_distance;
use crate::time::{Local, in_window};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Window {
    Mornings,
    LateNight,
}

#[derive(Debug)]
pub struct Daypart(pub Window);

impl Daypart {
    fn hours(&self, cfg: &MixConfig) -> (u32, u32) {
        match self.0 {
            Window::Mornings => cfg.daypart.mornings,
            Window::LateNight => cfg.daypart.late_night,
        }
    }

    /// "in the morning", "late at night": for reasons.
    fn phrase(&self) -> &'static str {
        match self.0 {
            Window::Mornings => "in the morning",
            Window::LateNight => "late at night",
        }
    }

    fn word(&self) -> &'static str {
        match self.0 {
            Window::Mornings => "mornings",
            Window::LateNight => "late at night",
        }
    }
}

impl Generator for Daypart {
    fn id(&self) -> &'static str {
        match self.0 {
            Window::Mornings => "mornings",
            Window::LateNight => "late-night",
        }
    }
    fn name(&self) -> &'static str {
        match self.0 {
            Window::Mornings => "Mornings",
            Window::LateNight => "Late Night",
        }
    }
    fn description(&self) -> &'static str {
        match self.0 {
            Window::Mornings => "What you actually play in the morning, and songs that fit it.",
            Window::LateNight => "What you actually play late at night, and songs that fit it.",
        }
    }
    fn group(&self) -> Group {
        Group::TimeOfDay
    }
    fn schedule(&self, cfg: &MixConfig) -> Schedule {
        let (start, end) = self.hours(cfg);
        Schedule::Window {
            start,
            end,
            lead_min: cfg.daypart.lead_min,
        }
    }
    fn on_home(&self, now: &Local, cfg: &MixConfig) -> bool {
        in_window(now.hour, self.hours(cfg))
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let cfg = &ctx.cfg.daypart;
        let hours = self.hours(ctx.cfg);
        // The window this edition is for: weekend or weekday (by its period's date).
        let weekend = ctx
            .period
            .get(0..10)
            .and_then(|d| {
                let y = d[0..4].parse().ok()?;
                let m = d[5..7].parse().ok()?;
                let dd = d[8..10].parse().ok()?;
                Some(
                    Local::at(crate::time::days_from_civil(y, m, dd) * crate::time::DAY, 0)
                        .weekend(),
                )
            })
            .unwrap_or(ctx.now.weekend());
        let plays: Vec<(usize, Local)> = ctx
            .snap
            .plays
            .iter()
            .filter(|p| p.completed)
            .map(|p| (p.track, ctx.local(p)))
            .collect();
        let in_win = |l: &Local| in_window(l.hour, hours);
        let wk = plays
            .iter()
            .filter(|(_, l)| in_win(l) && l.weekend())
            .count();
        let wd = plays
            .iter()
            .filter(|(_, l)| in_win(l) && !l.weekend())
            .count();
        // Separate weekday and weekend profiles once each has enough.
        let split = wk >= cfg.split_plays && wd >= cfg.split_plays;
        let counts = |l: &Local| !split || l.weekend() == weekend;
        let mut inside: HashMap<usize, usize> = HashMap::new();
        let mut total: HashMap<usize, usize> = HashMap::new();
        let mut win_total = 0usize;
        let mut all_total = 0usize;
        for (t, l) in &plays {
            if !counts(l) {
                continue;
            }
            all_total += 1;
            *total.entry(*t).or_default() += 1;
            if in_win(l) {
                win_total += 1;
                *inside.entry(*t).or_default() += 1;
            }
        }
        let name = self.name();
        let quota = ctx.cfg.engine.max_tracks;
        let learned_quota = (quota as f32 * cfg.learned_share).round() as usize;
        if win_total < cfg.cold_start_plays {
            return Ok(self.cold_start(ctx, win_total));
        }
        let base = win_total as f64 / all_total.max(1) as f64;
        let mut learned: Vec<(usize, f64, usize, usize)> = inside
            .iter()
            .filter(|&(_, &n)| n >= cfg.min_window_plays as usize)
            .map(|(&t, &n)| {
                let all = total.get(&t).copied().unwrap_or(n);
                let lift = (n as f64 / all as f64) / base.max(1e-9);
                (t, lift, n, all)
            })
            .filter(|&(_, lift, _, _)| lift > 1.2)
            .collect();
        learned.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
        // The window's profile, from the learned tracks.
        let top: Vec<usize> = learned
            .iter()
            .take(learned_quota * 2)
            .map(|l| l.0)
            .collect();
        let mean = |f: &dyn Fn(usize) -> Option<f32>| {
            let v: Vec<f32> = top.iter().filter_map(|&t| f(t)).collect();
            (!v.is_empty()).then(|| v.iter().sum::<f32>() / v.len() as f32)
        };
        let bpm = mean(&|t| {
            ctx.track(t)
                .f
                .bpm
                .filter(|_| ctx.track(t).f.bpm_conf >= ctx.cfg.analysis.min_bpm_conf)
        });
        let energy = mean(&|t| ctx.track(t).f.energy);
        let mut genres: HashMap<&str, usize> = HashMap::new();
        for &t in &top {
            *genres.entry(ctx.track(t).genre.as_str()).or_default() += 1;
        }
        let mut genre_list: Vec<(&str, usize)> = genres.into_iter().collect();
        genre_list.sort_by_key(|g| std::cmp::Reverse(g.1));
        let fit_genres: Vec<&str> = genre_list.iter().take(3).map(|g| g.0).collect();
        let learned_set: std::collections::HashSet<usize> = learned.iter().map(|l| l.0).collect();
        let median_plays = {
            let mut v: Vec<usize> = learned.iter().map(|l| l.3).collect();
            v.sort_unstable();
            v.get(v.len() / 2).copied().unwrap_or(0)
        };
        let mut cands: Vec<Cand> = learned
            .iter()
            .enumerate()
            .map(|(rank, &(t, lift, n, all))| Cand {
                track: t,
                score: if rank < learned_quota * 2 {
                    3.0 - rank as f64 * 0.01
                } else {
                    1.0
                } + lift * 1e-3,
                reason: format!(
                    "You play this mostly {} ({n} of {all} plays)",
                    self.phrase()
                ),
            })
            .collect();
        // Similar tracks: the window's tempo, energy and genres, played less.
        let mut similar: Vec<(usize, f64)> = (0..ctx.snap.tracks.len())
            .filter(|t| !learned_set.contains(t))
            .filter_map(|t| {
                let tr = ctx.track(t);
                if !fit_genres.contains(&tr.genre.as_str()) {
                    return None;
                }
                if total.get(&t).copied().unwrap_or(0) > median_plays {
                    return None;
                }
                let tempo_fit = match (bpm, tr.f.bpm) {
                    (Some(m), Some(b)) if tr.f.bpm_conf >= ctx.cfg.analysis.min_bpm_conf => {
                        tempo_distance(m, b) < 0.18
                    }
                    _ => false,
                };
                let energy_fit = match (energy, tr.f.energy) {
                    (Some(m), Some(e)) => (m - e).abs() < 0.15,
                    _ => false,
                };
                (tempo_fit && energy_fit).then(|| (t, ctx.chance(&tr.uid)))
            })
            .collect();
        similar.sort_by(|a, b| a.1.total_cmp(&b.1));
        let similar_quota = quota - learned_quota;
        for (rank, (t, _)) in similar.into_iter().enumerate() {
            let tr = ctx.track(t);
            cands.push(Cand {
                track: t,
                score: if rank < similar_quota {
                    2.9 - rank as f64 * 0.01
                } else {
                    0.5
                },
                reason: format!(
                    "Fits your {}: {} BPM, {}",
                    self.word().trim_start_matches("late at "),
                    tr.f.bpm.map_or(0, |b| b.round() as i64),
                    tr.genre
                ),
            });
        }
        let mut d = Draft::new(
            name,
            if split {
                format!(
                    "Your {} {}",
                    if weekend { "weekend" } else { "weekday" },
                    self.word()
                )
            } else {
                format!("What you play {}", self.word())
            },
            cands,
        );
        d.topic = Some(
            if split {
                if weekend { "weekend" } else { "weekday" }
            } else {
                "all"
            }
            .into(),
        );
        Ok(d)
    }
}

impl Daypart {
    /// Too little history in the window: simple rules (brighter, mid-tempo mornings; slower,
    /// calmer late nights), labelled "Still learning".
    fn cold_start(&self, ctx: &Context, have: usize) -> Draft {
        let fits = |t: usize| {
            let f = &ctx.track(t).f;
            let tempo_ok = f.bpm_conf >= ctx.cfg.analysis.min_bpm_conf;
            match self.0 {
                Window::Mornings => {
                    f.brightness.is_some_and(|b| b >= 0.5)
                        && tempo_ok
                        && f.bpm.is_some_and(|b| (90.0..=130.0).contains(&b))
                }
                Window::LateNight => {
                    f.energy.is_some_and(|e| e <= 0.45)
                        && tempo_ok
                        && f.bpm.is_some_and(|b| b <= 110.0)
                }
            }
        };
        let cands = (0..ctx.snap.tracks.len())
            .filter(|&t| fits(t))
            .map(|t| {
                let played = ctx.play_count(t);
                Cand {
                    track: t,
                    // Familiar songs a little ahead, the rest by chance.
                    score: (played.min(5) as f64) * 0.1 + ctx.chance(&ctx.track(t).uid),
                    reason: match self.0 {
                        Window::Mornings => "Bright and mid-tempo, for the morning".into(),
                        Window::LateNight => "Slow and calm, for late at night".into(),
                    },
                }
            })
            .collect();
        let mut d = Draft::new(
            self.name(),
            format!(
                "Still learning: {} of {} listens {} so far",
                have,
                ctx.cfg.daypart.cold_start_plays,
                self.word()
            ),
            cands,
        );
        d.still_learning = true;
        d
    }
}
