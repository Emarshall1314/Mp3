//! Filling the feature table auto mixes read (docs/AUTO_MIXES.md §2), in the background after
//! scans: tag-derived features first (cheap), then artwork colours, then audio analysis of tracks
//! not analysed yet (tempo, key, loudness and loudness range, onsets, brightness). Analysis decodes
//! locally and keeps nothing but the numbers; a file that can't be decoded is flagged as broken.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;

use cadenza_decode::{Bounded, Chunk, DsdToPcm, SampleFormat};
use cadenza_library::{GainTarget, Library, Measured};
use cadenza_mixes::MixConfig;
use cadenza_mixes::analysis::analyse;
use ebur128::{EbuR128, Mode};
use rayon::prelude::*;
use serde::Serialize;

use crate::{ApiEvent, Emit};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FeatureStatus {
    pub running: bool,
    pub done: u64,
    pub total: u64,
}

pub(crate) struct FeatureAnalyzer {
    library: Arc<Library>,
    emit: Emit,
    running: AtomicBool,
    /// Asked again while running: go round once more.
    again: AtomicBool,
    done: AtomicU64,
    total: AtomicU64,
    pub(crate) config: std::sync::Mutex<MixConfig>,
}

impl FeatureAnalyzer {
    pub(crate) fn new(library: Arc<Library>, emit: Emit) -> Self {
        Self {
            library,
            emit,
            running: AtomicBool::new(false),
            again: AtomicBool::new(false),
            done: AtomicU64::new(0),
            total: AtomicU64::new(0),
            config: std::sync::Mutex::new(MixConfig::default()),
        }
    }

    pub(crate) fn status(&self) -> FeatureStatus {
        FeatureStatus {
            running: self.running.load(Ordering::Acquire),
            done: self.done.load(Ordering::Acquire),
            total: self.total.load(Ordering::Acquire),
        }
    }

    fn report(&self) {
        (self.emit)(ApiEvent::Features {
            status: self.status(),
        });
    }

    fn config(&self) -> MixConfig {
        self.config.lock().map(|c| c.clone()).unwrap_or_default()
    }

    /// Brings features up to date in the background; while running, another pass follows.
    pub(crate) fn start(self: &Arc<Self>) {
        if self.running.swap(true, Ordering::AcqRel) {
            self.again.store(true, Ordering::Release);
            return;
        }
        let me = Arc::clone(self);
        let spawned = thread::Builder::new()
            .name("cadenza-features".into())
            .spawn(move || {
                loop {
                    me.again.store(false, Ordering::Release);
                    me.pass();
                    if !me.again.load(Ordering::Acquire) {
                        break;
                    }
                }
                me.running.store(false, Ordering::Release);
                me.report();
            });
        if spawned.is_err() {
            self.running.store(false, Ordering::Release);
        }
    }

    /// One pass: tags, colours, then analysis; the table is refreshed after each stage so mixes
    /// can use what's ready.
    pub(crate) fn pass(&self) {
        let cfg = self.config();
        let _ = self.library.refresh_features(&cfg);
        for hash in self.library.art_without_colours().unwrap_or_default() {
            let _ = self.library.measure_art_colours(&hash, &cfg);
        }
        let _ = self.library.refresh_features(&cfg);
        let targets = self.library.tracks_to_analyse().unwrap_or_default();
        self.total.store(targets.len() as u64, Ordering::Release);
        self.done.store(0, Ordering::Release);
        self.report();
        // In batches, so results land (and mixes see them) as analysis goes.
        for batch in targets.chunks(32) {
            let results: Vec<Result<Measured, String>> =
                batch.par_iter().map(|t| measure(t, &cfg)).collect();
            let mut measured = Vec::new();
            for r in results {
                match r {
                    Ok(m) => measured.push(m),
                    Err(hash) => {
                        let _ = self.library.mark_broken(&hash);
                    }
                }
            }
            let _ = self.library.store_analysis(measured, &cfg);
            self.done.fetch_add(batch.len() as u64, Ordering::AcqRel);
            self.report();
        }
        let _ = self.library.refresh_features(&cfg);
    }
}

/// Decodes one track: R128 loudness and range over the whole track, and the analysis window (the
/// start and a stretch from the middle) as mono at about the analysis rate. Errors give the
/// audio hash, to flag it as broken.
fn measure(t: &GainTarget, cfg: &MixConfig) -> Result<Measured, String> {
    let broken = || t.audio_hash.clone();
    let mut dec = cadenza_decode::open(&t.track.path).map_err(|_| broken())?;
    if t.track.start_frame.is_some() || t.track.end_frame.is_some() {
        dec = Box::new(
            Bounded::new(dec, t.track.start_frame.unwrap_or(0), t.track.end_frame)
                .map_err(|_| broken())?,
        );
    }
    if dec.spec().format == SampleFormat::Dsd {
        dec = Box::new(DsdToPcm::new(dec).map_err(|_| broken())?);
    }
    let spec = dec.spec().clone();
    let channels = usize::from(spec.channels.max(1));
    let rate = spec.sample_rate.max(1);
    let mut meter =
        EbuR128::new(channels as u32, rate, Mode::I | Mode::LRA).map_err(|_| broken())?;
    // Decimate by a whole factor to about the analysis rate.
    let factor = (rate as f32 / cfg.analysis.sample_rate as f32)
        .round()
        .max(1.0) as usize;
    let out_rate = rate / factor as u32;
    let total_frames = spec.total_frames.unwrap_or(0) as usize;
    let head = cfg.analysis.head_s as usize * rate as usize;
    let mid_len = cfg.analysis.middle_s as usize * rate as usize;
    let mid_start = (total_frames / 2).saturating_sub(mid_len / 2).max(head);
    let mut mono = Vec::new();
    let mut acc = 0.0f32;
    let mut acc_n = 0usize;
    let mut frame = 0usize;
    let mut buf: Vec<f64> = Vec::new();
    loop {
        let chunk = match dec.next_chunk() {
            Ok(Some(c)) => c,
            Ok(None) => break,
            Err(_) => return Err(broken()),
        };
        buf.clear();
        match (chunk, spec.format) {
            (Chunk::Int(s), SampleFormat::Int(bits)) => {
                let scale = 1.0 / (1u64 << (bits.clamp(1, 32) - 1)) as f64;
                buf.extend(s.iter().map(|&v| f64::from(v) * scale));
            }
            (Chunk::Float(s), _) => buf.extend(s.iter().map(|&v| f64::from(v))),
            _ => return Err(broken()),
        }
        meter.add_frames_f64(&buf).map_err(|_| broken())?;
        for f in buf.chunks_exact(channels) {
            let wanted = frame < head || (frame >= mid_start && frame < mid_start + mid_len);
            frame += 1;
            if !wanted {
                continue;
            }
            acc += (f.iter().sum::<f64>() / channels as f64) as f32;
            acc_n += 1;
            if acc_n == factor {
                mono.push(acc / factor as f32);
                acc = 0.0;
                acc_n = 0;
            }
        }
    }
    if frame == 0 {
        return Err(broken());
    }
    let loudness = meter
        .loudness_global()
        .ok()
        .filter(|l| l.is_finite())
        .map(|l| l as f32);
    let lra = meter
        .loudness_range()
        .ok()
        .filter(|l| l.is_finite())
        .map(|l| l as f32);
    Ok(Measured {
        audio_hash: t.audio_hash.clone(),
        analysis: analyse(&mono, out_rate, &cfg.analysis),
        loudness_lufs: loudness,
        lra,
    })
}
