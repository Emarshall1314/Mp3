//! Local audio analysis for tracks without BPM and key tags (docs/AUTO_MIXES.md §2): tempo with a
//! confidence and whether it stays steady, key with a confidence, onset density and brightness.
//! Input is mono samples at a low rate (the caller decodes and decimates); nothing leaves the
//! device. Written on `realfft` (MIT/Apache); no GPL or AGPL analysis library is used.

use realfft::RealFftPlanner;

use crate::config::AnalysisConfig;
use crate::keys::Key;

/// Onset frames: short for timing.
const FRAME: usize = 1024;
const HOP: usize = 128;
/// Chroma frames: long for pitch resolution.
const CHROMA_FRAME: usize = 4096;
const CHROMA_HOP: usize = 2048;

#[derive(Debug, Clone, PartialEq)]
pub struct Analysis {
    pub bpm: Option<f32>,
    pub bpm_conf: f32,
    pub tempo_steady: bool,
    pub key: Option<Key>,
    pub key_conf: f32,
    /// Onsets per second.
    pub onset_rate: f32,
    /// Spectral centroid, 0–1 over 0–4 kHz.
    pub brightness: f32,
}

fn hann(n: usize) -> Vec<f32> {
    (0..n)
        .map(|i| 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / n as f32).cos())
        .collect()
}

/// Magnitude spectra of `samples` in frames of `frame`, every `hop`.
fn spectra(samples: &[f32], frame: usize, hop: usize) -> Vec<Vec<f32>> {
    if samples.len() < frame {
        return Vec::new();
    }
    let mut planner = RealFftPlanner::<f32>::new();
    let fft = planner.plan_fft_forward(frame);
    let window = hann(frame);
    let mut input = fft.make_input_vec();
    let mut output = fft.make_output_vec();
    let mut out = Vec::with_capacity((samples.len() - frame) / hop + 1);
    let mut start = 0;
    while start + frame <= samples.len() {
        for (i, x) in input.iter_mut().enumerate() {
            *x = samples[start + i] * window[i];
        }
        if fft.process(&mut input, &mut output).is_ok() {
            out.push(output.iter().map(|c| c.norm()).collect());
        }
        start += hop;
    }
    out
}

/// Analyses mono `samples` at `rate` Hz.
pub fn analyse(samples: &[f32], rate: u32, cfg: &AnalysisConfig) -> Analysis {
    let rate_f = rate as f32;
    let frames = spectra(samples, FRAME, HOP);
    // Onset strength: spectral flux of log magnitudes, then the slow trend removed.
    let mut flux = Vec::with_capacity(frames.len());
    let mut centroid_sum = 0.0f64;
    let mut centroid_weight = 0.0f64;
    let bin_hz = rate_f / FRAME as f32;
    let mut prev: Option<Vec<f32>> = None;
    for mags in &frames {
        let logs: Vec<f32> = mags.iter().map(|m| (1.0 + 100.0 * m).ln()).collect();
        let f = match &prev {
            Some(p) => logs
                .iter()
                .zip(p)
                .map(|(a, b)| (a - b).max(0.0))
                .sum::<f32>(),
            None => 0.0,
        };
        flux.push(f);
        let energy: f32 = mags.iter().map(|m| m * m).sum();
        let total: f32 = mags.iter().sum();
        if total > 0.0 {
            let c: f32 = mags
                .iter()
                .enumerate()
                .map(|(k, m)| k as f32 * bin_hz * m)
                .sum::<f32>()
                / total;
            centroid_sum += f64::from(c) * f64::from(energy);
            centroid_weight += f64::from(energy);
        }
        prev = Some(logs);
    }
    let env_rate = rate_f / HOP as f32;
    let envelope = detrend(&flux, (env_rate * 0.5) as usize);
    let (bpm, bpm_conf) = tempo(&envelope, env_rate, cfg).unwrap_or((0.0, 0.0));
    let tempo_steady = bpm > 0.0 && steady(&envelope, env_rate, bpm, cfg);
    let duration = samples.len() as f32 / rate_f;
    let onset_rate = if duration > 0.0 {
        count_onsets(&envelope, env_rate) as f32 / duration
    } else {
        0.0
    };
    let brightness = if centroid_weight > 0.0 {
        ((centroid_sum / centroid_weight) as f32 / 4000.0).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (key, key_conf) = key(samples, rate).unwrap_or((None, 0.0));
    Analysis {
        bpm: (bpm > 0.0).then_some(bpm),
        bpm_conf,
        tempo_steady,
        key,
        key_conf,
        onset_rate,
        brightness,
    }
}

/// `x` minus its moving average over `width`, kept non-negative.
fn detrend(x: &[f32], width: usize) -> Vec<f32> {
    let w = width.max(1);
    let mut out = Vec::with_capacity(x.len());
    let mut sum = 0.0f32;
    let mut window = std::collections::VecDeque::with_capacity(w);
    for &v in x {
        window.push_back(v);
        sum += v;
        if window.len() > w {
            sum -= window.pop_front().unwrap_or(0.0);
        }
        out.push((v - sum / window.len() as f32).max(0.0));
    }
    out
}

/// Autocorrelation of `env` at a fractional lag (linear between whole lags), normalised by the
/// overlap length.
fn acf_at(env: &[f32], lag: f32) -> f32 {
    let at = |l: usize| -> f32 {
        if l >= env.len() {
            return 0.0;
        }
        let n = env.len() - l;
        let s: f32 = env[..n].iter().zip(&env[l..]).map(|(a, b)| a * b).sum();
        s / n as f32
    };
    let l0 = lag.floor() as usize;
    let t = lag - l0 as f32;
    at(l0) * (1.0 - t) + at(l0 + 1) * t
}

/// The tempo of an onset envelope and a confidence (0–1).
fn tempo(env: &[f32], env_rate: f32, cfg: &AnalysisConfig) -> Option<(f32, f32)> {
    if env.len() < (env_rate * 8.0) as usize || env.iter().all(|&v| v == 0.0) {
        return None;
    }
    let mut scores = Vec::new();
    let mut bpm = cfg.min_bpm;
    while bpm <= cfg.max_bpm {
        let lag = 60.0 * env_rate / bpm;
        // A beat at this tempo also repeats at twice the lag.
        let s = acf_at(env, lag) + 0.5 * acf_at(env, 2.0 * lag);
        let octaves = (bpm / cfg.prior_bpm).log2() / cfg.prior_octaves;
        let prior = (-0.5 * octaves * octaves).exp();
        scores.push((bpm, s * prior));
        bpm += 0.25;
    }
    let (best_bpm, best) = scores
        .iter()
        .copied()
        .fold((0.0f32, f32::MIN), |a, b| if b.1 > a.1 { b } else { a });
    if best <= 0.0 {
        return None;
    }
    let mut sorted: Vec<f32> = scores.iter().map(|s| s.1).collect();
    sorted.sort_by(f32::total_cmp);
    let median = sorted[sorted.len() / 2];
    let conf = ((best - median) / best).clamp(0.0, 1.0);
    Some(((best_bpm * 4.0).round() / 4.0, conf))
}

/// True when the tempo of each quarter of the envelope is within the tolerance of `bpm` (counting
/// half and double time as the same tempo).
fn steady(env: &[f32], env_rate: f32, bpm: f32, cfg: &AnalysisConfig) -> bool {
    let n = env.len() / 4;
    if n < (env_rate * 8.0) as usize {
        // Too short to tell: trust the whole.
        return true;
    }
    (0..4).all(|i| {
        let part = &env[i * n..(i + 1) * n];
        match tempo(part, env_rate, cfg) {
            Some((t, _)) => {
                let mut t = t;
                while t < bpm / 1.5 {
                    t *= 2.0;
                }
                while t > bpm * 1.5 {
                    t /= 2.0;
                }
                ((t - bpm) / bpm).abs() <= cfg.steady_tolerance
            }
            None => false,
        }
    })
}

/// Peaks of the envelope above its mean plus a standard deviation, at least 50 ms apart.
fn count_onsets(env: &[f32], env_rate: f32) -> usize {
    if env.is_empty() {
        return 0;
    }
    let mean = env.iter().sum::<f32>() / env.len() as f32;
    let var = env.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / env.len() as f32;
    let threshold = mean + var.sqrt();
    let gap = (env_rate * 0.05).ceil() as usize;
    let mut last: Option<usize> = None;
    let mut count = 0;
    for i in 1..env.len().saturating_sub(1) {
        let v = env[i];
        if v > threshold && v >= env[i - 1] && v > env[i + 1] && last.is_none_or(|l| i - l >= gap) {
            count += 1;
            last = Some(i);
        }
    }
    count
}

/// Krumhansl–Kessler key profiles.
const MAJOR: [f32; 12] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR: [f32; 12] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];

fn pearson(a: &[f32; 12], b: &[f32; 12]) -> f32 {
    let ma = a.iter().sum::<f32>() / 12.0;
    let mb = b.iter().sum::<f32>() / 12.0;
    let (mut num, mut da, mut db) = (0.0, 0.0, 0.0);
    for i in 0..12 {
        let (x, y) = (a[i] - ma, b[i] - mb);
        num += x * y;
        da += x * x;
        db += y * y;
    }
    if da <= 0.0 || db <= 0.0 {
        0.0
    } else {
        num / (da * db).sqrt()
    }
}

/// The pitch-class profile of the audio (55–1760 Hz).
pub fn chroma(samples: &[f32], rate: u32) -> [f32; 12] {
    let mut chroma = [0.0f32; 12];
    let bin_hz = rate as f32 / CHROMA_FRAME as f32;
    for mags in spectra(samples, CHROMA_FRAME, CHROMA_HOP) {
        for (k, m) in mags.iter().enumerate().skip(1) {
            let f = k as f32 * bin_hz;
            if !(55.0..=1760.0).contains(&f) {
                continue;
            }
            let midi = 69.0 + 12.0 * (f / 440.0).log2();
            let pc = (midi.round() as i64).rem_euclid(12) as usize;
            chroma[pc] += m;
        }
    }
    chroma
}

/// The best-fitting key and a confidence (0–1): how far ahead of the runner-up it is.
fn key(samples: &[f32], rate: u32) -> Option<(Option<Key>, f32)> {
    let c = chroma(samples, rate);
    if c.iter().all(|&v| v == 0.0) {
        return None;
    }
    key_of_chroma(&c)
}

/// The key that best fits a pitch-class profile, and a confidence.
pub fn key_of_chroma(c: &[f32; 12]) -> Option<(Option<Key>, f32)> {
    let mut fits: Vec<(f32, Key)> = Vec::with_capacity(24);
    for tonic in 0..12u8 {
        for (minor, profile) in [(false, &MAJOR), (true, &MINOR)] {
            let mut rotated = [0.0f32; 12];
            for (i, slot) in rotated.iter_mut().enumerate() {
                *slot = profile[(i + 12 - usize::from(tonic)) % 12];
            }
            fits.push((pearson(c, &rotated), Key { tonic, minor }));
        }
    }
    fits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let (best, key) = fits[0];
    let second = fits[1].0;
    if best <= 0.0 {
        return Some((None, 0.0));
    }
    let conf = (((best - second) / 0.15).clamp(0.0, 1.0) * (best / 0.6).clamp(0.0, 1.0)).sqrt();
    Some((Some(key), conf))
}

/// A BPM as tags hold it ("128", "128.00", " 96 ").
pub fn parse_bpm(text: &str) -> Option<f32> {
    let v: f32 = text.trim().replace(',', ".").parse().ok()?;
    (20.0..=300.0).contains(&v).then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: u32 = 11_025;

    /// A click track: a short noise burst on every beat, `bpm` changing at `change_at` seconds.
    fn clicks(bpms: &[(f32, f32)], seconds: f32) -> Vec<f32> {
        let n = (seconds * RATE as f32) as usize;
        let mut out = vec![0.0f32; n];
        let mut t = 0.0f32;
        let mut seed = 1u32;
        while t < seconds {
            let bpm = bpms
                .iter()
                .rev()
                .find(|(from, _)| t >= *from)
                .map_or(120.0, |b| b.1);
            let start = (t * RATE as f32) as usize;
            for i in 0..400 {
                if start + i < n {
                    seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    let noise = ((seed >> 16) as f32 / 32_768.0) - 1.0;
                    out[start + i] += noise * (1.0 - i as f32 / 400.0);
                }
            }
            t += 60.0 / bpm;
        }
        out
    }

    fn tones(freqs: &[&[f32]], seconds_each: f32) -> Vec<f32> {
        let mut out = Vec::new();
        for chord in freqs {
            let n = (seconds_each * RATE as f32) as usize;
            for i in 0..n {
                let t = i as f32 / RATE as f32;
                out.push(
                    chord
                        .iter()
                        .map(|f| (std::f32::consts::TAU * f * t).sin())
                        .sum::<f32>()
                        * 0.2,
                );
            }
        }
        out
    }

    #[test]
    fn a_click_track_has_its_tempo() {
        let cfg = AnalysisConfig::default();
        for bpm in [92.0, 128.0, 174.0] {
            let a = analyse(&clicks(&[(0.0, bpm)], 60.0), RATE, &cfg);
            let got = a.bpm.expect("tempo");
            // Fast tempos are as often heard at half time (Steady Tempo's half/double-time
            // option is for this); anything else must be the tempo itself.
            let near = |t: f32| (got - t).abs() <= 1.5;
            assert!(
                near(bpm) || (bpm > 160.0 && near(bpm / 2.0)),
                "{bpm}: got {got}"
            );
            assert!(
                a.bpm_conf >= cfg.min_bpm_conf,
                "{bpm}: confidence {}",
                a.bpm_conf
            );
            assert!(a.tempo_steady, "{bpm}");
            assert!(a.onset_rate > bpm / 60.0 * 0.7, "onsets {}", a.onset_rate);
        }
    }

    #[test]
    fn a_drifting_tempo_is_not_steady() {
        let cfg = AnalysisConfig::default();
        let a = analyse(&clicks(&[(0.0, 100.0), (30.0, 140.0)], 60.0), RATE, &cfg);
        assert!(!a.tempo_steady);
    }

    #[test]
    fn chords_give_their_key() {
        let c = 261.63;
        let semis = |n: f32| c * 2f32.powf(n / 12.0);
        // I–IV–V–I in C major.
        let c_major = tones(
            &[
                &[semis(0.0), semis(4.0), semis(7.0), semis(-12.0)],
                &[semis(5.0), semis(9.0), semis(12.0), semis(-7.0)],
                &[semis(7.0), semis(11.0), semis(14.0), semis(-5.0)],
                &[semis(0.0), semis(4.0), semis(7.0), semis(-12.0)],
            ],
            4.0,
        );
        let a = analyse(&c_major, RATE, &AnalysisConfig::default());
        assert_eq!(a.key.map(Key::name).as_deref(), Some("C"));
        assert!(a.key_conf > 0.3, "confidence {}", a.key_conf);
        // i–iv–i in A minor.
        let a_minor = tones(
            &[
                &[semis(-3.0), semis(0.0), semis(4.0), semis(-15.0)],
                &[semis(2.0), semis(5.0), semis(9.0), semis(-10.0)],
                &[semis(-3.0), semis(0.0), semis(4.0), semis(-15.0)],
            ],
            4.0,
        );
        let a = analyse(&a_minor, RATE, &AnalysisConfig::default());
        assert_eq!(a.key.map(Key::name).as_deref(), Some("Am"));
        // Brightness: low tones are darker than high ones.
        let low = analyse(&tones(&[&[110.0]], 10.0), RATE, &AnalysisConfig::default());
        let high = analyse(&tones(&[&[2000.0]], 10.0), RATE, &AnalysisConfig::default());
        assert!(low.brightness < high.brightness);
    }

    #[test]
    fn silence_has_no_tempo_or_key() {
        let a = analyse(
            &vec![0.0; RATE as usize * 20],
            RATE,
            &AnalysisConfig::default(),
        );
        assert_eq!(a.bpm, None);
        assert_eq!(a.key, None);
        assert_eq!(parse_bpm(" 128.00 "), Some(128.0));
        assert_eq!(parse_bpm("fast"), None);
    }
}
