//! The energy score, 0 (calm) to 1 (intense): the only place it is computed (docs/AUTO_MIXES.md).
//!
//! ```text
//! tempo_n  = clamp((bpm − 60) / 120, 0, 1)
//! loud_n   = clamp((lufs + 30) / 22, 0, 1)
//! onset_n  = clamp(onset_rate / 6, 0, 1)
//! bright_n = brightness (already 0–1)
//! energy   = 0.30·tempo_n + 0.30·loud_n + 0.25·onset_n + 0.15·bright_n
//! ```
//! Missing inputs drop out and the remaining weights are rescaled. All numbers come from
//! [`EnergyWeights`].

use crate::config::EnergyWeights;

/// What the score is built from; any may be unknown.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EnergyInputs {
    pub bpm: Option<f32>,
    pub lufs: Option<f32>,
    pub onset_rate: Option<f32>,
    pub brightness: Option<f32>,
}

fn unit(v: f32, low: f32, high: f32) -> f32 {
    ((v - low) / (high - low)).clamp(0.0, 1.0)
}

/// The score, or none when nothing is known.
pub fn energy(i: EnergyInputs, w: &EnergyWeights) -> Option<f32> {
    let parts = [
        (i.bpm.map(|b| unit(b, w.bpm_low, w.bpm_high)), w.tempo),
        (i.lufs.map(|l| unit(l, w.lufs_low, w.lufs_high)), w.loudness),
        (i.onset_rate.map(|o| unit(o, 0.0, w.onsets_high)), w.onsets),
        (i.brightness.map(|b| b.clamp(0.0, 1.0)), w.brightness),
    ];
    let (sum, weight) = parts
        .iter()
        .filter_map(|(v, w)| v.map(|v| (v * w, *w)))
        .fold((0.0, 0.0), |(s, t), (v, w)| (s + v, t + w));
    (weight > 0.0).then(|| (sum / weight).clamp(0.0, 1.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calm_and_intense_land_at_the_ends() {
        let w = EnergyWeights::default();
        let calm = energy(
            EnergyInputs {
                bpm: Some(60.0),
                lufs: Some(-30.0),
                onset_rate: Some(0.0),
                brightness: Some(0.0),
            },
            &w,
        );
        let loud = energy(
            EnergyInputs {
                bpm: Some(180.0),
                lufs: Some(-8.0),
                onset_rate: Some(6.0),
                brightness: Some(1.0),
            },
            &w,
        );
        assert_eq!(calm, Some(0.0));
        assert_eq!(loud, Some(1.0));
    }

    #[test]
    fn missing_inputs_drop_out() {
        let w = EnergyWeights::default();
        // Only tempo known: the score is tempo's alone.
        let e = energy(
            EnergyInputs {
                bpm: Some(120.0),
                ..Default::default()
            },
            &w,
        )
        .expect("score");
        assert!((e - 0.5).abs() < 1e-6);
        assert_eq!(energy(EnergyInputs::default(), &w), None);
    }
}
