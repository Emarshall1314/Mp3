//! Tempo and energy mixes (docs/AUTO_MIXES.md §4). Tracks whose tempo or key estimates have low
//! confidence are left out.

use crate::config::MixConfig;
use crate::engine::{
    Cand, Context, Draft, Generator, Group, Hidden, Order, ParamDef, ParamKind, Schedule,
};
use crate::time::{Local, in_window};

// ---- Steady Tempo -----------------------------------------------------------------------

#[derive(Debug)]
pub struct SteadyTempo;

/// The BPM range, energy cap and half/double-time default of a preset.
fn preset(name: &str, cfg: &MixConfig) -> Option<((f32, f32), Option<f32>, bool)> {
    let c = &cfg.steady_tempo;
    match name {
        "focus" => Some((c.focus, Some(c.focus_max_energy), false)),
        "walk" => Some((c.walk, None, false)),
        "run" => Some((c.run, None, true)),
        _ => None,
    }
}

impl Generator for SteadyTempo {
    fn id(&self) -> &'static str {
        "steady-tempo"
    }
    fn name(&self) -> &'static str {
        "Steady Tempo"
    }
    fn description(&self) -> &'static str {
        "Every track within a few BPM of a target: for focus, walking or running."
    }
    fn group(&self) -> Group {
        Group::TempoEnergy
    }
    fn schedule(&self, _: &MixConfig) -> Schedule {
        Schedule::OnDemand
    }
    fn params(&self, cfg: &MixConfig) -> Vec<ParamDef> {
        let c = &cfg.steady_tempo;
        vec![
            ParamDef {
                key: "preset".into(),
                label: "Preset".into(),
                kind: ParamKind::Choice {
                    options: vec![
                        (
                            "focus".into(),
                            format!("Focus ({:.0}–{:.0} BPM)", c.focus.0, c.focus.1),
                        ),
                        (
                            "walk".into(),
                            format!("Walk ({:.0}–{:.0} BPM)", c.walk.0, c.walk.1),
                        ),
                        (
                            "run".into(),
                            format!("Run ({:.0}–{:.0} BPM)", c.run.0, c.run.1),
                        ),
                        ("custom".into(), "Custom".into()),
                    ],
                },
                default: "walk".into(),
            },
            ParamDef {
                key: "target".into(),
                label: "Target BPM (custom)".into(),
                kind: ParamKind::Number {
                    min: 50.0,
                    max: 220.0,
                    step: 1.0,
                },
                default: 120.into(),
            },
            ParamDef {
                key: "tolerance".into(),
                label: "Within ± BPM (custom)".into(),
                kind: ParamKind::Number {
                    min: 1.0,
                    max: 10.0,
                    step: 1.0,
                },
                default: f64::from(c.tolerance).into(),
            },
            ParamDef {
                key: "halfDouble".into(),
                label: "Count half and double time".into(),
                kind: ParamKind::Bool,
                default: serde_json::Value::Null,
            },
            ParamDef {
                key: "minutes".into(),
                label: "Length (minutes)".into(),
                kind: ParamKind::Number {
                    min: 10.0,
                    max: 180.0,
                    step: 5.0,
                },
                default: c.minutes.into(),
            },
        ]
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let c = &ctx.cfg.steady_tempo;
        let name = ctx.param_str("preset").unwrap_or("walk");
        let ((lo, hi), max_energy, half_default) = match preset(name, ctx.cfg) {
            Some(p) => p,
            None => {
                let target = ctx.param_f64("target", 120.0) as f32;
                let tol = ctx.param_f64("tolerance", f64::from(c.tolerance)) as f32;
                ((target - tol, target + tol), None, false)
            }
        };
        let half_double = ctx.param_bool("halfDouble", half_default);
        let minutes = ctx.param_f64("minutes", f64::from(c.minutes)) as u32;
        let min_conf = ctx.cfg.analysis.min_bpm_conf;
        let centre = (lo + hi) / 2.0;
        let cands = (0..ctx.snap.tracks.len())
            .filter_map(|t| {
                let f = &ctx.track(t).f;
                let bpm = f.bpm.filter(|_| f.bpm_conf >= min_conf)?;
                // Drifting tempos (many classical and live recordings) are out.
                if f.tempo_steady == Some(false) {
                    return None;
                }
                if max_energy.is_some_and(|m| f.energy.is_none_or(|e| e > m)) {
                    return None;
                }
                let (felt, how) = if (lo..=hi).contains(&bpm) {
                    (bpm, "")
                } else if half_double && (lo..=hi).contains(&(bpm * 2.0)) {
                    (bpm * 2.0, ", counted at double time")
                } else if half_double && (lo..=hi).contains(&(bpm / 2.0)) {
                    (bpm / 2.0, ", counted at half time")
                } else {
                    return None;
                };
                Some(Cand {
                    track: t,
                    // Closer to the middle of the range first, then by chance.
                    score: 1.0 - f64::from((felt - centre).abs() / (hi - lo).max(1.0))
                        + ctx.chance(&ctx.track(t).uid) * 0.2,
                    reason: format!("{:.0} BPM{how}", bpm),
                })
            })
            .collect();
        let label = match name {
            "focus" => "Focus",
            "walk" => "Walk",
            "run" => "Run",
            _ => "Steady Tempo",
        };
        let mut d = Draft::new(
            format!("{label} · {lo:.0}–{hi:.0} BPM"),
            format!("{minutes} minutes at a steady tempo"),
            cands,
        );
        d.order = Order::Flow;
        d.max_minutes = Some(minutes);
        d.max_tracks = Some(200);
        d.topic = Some(format!("{lo:.0}-{hi:.0}"));
        Ok(d)
    }
}

// ---- Wind Down --------------------------------------------------------------------------

#[derive(Debug)]
pub struct WindDown;

impl Generator for WindDown {
    fn id(&self) -> &'static str {
        "wind-down"
    }
    fn name(&self) -> &'static str {
        "Wind Down"
    }
    fn description(&self) -> &'static str {
        "For bedtime: familiar songs, tempo and energy easing down, nothing jarring."
    }
    fn group(&self) -> Group {
        Group::TempoEnergy
    }
    fn schedule(&self, cfg: &MixConfig) -> Schedule {
        Schedule::Daily {
            hour: cfg.wind_down.refresh_hour,
        }
    }
    fn on_home(&self, now: &Local, cfg: &MixConfig) -> bool {
        in_window(
            now.hour,
            (cfg.wind_down.show_from, cfg.wind_down.show_until),
        )
    }
    fn params(&self, cfg: &MixConfig) -> Vec<ParamDef> {
        vec![ParamDef {
            key: "minutes".into(),
            label: "Length (minutes)".into(),
            kind: ParamKind::Number {
                min: 15.0,
                max: 120.0,
                step: 5.0,
            },
            default: cfg.wind_down.minutes.into(),
        }]
    }
    fn generate(&self, ctx: &Context) -> Result<Draft, Hidden> {
        let c = &ctx.cfg.wind_down;
        let a = &ctx.cfg.analysis;
        let minutes = ctx.param_f64("minutes", f64::from(c.minutes)) as u32;
        let usable: Vec<usize> = (0..ctx.snap.tracks.len())
            .filter(|&t| {
                let f = &ctx.track(t).f;
                f.bpm_conf >= a.min_bpm_conf
                    && f.key_conf >= a.min_key_conf
                    && f.energy.is_some_and(|e| e <= c.start_energy + 0.05)
                    // No jolts: a wide loudness range means sudden loud passages.
                    && f.lra.is_some_and(|l| l <= c.max_lra)
            })
            .collect();
        let familiar = |t: usize| ctx.track(t).favourite || ctx.play_count(t) > 0;
        let quota = ctx.cfg.engine.max_tracks;
        let unfamiliar_quota = (quota as f32 * (1.0 - c.familiar_share)).floor() as usize;
        let mut unfamiliar_rank = 0usize;
        let mut ranked: Vec<(usize, f64)> = usable
            .iter()
            .map(|&t| (t, ctx.chance(&ctx.track(t).uid)))
            .collect();
        ranked.sort_by(|a, b| a.1.total_cmp(&b.1));
        let cands = ranked
            .into_iter()
            .filter_map(|(t, r)| {
                let fam = familiar(t);
                if !fam {
                    unfamiliar_rank += 1;
                    if unfamiliar_rank > unfamiliar_quota {
                        return None;
                    }
                }
                let f = &ctx.track(t).f;
                Some(Cand {
                    track: t,
                    score: if fam { 2.0 } else { 1.5 } + r * 0.1,
                    reason: format!(
                        "{}{:.0} BPM, energy {:.0}%",
                        if fam { "" } else { "New to you, gentle: " },
                        f.bpm.unwrap_or(0.0),
                        f.energy.unwrap_or(0.0) * 100.0
                    ),
                })
            })
            .collect();
        let mut d = Draft::new(
            "Wind Down",
            format!("{minutes} minutes, easing down"),
            cands,
        );
        d.order = Order::EnergyCurve {
            from: c.start_energy,
            to: c.end_energy,
        };
        d.max_minutes = Some(minutes);
        Ok(d)
    }
}
