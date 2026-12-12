//! The Rediscover mixes that came before the engine (D59), now generators: Forgotten Favourites
//! and Deep Cuts. (Rediscover's On This Day and time-of-day mixes are replaced by On This Day,
//! Mornings and Late Night; Album of the Day and Still Unplayed stay album shelves on Home.)

use std::collections::HashMap;

use crate::config::MixConfig;
use crate::engine::{Cand, Context, Draft, Generator, Group, Hidden, Schedule};
use crate::time::{DAY, Local, month_name};

#[derive(Debug)]
pub struct ForgottenFavourites;

impl Generator for ForgottenFavourites {
    fn id(&self) -> &'static str {
        "forgotten-favourites"
    }
    fn name(&self) -> &'static str {
        "Forgotten Favourites"
    }
    fn description(&self) -> &'static str {
        "Favourites and much-played songs you haven't heard for weeks."
    }
    fn group(&self) -> Group {
        Group::Rediscover
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Daily { hour: 4 }
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let quiet = ctx.snap.now - 42 * DAY;
        let cands = (0..ctx.snap.tracks.len())
            .filter_map(|t| {
                let plays = ctx.play_count(t);
                let fav = ctx.track(t).favourite;
                if !fav && plays < 5 {
                    return None;
                }
                let last = ctx.plays(t).filter(|p| p.completed).map(|p| p.at).max();
                if last.is_some_and(|l| l >= quiet) {
                    return None;
                }
                let reason = match last {
                    Some(l) => {
                        let d = Local::at(l, ctx.snap.utc_offset_min);
                        format!(
                            "{} last played in {} {}",
                            if fav { "A favourite," } else { "Much played," },
                            month_name(d.month),
                            d.year
                        )
                    }
                    None => "A favourite you haven't played here".into(),
                };
                Some(Cand {
                    track: t,
                    score: plays.min(30) as f64 * 0.05
                        + if fav { 1.0 } else { 0.0 }
                        + ctx.chance(&ctx.track(t).uid),
                    reason,
                })
            })
            .collect();
        Ok(Draft::new(
            "Forgotten Favourites",
            "Songs you loved, not heard lately",
            cands,
        ))
    }
}

#[derive(Debug)]
pub struct DeepCuts;

impl Generator for DeepCuts {
    fn id(&self) -> &'static str {
        "deep-cuts"
    }
    fn name(&self) -> &'static str {
        "Deep Cuts"
    }
    fn description(&self) -> &'static str {
        "Never-played songs from albums you do play."
    }
    fn group(&self) -> Group {
        Group::Rediscover
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::Daily { hour: 4 }
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let mut album_plays: HashMap<i64, usize> = HashMap::new();
        for p in &ctx.snap.plays {
            if let Some(a) = ctx.track(p.track).album_id {
                *album_plays.entry(a).or_default() += 1;
            }
        }
        let cands = (0..ctx.snap.tracks.len())
            .filter_map(|t| {
                let tr = ctx.track(t);
                let album = tr.album_id?;
                let n = album_plays.get(&album).copied().unwrap_or(0);
                (n >= 3 && ctx.plays(t).next().is_none()).then(|| Cand {
                    track: t,
                    score: (n as f64).ln_1p() + ctx.chance(&tr.uid) * 2.0,
                    reason: format!("Never played, from {} ({n} plays of its songs)", tr.album),
                })
            })
            .collect();
        Ok(Draft::new(
            "Deep Cuts",
            "From albums you play, songs you haven't",
            cands,
        ))
    }
}
