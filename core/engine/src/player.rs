//! The player thread and the output thread.

use crate::tap::Tap;
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use cadenza_decode::{Bounded, Chunk, Decoder, DsdToPcm, SampleFormat};
use crossbeam_channel::{Receiver, RecvTimeoutError};
use rtrb::{Consumer, Producer, RingBuffer};

use crate::convert::{Resampler, remix, to_f64};
use crate::dsp::{Chain, DspSettings, IrCache};
use crate::output::{DeviceFormat, DsdPacker, Output, OutputBackend, StreamRequest};
use crate::queue::{Queue, QueueItem, Repeat};
use crate::{
    CastPlayback, CastTarget, Cmd, Error, Event, PlayerState, ReplayGainMode, ReplayGainSettings,
    Result, Status, StreamInfo,
};

/// How far the decoder runs ahead of the speakers.
const AHEAD: Duration = Duration::from_secs(2);
const POSITION_EVERY: Duration = Duration::from_millis(250);

/// State shared between the player thread and one output thread.
#[derive(Default)]
struct OutShared {
    /// Frames heard: popped from the ring (written or discarded) minus the device's delay.
    played: AtomicU64,
    epoch: AtomicU64,
    ack: AtomicU64,
    paused: AtomicBool,
    quit: AtomicBool,
    finished: AtomicBool,
    volume_bits: AtomicU32,
    error: Mutex<Option<String>>,
    /// A replacement DSP chain for the output thread (`Some(None)` removes the chain).
    chain: Mutex<Option<Option<Chain>>>,
    /// The player has nothing more for this stream: play out the chain's held-back tail.
    drain: AtomicBool,
}

fn gain(volume: f32) -> f64 {
    // Perceptual curve: the slider's midpoint is about −18 dB.
    f64::from(volume.clamp(0.0, 1.0)).powi(3)
}

fn output_thread(
    mut out: Box<dyn Output>,
    mut ring: Consumer<f64>,
    sh: Arc<OutShared>,
    tap: Arc<Tap>,
) {
    let ch = out.channels().max(1) as usize;
    let period = (out.rate() as usize / 100).max(64) * ch; // ~10 ms per write
    let mut buf: Vec<f64> = Vec::with_capacity(period);
    let mut consumed: u64 = 0;
    let mut seen_epoch = 0;
    let mut paused = false;
    // DSD words must reach the device untouched: no volume.
    let fixed = out.format().is_dsd();
    let volume = || {
        if fixed {
            1.0
        } else {
            gain(f32::from_bits(sh.volume_bits.load(Ordering::Relaxed)))
        }
    };
    let mut current_gain = volume();
    let mut chain: Option<Chain> = None;
    // Frames inside the chain not yet written (its latency), until the tail is flushed.
    let mut held = 0u64;
    loop {
        if sh.quit.load(Ordering::Acquire) {
            break;
        }
        if let Ok(mut slot) = sh.chain.try_lock()
            && let Some(new) = slot.take()
        {
            chain = new;
            held = chain.as_ref().map_or(0, |c| c.latency() as u64);
        }
        let epoch = sh.epoch.load(Ordering::Acquire);
        if epoch != seen_epoch {
            // Flush: discard everything queued, drop the device buffer, acknowledge.
            let n = ring.slots();
            if let Ok(chunk) = ring.read_chunk(n) {
                chunk.commit_all();
            }
            consumed += (n / ch) as u64;
            if let Err(e) = out.flush() {
                set_error(&sh, e);
            }
            if let Some(c) = chain.as_mut() {
                c.reset();
                held = c.latency() as u64;
            }
            seen_epoch = epoch;
            sh.played.store(consumed, Ordering::Release);
            sh.ack.store(epoch, Ordering::Release);
        }
        let want_pause = sh.paused.load(Ordering::Acquire);
        if want_pause != paused {
            if let Err(e) = out.set_paused(want_pause) {
                set_error(&sh, e);
            }
            paused = want_pause;
        }
        if paused {
            thread::sleep(Duration::from_millis(5));
            continue;
        }
        let available = ring.slots() / ch * ch;
        if available == 0 {
            if held > 0
                && sh.drain.load(Ordering::Acquire)
                && let Some(c) = chain.as_mut()
            {
                // End of the stream: push silence through to release the chain's tail.
                buf.clear();
                buf.resize(held as usize * ch, 0.0);
                c.process(&mut buf);
                if let Err(e) = out.write(&buf) {
                    set_error(&sh, e);
                }
                held = 0;
            }
            sh.played.store(
                consumed.saturating_sub(out.delay_frames() + held),
                Ordering::Release,
            );
            thread::sleep(Duration::from_millis(2));
            continue;
        }
        let n = available.min(period);
        buf.clear();
        if let Ok(chunk) = ring.read_chunk(n) {
            let (a, b) = chunk.as_slices();
            buf.extend_from_slice(a);
            buf.extend_from_slice(b);
            chunk.commit_all();
        }
        if let Some(c) = chain.as_mut() {
            c.process(&mut buf);
            held = c.latency() as u64;
        }
        // Volume with a per-buffer linear ramp, so changes never click.
        let target = volume();
        if target != 1.0 || current_gain != 1.0 {
            let frames = buf.len() / ch;
            for (f, frame) in buf.chunks_exact_mut(ch).enumerate() {
                let g = current_gain + (target - current_gain) * (f + 1) as f64 / frames as f64;
                frame.iter_mut().for_each(|s| *s *= g);
            }
            current_gain = target;
        }
        // DSD words aren't samples: the visualizer gets nothing from them.
        if !fixed && tap.is_on() {
            tap.push(&buf, ch);
        }
        if let Err(e) = out.write(&buf) {
            set_error(&sh, e);
            thread::sleep(Duration::from_millis(50));
        }
        consumed += (n / ch) as u64;
        sh.played.store(
            consumed.saturating_sub(out.delay_frames() + held),
            Ordering::Release,
        );
    }
    sh.finished.store(true, Ordering::Release);
}

fn set_error(sh: &OutShared, e: Error) {
    if let Ok(mut slot) = sh.error.lock() {
        *slot = Some(e.to_string());
    }
}

/// An open output plus its thread and ring.
struct Stream {
    ring: Producer<f64>,
    shared: Arc<OutShared>,
    thread: Option<JoinHandle<()>>,
    /// The format we asked for (the source's); the device may have granted another.
    requested: StreamRequest,
    rate: u32,
    channels: u16,
    format: DeviceFormat,
    exclusive: bool,
    /// DSP stages installed on this stream.
    dsp: Vec<String>,
    pushed: u64,
    describe: String,
}

impl Stream {
    fn open(
        backend: &dyn OutputBackend,
        request: StreamRequest,
        volume: f32,
        tap: &Arc<Tap>,
    ) -> Result<Self> {
        let out = backend.open(request)?;
        let (granted_rate, granted_channels, format, exclusive, describe) = (
            out.rate(),
            out.channels(),
            out.format(),
            out.exclusive(),
            out.describe(),
        );
        let capacity =
            (granted_rate as f64 * AHEAD.as_secs_f64()) as usize * granted_channels as usize;
        let (producer, consumer) = RingBuffer::<f64>::new(capacity);
        let shared = Arc::new(OutShared::default());
        shared
            .volume_bits
            .store(volume.to_bits(), Ordering::Relaxed);
        let sh = Arc::clone(&shared);
        tap.set_rate(granted_rate);
        let tap = Arc::clone(tap);
        let thread = thread::Builder::new()
            .name("cadenza-output".into())
            .spawn(move || output_thread(out, consumer, sh, tap))
            .map_err(|e| Error::Output(e.to_string()))?;
        Ok(Self {
            ring: producer,
            shared,
            thread: Some(thread),
            requested: request,
            rate: granted_rate,
            channels: granted_channels,
            format,
            exclusive,
            dsp: Vec::new(),
            pushed: 0,
            describe,
        })
    }

    /// Whether `request` can follow on this stream without reopening (gaplessly). An exclusive
    /// stream must also carry the new source's bit depth unchanged.
    fn fits(&self, request: StreamRequest) -> bool {
        (self.requested.rate, self.requested.channels) == (request.rate, request.channels)
            && self.requested.dsd == request.dsd
            && (!self.exclusive
                || request
                    .bits
                    .is_none_or(|b| self.format.carries(b) && self.requested.bits.is_some()))
    }

    fn played(&self) -> u64 {
        self.shared.played.load(Ordering::Acquire)
    }

    fn space_frames(&self) -> usize {
        self.ring.slots() / self.channels.max(1) as usize
    }

    /// Pushes as much of `samples` as fits; returns samples consumed.
    fn push(&mut self, samples: &[f64]) -> usize {
        let ch = self.channels.max(1) as usize;
        let n = (self.ring.slots() / ch * ch).min(samples.len() / ch * ch);
        if n == 0 {
            return 0;
        }
        if let Ok(mut chunk) = self.ring.write_chunk(n) {
            let (a, b) = chunk.as_mut_slices();
            a.copy_from_slice(&samples[..a.len()]);
            b.copy_from_slice(&samples[a.len()..n]);
            chunk.commit_all();
        }
        self.pushed += (n / ch) as u64;
        n
    }

    /// Discards everything not yet heard; returns once the output thread confirmed.
    fn flush(&mut self) {
        let epoch = self.shared.epoch.fetch_add(1, Ordering::AcqRel) + 1;
        let deadline = Instant::now() + Duration::from_millis(500);
        while self.shared.ack.load(Ordering::Acquire) < epoch
            && !self.shared.finished.load(Ordering::Acquire)
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_micros(500));
        }
        self.shared.played.store(self.pushed, Ordering::Release);
    }

    fn set_paused(&self, paused: bool) {
        self.shared.paused.store(paused, Ordering::Release);
    }

    /// Builds the DSP chain for this stream and hands it to the output thread. Returns warnings.
    fn install_dsp(&mut self, settings: &DspSettings, irs: &mut IrCache) -> Vec<String> {
        // DSD reaches the device untouched.
        let (chain, warnings) = if self.format.is_dsd() {
            (None, Vec::new())
        } else {
            Chain::build(settings, self.rate, self.channels, irs)
        };
        self.dsp = chain.as_ref().map(|c| c.stages.clone()).unwrap_or_default();
        if let Ok(mut slot) = self.shared.chain.lock() {
            *slot = Some(chain);
        }
        warnings
    }

    fn set_draining(&self, draining: bool) {
        self.shared.drain.store(draining, Ordering::Release);
    }

    fn set_volume(&self, v: f32) {
        self.shared
            .volume_bits
            .store(v.to_bits(), Ordering::Relaxed);
    }

    fn take_error(&self) -> Option<String> {
        self.shared.error.lock().ok().and_then(|mut e| e.take())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.shared.quit.store(true, Ordering::Release);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// A track being decoded.
struct Source {
    dec: Box<dyn Decoder>,
    index: usize,
    item: QueueItem,
    format: SampleFormat,
    rate: u32,
    channels: u16,
    duration_ms: u64,
    info: StreamInfo,
    /// Linear ReplayGain factor applied to decoded PCM.
    gain: f64,
    /// Frames decoded so far (from the seek point).
    decoded: u64,
    /// A crossfade into the next entry was considered (once per track).
    fade_tried: bool,
}

impl Source {
    fn request(&self) -> StreamRequest {
        StreamRequest {
            rate: self.rate,
            channels: self.channels,
            bits: match self.format {
                SampleFormat::Int(b) if self.info.lossless => Some(b),
                _ => None,
            },
            dsd: self.format == SampleFormat::Dsd,
        }
    }
}

/// Opens a queue entry for decoding. DSD stays DSD (for DoP or native output) unless `pcm_only`.
fn open_source(item: &QueueItem, index: usize, pcm_only: bool) -> Result<Source> {
    let mut dec = cadenza_decode::open(&item.path)?;
    if item.start_frame.is_some() || item.end_frame.is_some() {
        dec = Box::new(Bounded::new(
            dec,
            item.start_frame.unwrap_or(0),
            item.end_frame,
        )?);
    }
    let original = dec.spec().clone();
    if original.format == SampleFormat::Dsd && pcm_only {
        dec = Box::new(DsdToPcm::new(dec)?);
    }
    let spec = dec.spec().clone();
    let duration_ms = spec
        .total_frames
        .map(|f| f * 1000 / spec.sample_rate.max(1) as u64)
        .unwrap_or(0);
    let info = StreamInfo {
        codec: original.codec.to_owned(),
        lossless: original.lossless,
        sample_rate: original.sample_rate,
        bits: match original.format {
            SampleFormat::Int(b) if original.lossless => Some(b),
            _ => None,
        },
        float: original.format == SampleFormat::Float && original.lossless,
        dsd_rate: (original.format == SampleFormat::Dsd).then_some(original.sample_rate),
        channels: original.channels,
        output: String::new(),
        output_rate: 0,
        output_channels: 0,
        output_format: DeviceFormat::Float,
        exclusive: false,
        resampled: false,
        bit_perfect: false,
        dsp: Vec::new(),
        replay_gain_db: None,
    };
    Ok(Source {
        format: spec.format,
        rate: spec.sample_rate,
        channels: spec.channels,
        dec,
        index,
        item: item.clone(),
        duration_ms,
        info,
        gain: 1.0,
        decoded: 0,
        fade_tried: false,
    })
}

/// A stretch of the output stream belonging to one queue entry.
#[derive(Debug, Clone)]
struct Segment {
    /// Stream frame (output rate) where this entry's audio starts.
    start: u64,
    index: usize,
    track_id: i64,
    /// Position within the track at `start`, in ms (non-zero after a seek).
    offset_ms: u64,
    duration_ms: u64,
    rate: u32,
    info: StreamInfo,
}

struct Player {
    backend: Box<dyn OutputBackend>,
    queue: Queue,
    status: Status,
    volume: f32,
    stream: Option<Stream>,
    source: Option<Source>,
    /// Decoded next track whose format needs a new output (waits for the ring to drain).
    reopen_with: Option<Source>,
    resampler: Option<Resampler>,
    /// Frames fed to / produced by the resampler since the stream opened or was flushed.
    resampled_in: u64,
    resampled_out: u64,
    pending: Vec<f64>,
    segments: VecDeque<Segment>,
    /// No more audio to decode; stop when everything queued has been heard.
    ending: bool,
    state: Arc<Mutex<PlayerState>>,
    queue_ids: Arc<Mutex<Vec<i64>>>,
    queue_version: u64,
    published_queue: Vec<i64>,
    emit: Box<dyn Fn(Event) + Send + Sync>,
    last_position: Instant,
    f64_buf: Vec<f64>,
    remix_buf: Vec<f64>,
    /// Packs DSD into DoP or native words while the output takes DSD.
    packer: Option<DsdPacker>,
    /// The current output refused DSD: convert DSD sources to PCM from the start, so DSD albums
    /// stay gapless on it.
    dsd_unsupported: bool,
    dsp: DspSettings,
    irs: IrCache,
    replay_gain: ReplayGainSettings,
    /// Crossfade length in seconds (0: off).
    crossfade_s: f64,
    /// The next track, fading in under the end of the current one.
    incoming: Option<Source>,
    /// Incoming audio decoded but not yet mixed (interleaved, source format).
    xf_buf: Vec<f64>,
    /// Frames into the fade, and its length.
    xf_pos: u64,
    xf_len: u64,
    /// What the visualizer sees.
    tap: Arc<Tap>,
    /// The Cast device playing instead of the output, if any.
    cast: Option<Box<dyn CastTarget>>,
    /// Since when the Cast device has been playing from the front segment's `offset_ms`
    /// (`None`: paused, loading or buffering).
    cast_clock: Option<Instant>,
    /// The Cast device's own volume (the local volume is kept for when casting stops).
    cast_volume: f32,
}

pub(crate) fn run(
    rx: Receiver<Cmd>,
    backend: Box<dyn OutputBackend>,
    state: Arc<Mutex<PlayerState>>,
    queue_ids: Arc<Mutex<Vec<i64>>>,
    emit: Box<dyn Fn(Event) + Send + Sync>,
    tap: Arc<Tap>,
) {
    let mut p = Player {
        backend,
        queue: Queue::default(),
        status: Status::Stopped,
        volume: 1.0,
        stream: None,
        source: None,
        reopen_with: None,
        resampler: None,
        resampled_in: 0,
        resampled_out: 0,
        pending: Vec::new(),
        segments: VecDeque::new(),
        ending: false,
        state,
        queue_ids,
        queue_version: 0,
        published_queue: Vec::new(),
        emit,
        last_position: Instant::now(),
        f64_buf: Vec::new(),
        remix_buf: Vec::new(),
        packer: None,
        dsd_unsupported: false,
        dsp: DspSettings::default(),
        irs: IrCache::default(),
        replay_gain: ReplayGainSettings::default(),
        crossfade_s: 0.0,
        incoming: None,
        xf_buf: Vec::new(),
        xf_pos: 0,
        xf_len: 0,
        tap,
        cast: None,
        cast_clock: None,
        cast_volume: 1.0,
    };
    loop {
        let busy = p.status == Status::Playing && p.stream.is_some();
        let cmd = if busy {
            match rx.recv_timeout(Duration::from_millis(if p.wants_data() { 0 } else { 5 })) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        } else {
            match rx.recv_timeout(Duration::from_millis(100)) {
                Ok(c) => Some(c),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        };
        if let Some(cmd) = cmd {
            if matches!(cmd, Cmd::Quit) {
                p.stream = None;
                return;
            }
            p.handle(cmd);
        }
        if p.status == Status::Playing {
            p.fill();
        }
        p.bookkeeping();
    }
}

impl Player {
    fn wants_data(&self) -> bool {
        self.source.is_some()
            && self.reopen_with.is_none()
            && self
                .stream
                .as_ref()
                .is_some_and(|s| s.space_frames() > (s.rate as usize / 20))
    }

    fn snapshot(&self) -> PlayerState {
        let seg = self.segments.front();
        PlayerState {
            status: self.status,
            queue_length: self.queue.items.len(),
            queue_version: self.queue_version,
            index: self.queue.current,
            track_id: self.queue.current_item().map(|i| i.track_id),
            position_ms: self.position_ms(),
            duration_ms: seg.map(|s| s.duration_ms).unwrap_or(0),
            volume: if self.cast.is_some() {
                self.cast_volume
            } else {
                self.volume
            },
            repeat: self.queue.repeat,
            shuffle: self.queue.shuffle,
            stream: self.current_info(),
            casting: self.cast.is_some(),
        }
    }

    fn current_info(&self) -> Option<StreamInfo> {
        let stream = self.stream.as_ref()?;
        let seg = self.segments.front()?;
        let mut info = seg.info.clone();
        info.output = stream.describe.clone();
        info.output_rate = stream.rate;
        info.output_channels = stream.channels;
        info.output_format = stream.format;
        info.exclusive = stream.exclusive;
        info.dsp.clone_from(&stream.dsp);
        info.resampled = stream.rate != info.sample_rate && info.dsd_rate.is_none();
        if info.dsd_rate.is_some() {
            // DSD is bit-perfect only when it reaches the device as DSD (DoP or native).
            info.bit_perfect = stream.exclusive && stream.format.is_dsd();
            return Some(info);
        }
        // Unchanged from file to device: exclusive, same rate and channels, a format that carries
        // the source's integers, and nothing (volume included) touching the samples.
        info.bit_perfect = stream.exclusive
            && !info.resampled
            && info.dsd_rate.is_none()
            && stream.channels == info.channels
            && info.lossless
            && info.bits.is_some_and(|b| stream.format.carries(b))
            && stream.dsp.is_empty()
            && info.replay_gain_db.is_none_or(|db| db == 0.0)
            && self.volume >= 1.0;
        Some(info)
    }

    fn publish(&mut self) {
        // Ship the (possibly 200 000-entry) id list only when it changed, and only to the
        // shared vector: state events carry its length and version.
        let ids: Vec<i64> = self.queue.items.iter().map(|i| i.track_id).collect();
        if ids != self.published_queue {
            self.queue_version += 1;
            if let Ok(mut q) = self.queue_ids.lock() {
                q.clone_from(&ids);
            }
            self.published_queue = ids;
        }
        let snap = self.snapshot();
        if let Ok(mut s) = self.state.lock() {
            *s = snap.clone();
        }
        (self.emit)(Event::State(snap));
    }

    fn position_ms(&self) -> u64 {
        if self.cast.is_some() {
            return self.segments.front().map_or(0, |seg| {
                let ms = seg.offset_ms
                    + self
                        .cast_clock
                        .map_or(0, |t| t.elapsed().as_millis() as u64);
                if seg.duration_ms > 0 {
                    ms.min(seg.duration_ms)
                } else {
                    ms
                }
            });
        }
        match (self.segments.front(), self.stream.as_ref()) {
            (Some(seg), Some(stream)) => {
                let frames = stream.played().saturating_sub(seg.start);
                (seg.offset_ms + frames * 1000 / seg.rate.max(1) as u64).min(seg.duration_ms.max(1))
            }
            (Some(seg), None) => seg.offset_ms,
            _ => 0,
        }
    }

    fn finish_current(&mut self, completed: bool) {
        if let Some(seg) = self.segments.front() {
            let played = self.position_ms().saturating_sub(seg.offset_ms);
            let completed = completed || played >= (seg.duration_ms / 2).min(240_000);
            (self.emit)(Event::TrackFinished {
                track_id: seg.track_id,
                played_ms: played,
                completed,
            });
        }
    }

    /// Hard start: drops whatever is queued and starts `index` at `offset_ms`.
    fn start_at(&mut self, index: usize, offset_ms: u64) {
        if self.cast.is_some() {
            self.cast_start_at(index, offset_ms);
            return;
        }
        let mut index = index;
        let mut tries = 0;
        loop {
            let Some(item) = self.queue.items.get(index).cloned() else {
                self.stop_output();
                return;
            };
            match self.open(&item, index, self.dsd_unsupported) {
                Ok(src) => {
                    let mut src = match self.prepare_output(src, true) {
                        Ok(src) => src,
                        Err(e) => {
                            (self.emit)(Event::Error {
                                track_id: Some(item.track_id),
                                message: e.to_string(),
                            });
                            self.stop_output();
                            return;
                        }
                    };
                    let frame = offset_ms * src.rate as u64 / 1000;
                    if frame > 0 {
                        match src.dec.seek(frame) {
                            Ok(at) => src.decoded = at,
                            Err(e) => (self.emit)(Event::Error {
                                track_id: Some(item.track_id),
                                message: e.to_string(),
                            }),
                        }
                    }
                    self.queue.current = Some(index);
                    let stream = self
                        .stream
                        .as_ref()
                        .map(|s| (s.pushed, s.rate))
                        .unwrap_or((0, src.rate));
                    self.segments.clear();
                    self.segments.push_back(Segment {
                        start: stream.0,
                        index,
                        track_id: item.track_id,
                        offset_ms,
                        duration_ms: src.duration_ms,
                        rate: stream.1,
                        info: src.info.clone(),
                    });
                    self.source = Some(src);
                    self.reopen_with = None;
                    self.ending = false;
                    if self.status == Status::Stopped {
                        self.status = Status::Playing;
                    }
                    if let Some(s) = &self.stream {
                        s.set_paused(self.status == Status::Paused);
                    }
                    self.publish();
                    return;
                }
                Err(e) => {
                    (self.emit)(Event::Error {
                        track_id: Some(item.track_id),
                        message: e.to_string(),
                    });
                    tries += 1;
                    match self
                        .queue
                        .after(index)
                        .filter(|n| *n != index && tries < self.queue.items.len())
                    {
                        Some(n) => index = n,
                        None => {
                            self.stop_output();
                            return;
                        }
                    }
                }
            }
        }
    }

    /// [`start_at`](Self::start_at) on a Cast device: the file is opened here only to check it
    /// plays and to learn its length; the device fetches and decodes it itself.
    fn cast_start_at(&mut self, index: usize, offset_ms: u64) {
        let mut index = index;
        let mut tries = 0;
        loop {
            let Some(item) = self.queue.items.get(index).cloned() else {
                self.stop_output();
                return;
            };
            match open_source(&item, index, false) {
                Ok(src) => {
                    self.queue.current = Some(index);
                    self.segments.clear();
                    self.segments.push_back(Segment {
                        start: 0,
                        index,
                        track_id: item.track_id,
                        offset_ms,
                        duration_ms: src.duration_ms,
                        rate: src.rate,
                        info: src.info,
                    });
                    if self.status == Status::Stopped {
                        self.status = Status::Playing;
                    }
                    // The clock starts when the device says it is playing.
                    self.cast_clock = None;
                    let play = self.status == Status::Playing;
                    if let Some(c) = self.cast.as_mut() {
                        c.load(&item, src.duration_ms, offset_ms, play);
                    }
                    self.publish();
                    return;
                }
                Err(e) => {
                    (self.emit)(Event::Error {
                        track_id: Some(item.track_id),
                        message: e.to_string(),
                    });
                    tries += 1;
                    match self
                        .queue
                        .after(index)
                        .filter(|n| *n != index && tries < self.queue.items.len())
                    {
                        Some(n) => index = n,
                        None => {
                            self.stop_output();
                            return;
                        }
                    }
                }
            }
        }
    }

    /// Pauses or resumes whatever is playing: the output, or the Cast device.
    fn apply_paused(&mut self, paused: bool) {
        if let Some(s) = &self.stream {
            s.set_paused(paused);
        }
        if self.cast.is_some() {
            let at = self.position_ms();
            if let Some(seg) = self.segments.front_mut() {
                seg.offset_ms = at;
            }
            self.cast_clock = (!paused).then(Instant::now);
            if let Some(c) = self.cast.as_mut() {
                c.set_paused(paused);
            }
        }
    }

    /// Takes playback off the output and onto `target`, or back from it.
    fn switch_cast(&mut self, target: Option<Box<dyn CastTarget>>, volume: f32) {
        let resume = self
            .segments
            .front()
            .map(|seg| (seg.index, self.position_ms()));
        let to_cast = target.is_some();
        if !to_cast && self.cast.is_none() {
            return;
        }
        self.stream = None;
        self.source = None;
        self.reopen_with = None;
        self.incoming = None;
        self.xf_buf.clear();
        self.resampler = None;
        self.pending.clear();
        self.ending = false;
        self.cast = target;
        self.cast_clock = None;
        self.cast_volume = volume.clamp(0.0, 1.0);
        match (resume, self.status) {
            (Some((index, ms)), Status::Playing | Status::Paused) => {
                if !to_cast {
                    self.status = Status::Paused;
                }
                self.start_at(index, ms);
            }
            _ => {
                if let Some(seg) = self.segments.front_mut() {
                    seg.offset_ms = 0;
                }
                self.publish();
            }
        }
    }

    /// While casting: what the device reports.
    fn cast_progress(&mut self, track_id: i64, position_ms: u64, playback: CastPlayback) {
        if self.cast.is_none() || self.segments.front().map(|s| s.track_id) != Some(track_id) {
            return;
        }
        if let Some(seg) = self.segments.front_mut() {
            seg.offset_ms = position_ms;
        }
        let was = self.status;
        match playback {
            CastPlayback::Playing => {
                self.cast_clock = Some(Instant::now());
                if self.status == Status::Paused {
                    self.status = Status::Playing;
                }
            }
            CastPlayback::Paused => {
                self.cast_clock = None;
                if self.status == Status::Playing {
                    self.status = Status::Paused;
                }
            }
            CastPlayback::Buffering => self.cast_clock = None,
        }
        if self.status != was {
            self.publish();
        } else if let Ok(mut s) = self.state.lock() {
            s.position_ms = self.position_ms();
        }
    }

    /// While casting: the device finished a track, so the next one in the queue goes to it.
    fn cast_ended(&mut self, track_id: i64) {
        let Some(seg) = self.segments.front().cloned() else {
            return;
        };
        if self.cast.is_none() || seg.track_id != track_id || self.status == Status::Stopped {
            return;
        }
        if seg.duration_ms > 0
            && let Some(front) = self.segments.front_mut()
        {
            front.offset_ms = seg.duration_ms;
        }
        self.cast_clock = None;
        self.finish_current(true);
        match self.queue.after(seg.index) {
            Some(n) => self.start_at(n, 0),
            None => self.stop_output(),
        }
    }

    fn cast_bookkeeping(&mut self) {
        if self.status == Status::Playing && self.last_position.elapsed() >= POSITION_EVERY {
            self.last_position = Instant::now();
            let position_ms = self.position_ms();
            if let Ok(mut s) = self.state.lock() {
                s.position_ms = position_ms;
            }
            if let Some(seg) = self.segments.front() {
                (self.emit)(Event::Position {
                    track_id: seg.track_id,
                    position_ms,
                });
            }
        }
    }

    /// Opens queue entry `index` with its ReplayGain worked out.
    fn open(&self, item: &QueueItem, index: usize, pcm_only: bool) -> Result<Source> {
        let mut src = open_source(item, index, pcm_only)?;
        let rg = self.replay_gain;
        let use_album = match rg.mode {
            ReplayGainMode::Off => {
                return Ok(src);
            }
            ReplayGainMode::Track => false,
            ReplayGainMode::Album => true,
            ReplayGainMode::Auto => {
                let same_album = |i: Option<usize>| {
                    i.and_then(|i| self.queue.items.get(i))
                        .is_some_and(|n| n.album_id.is_some() && n.album_id == item.album_id)
                };
                !self.queue.shuffle
                    && (same_album(self.queue.before(index)) || same_album(self.queue.after(index)))
            }
        };
        let g = item.gain;
        let (gain, peak) = match (use_album, g.album_gain) {
            (true, Some(a)) => (Some(a), g.album_peak),
            _ => (g.track_gain, g.track_peak),
        };
        let mut db = gain.map_or(rg.untagged_db, |v| v + rg.preamp_db);
        if rg.prevent_clipping
            && let Some(p) = peak.filter(|p| *p > 0.0)
        {
            db = db.min(-20.0 * p.log10());
        }
        src.gain = 10f64.powf(db / 20.0);
        src.info.replay_gain_db = Some(db);
        Ok(src)
    }

    /// Opens (or reuses) an output for `src`. A DSD source the output cannot take as DSD is
    /// reopened as PCM (converted), and the output opened for that.
    fn prepare_output(&mut self, src: Source, flush: bool) -> Result<Source> {
        if src.format != SampleFormat::Dsd {
            self.ensure_stream(src.request(), flush)?;
            return Ok(src);
        }
        match self.ensure_stream(src.request(), flush) {
            Ok(()) if self.packer.is_some() => {
                // DSD bits pass untouched: no ReplayGain.
                let mut src = src;
                src.gain = 1.0;
                src.info.replay_gain_db = None;
                return Ok(src);
            }
            Ok(()) | Err(Error::DsdUnsupported) => self.dsd_unsupported = true,
            Err(e) => return Err(e),
        }
        let pcm = self.open(&src.item, src.index, true)?;
        self.ensure_stream(pcm.request(), flush)?;
        Ok(pcm)
    }

    /// Makes sure an output fitting `request` is open and empty.
    fn ensure_stream(&mut self, request: StreamRequest, flush: bool) -> Result<()> {
        let rate = request.rate;
        let reuse = self.stream.as_ref().is_some_and(|s| s.fits(request));
        if reuse {
            if flush && let Some(s) = self.stream.as_mut() {
                s.flush();
            }
        } else {
            self.stream = None;
            let mut stream = Stream::open(self.backend.as_ref(), request, self.volume, &self.tap)?;
            let warnings = stream.install_dsp(&self.dsp, &mut self.irs);
            self.stream = Some(stream);
            self.warn(warnings);
        }
        if let Some(s) = self.stream.as_ref() {
            s.set_draining(false);
        }
        self.pending.clear();
        self.resampled_in = 0;
        self.resampled_out = 0;
        self.incoming = None;
        self.xf_buf.clear();
        let stream = self.stream.as_ref().ok_or(Error::Stopped)?;
        self.packer = if request.dsd {
            DsdPacker::new(stream.format, stream.channels)
        } else {
            None
        };
        self.resampler = if stream.rate != rate && !request.dsd {
            Some(Resampler::new(rate, stream.rate, stream.channels)?)
        } else {
            None
        };
        Ok(())
    }

    fn warn(&self, warnings: Vec<String>) {
        for message in warnings {
            (self.emit)(Event::Error {
                track_id: None,
                message,
            });
        }
    }

    fn stop_output(&mut self) {
        if let Some(c) = self.cast.as_mut() {
            c.stop();
        }
        self.cast_clock = None;
        self.stream = None;
        self.incoming = None;
        self.xf_buf.clear();
        self.source = None;
        self.reopen_with = None;
        self.resampler = None;
        self.pending.clear();
        self.ending = false;
        self.status = Status::Stopped;
        if let Some(seg) = self.segments.front_mut() {
            seg.offset_ms = 0;
            seg.start = 0;
        }
        self.publish();
    }

    /// Decodes into the ring until it is full or the source is exhausted.
    fn fill(&mut self) {
        loop {
            let Some(stream) = self.stream.as_mut() else {
                return;
            };
            if !self.pending.is_empty() {
                let n = stream.push(&self.pending);
                self.pending.drain(..n);
                if !self.pending.is_empty() {
                    return;
                }
            }
            if self.reopen_with.is_some() || self.ending {
                stream.set_draining(true);
                return;
            }
            if stream.space_frames() < stream.rate as usize / 50 {
                return;
            }
            let (out_rate, out_ch) = (stream.rate, stream.channels);
            let fade_start = self.fade_start();
            let Some(src) = self.source.as_mut() else {
                return;
            };
            match src.dec.next_chunk() {
                Ok(Some(chunk)) => {
                    let before = src.decoded;
                    src.decoded += chunk.frames(src.channels) as u64;
                    let after = src.decoded;
                    match (chunk, self.packer.as_mut()) {
                        (Chunk::Dsd(bytes), Some(packer)) => {
                            self.f64_buf.clear();
                            packer.pack(bytes, &mut self.f64_buf);
                        }
                        (chunk, _) => {
                            to_f64(chunk, src.format, &mut self.f64_buf);
                            if src.gain != 1.0 {
                                self.f64_buf.iter_mut().for_each(|v| *v *= src.gain);
                            }
                        }
                    }
                    let channels = src.channels;
                    let mut buf = std::mem::take(&mut self.f64_buf);
                    let mut split = 0;
                    if let Some((at, total)) = fade_start
                        && after > at
                    {
                        // This chunk reaches the fade: up to its start the track plays alone.
                        split = (at.saturating_sub(before) as usize * usize::from(channels))
                            .min(buf.len());
                        self.emit_samples(&buf[..split], channels, out_ch);
                        self.start_crossfade(total - before.max(at));
                    }
                    if self.incoming.is_some() {
                        self.mix_incoming(&mut buf[split..]);
                    }
                    self.emit_samples(&buf[split..], channels, out_ch);
                    self.f64_buf = buf;
                }
                Ok(None) => self.source_ended(out_rate, out_ch),
                Err(e) => {
                    (self.emit)(Event::Error {
                        track_id: Some(src.item.track_id),
                        message: e.to_string(),
                    });
                    self.source_ended(out_rate, out_ch);
                }
            }
        }
    }

    /// Remixes and resamples decoded samples into `pending`.
    fn emit_samples(&mut self, samples: &[f64], channels: u16, out_ch: u16) {
        remix(samples, channels, out_ch, &mut self.remix_buf);
        match self.resampler.as_mut() {
            Some(r) => {
                let before = self.pending.len();
                if let Err(e) = r.process(&self.remix_buf, &mut self.pending) {
                    (self.emit)(Event::Error {
                        track_id: None,
                        message: e.to_string(),
                    });
                }
                self.resampled_in += (self.remix_buf.len() / out_ch.max(1) as usize) as u64;
                self.resampled_out +=
                    ((self.pending.len() - before) / out_ch.max(1) as usize) as u64;
            }
            None => self.pending.extend_from_slice(&self.remix_buf),
        }
    }

    /// Where the current track's fade-out would start, and its length, if a crossfade is still
    /// to be considered.
    fn fade_start(&self) -> Option<(u64, u64)> {
        if self.crossfade_s <= 0.0 || self.incoming.is_some() || self.packer.is_some() {
            return None;
        }
        let src = self.source.as_ref().filter(|s| !s.fade_tried)?;
        let total = src.dec.spec().total_frames?;
        let fade = ((self.crossfade_s * f64::from(src.rate)) as u64).min(total / 3);
        (fade > 0).then_some((total - fade, total))
    }

    /// Opens the next entry to fade in over the current track's last `remaining` frames, if it
    /// qualifies: from another album (albums stay gapless) and with the same rate and channels
    /// (both are mixed before the shared resampler).
    fn start_crossfade(&mut self, remaining: u64) {
        if let Some(src) = self.source.as_mut() {
            src.fade_tried = true;
        }
        let Some(src) = self.source.as_ref() else {
            return;
        };
        if remaining == 0 {
            return;
        }
        let Some(next) = self.queue.after(src.index).filter(|n| *n != src.index) else {
            return;
        };
        let Some(item) = self.queue.items.get(next).cloned() else {
            return;
        };
        if item.album_id.is_some() && item.album_id == src.item.album_id {
            return;
        }
        let Ok(incoming) = self.open(&item, next, true) else {
            return;
        };
        if (incoming.rate, incoming.channels) != (src.rate, src.channels)
            || incoming
                .dec
                .spec()
                .total_frames
                .is_some_and(|t| t < 2 * remaining)
        {
            return;
        }
        // The incoming track starts (for position and play counting) where the fade starts.
        let (pushed, rate, ch) = self
            .stream
            .as_ref()
            .map(|s| (s.pushed, s.rate, s.channels))
            .unwrap_or((0, src.rate, src.channels));
        let pending_frames = (self.pending.len() / usize::from(ch.max(1))) as u64;
        self.segments.push_back(Segment {
            start: pushed + pending_frames,
            index: incoming.index,
            track_id: incoming.item.track_id,
            offset_ms: 0,
            duration_ms: incoming.duration_ms,
            rate,
            info: incoming.info.clone(),
        });
        self.xf_buf.clear();
        self.xf_pos = 0;
        self.xf_len = remaining;
        self.incoming = Some(incoming);
    }

    /// Mixes the incoming track into `out` (the outgoing one) with equal-power curves.
    fn mix_incoming(&mut self, out: &mut [f64]) {
        let Some(inc) = self.incoming.as_mut() else {
            return;
        };
        let ch = usize::from(inc.channels.max(1));
        let need = out.len();
        let mut chunk_buf = Vec::new();
        while self.xf_buf.len() < need {
            match inc.dec.next_chunk() {
                Ok(Some(chunk)) => {
                    inc.decoded += chunk.frames(inc.channels) as u64;
                    to_f64(chunk, inc.format, &mut chunk_buf);
                    if inc.gain != 1.0 {
                        chunk_buf.iter_mut().for_each(|v| *v *= inc.gain);
                    }
                    self.xf_buf.extend_from_slice(&chunk_buf);
                }
                // A short or failing incoming track fades in from silence.
                _ => self.xf_buf.resize(need, 0.0),
            }
        }
        let len = self.xf_len.max(1) as f64;
        for (f, (out, inc)) in out
            .chunks_exact_mut(ch)
            .zip(self.xf_buf.chunks_exact(ch))
            .enumerate()
        {
            let t = ((self.xf_pos + f as u64) as f64 + 0.5) / len;
            let (fade_in, fade_out) = (t.min(1.0) * std::f64::consts::FRAC_PI_2).sin_cos();
            for (o, i) in out.iter_mut().zip(inc) {
                *o = *o * fade_out + i * fade_in;
            }
        }
        self.xf_pos += (need / ch) as u64;
        self.xf_buf.drain(..need);
    }

    /// The decoder hit the end: chain the next entry gaplessly, or wait to reopen, or end.
    fn source_ended(&mut self, out_rate: u32, out_ch: u16) {
        let Some(src) = self.source.take() else {
            return;
        };
        if let Some(incoming) = self.incoming.take() {
            // The fade is complete: the incoming track carries on, after what it decoded ahead.
            let rest = std::mem::take(&mut self.xf_buf);
            self.emit_samples(&rest, incoming.channels, out_ch);
            self.source = Some(incoming);
            return;
        }
        let next = self.queue.after(src.index);
        let mut next_src = None;
        if let Some(mut n) = next {
            let mut tries = 0;
            while tries < self.queue.items.len() {
                let Some(item) = self.queue.items.get(n).cloned() else {
                    break;
                };
                match self.open(&item, n, self.dsd_unsupported) {
                    Ok(s) => {
                        next_src = Some(s);
                        break;
                    }
                    Err(e) => {
                        (self.emit)(Event::Error {
                            track_id: Some(item.track_id),
                            message: e.to_string(),
                        });
                        tries += 1;
                        match self.queue.after(n) {
                            Some(m) if m != n => n = m,
                            _ => break,
                        }
                    }
                }
            }
        }
        let same_format = next_src.as_ref().is_some_and(|n| {
            self.stream.as_ref().is_some_and(|s| s.fits(n.request()))
                && (n.rate, n.channels) == (src.rate, src.channels)
        });
        if !same_format && let Some(r) = self.resampler.as_mut() {
            // Close the resampled stream exactly: total out = total in × ratio.
            let expected = Some(self.resampled_in * r.to as u64 / r.from as u64);
            let _ = r.flush(&mut self.pending, expected, self.resampled_out);
        }
        match next_src {
            Some(n) if same_format => {
                let stream = self
                    .stream
                    .as_ref()
                    .map(|s| (s.pushed, s.rate))
                    .unwrap_or((0, out_rate));
                let pending_frames = (self.pending.len() / out_ch.max(1) as usize) as u64;
                self.segments.push_back(Segment {
                    start: stream.0 + pending_frames,
                    index: n.index,
                    track_id: n.item.track_id,
                    offset_ms: 0,
                    duration_ms: n.duration_ms,
                    rate: stream.1,
                    info: n.info.clone(),
                });
                self.source = Some(n);
            }
            Some(n) => self.reopen_with = Some(n),
            None => self.ending = true,
        }
    }

    fn bookkeeping(&mut self) {
        if self.cast.is_some() {
            self.cast_bookkeeping();
            return;
        }
        let Some(stream) = self.stream.as_ref() else {
            return;
        };
        if let Some(e) = stream.take_error() {
            (self.emit)(Event::Error {
                track_id: self.segments.front().map(|s| s.track_id),
                message: e,
            });
        }
        let played = stream.played();
        let pushed = stream.pushed + (self.pending.len() / stream.channels.max(1) as usize) as u64;
        let mut changed = false;
        while self.segments.len() > 1 && played >= self.segments[1].start {
            self.finish_current(true);
            self.segments.pop_front();
            self.queue.current = self.segments.front().map(|s| s.index);
            changed = true;
        }
        let all_heard = played >= pushed && self.pending.is_empty();
        if all_heard && self.reopen_with.is_some() {
            self.finish_current(true);
            let next = self.reopen_with.take();
            if let Some(n) = next {
                self.stream = None;
                let track_id = n.item.track_id;
                match self.prepare_output(n, false) {
                    Ok(n) => {
                        let rate = self.stream.as_ref().map(|s| s.rate).unwrap_or(n.rate);
                        self.segments.clear();
                        self.segments.push_back(Segment {
                            start: 0,
                            index: n.index,
                            track_id: n.item.track_id,
                            offset_ms: 0,
                            duration_ms: n.duration_ms,
                            rate,
                            info: n.info.clone(),
                        });
                        self.queue.current = Some(n.index);
                        self.source = Some(n);
                        if let Some(s) = &self.stream {
                            s.set_paused(self.status == Status::Paused);
                        }
                    }
                    Err(e) => {
                        (self.emit)(Event::Error {
                            track_id: Some(track_id),
                            message: e.to_string(),
                        });
                        self.stop_output();
                        return;
                    }
                }
            }
            changed = true;
        } else if all_heard && self.ending && self.segments.len() <= 1 {
            self.finish_current(true);
            self.stop_output();
            return;
        }
        if changed {
            self.publish();
        }
        if self.status == Status::Playing && self.last_position.elapsed() >= POSITION_EVERY {
            self.last_position = Instant::now();
            let position_ms = self.position_ms();
            if let Ok(mut s) = self.state.lock() {
                s.position_ms = position_ms;
            }
            if let Some(seg) = self.segments.front() {
                (self.emit)(Event::Position {
                    track_id: seg.track_id,
                    position_ms,
                });
            }
        }
    }

    /// After queue edits: if audio for the wrong next entry is already queued, restart cleanly
    /// at the current position.
    fn resync_after_queue_change(&mut self) {
        let Some(front) = self.segments.front().cloned() else {
            self.publish();
            return;
        };
        let Some(current) = self.queue.current else {
            self.stop_output();
            return;
        };
        let expected_next = self
            .queue
            .after(current)
            .and_then(|i| self.queue.items.get(i));
        let prepared_next = self
            .segments
            .get(1)
            .map(|s| s.track_id)
            .or(self.reopen_with.as_ref().map(|s| s.item.track_id))
            .or_else(|| {
                self.source
                    .as_ref()
                    .filter(|s| s.item.track_id != front.track_id)
                    .map(|s| s.item.track_id)
            });
        let stale = match prepared_next {
            Some(id) => expected_next.map(|i| i.track_id) != Some(id),
            None => self.ending && expected_next.is_some(),
        };
        if stale && self.stream.is_some() {
            let pos = self.position_ms();
            self.start_at(current, pos);
        } else {
            // Indices may have shifted; keep segment indices in step.
            if let Some(seg) = self.segments.front_mut() {
                seg.index = current;
            }
            if let (Some(seg), Some(i)) = (self.segments.get_mut(1), self.queue.after(current)) {
                seg.index = i;
            }
            if let Some(src) = self.source.as_mut() {
                src.index = if src.item.track_id == front.track_id {
                    current
                } else {
                    self.queue.after(current).unwrap_or(current)
                };
            }
            if let Some(inc) = self.incoming.as_mut() {
                inc.index = self.queue.after(current).unwrap_or(inc.index);
            }
            self.publish();
        }
    }

    fn handle(&mut self, cmd: Cmd) {
        match cmd {
            Cmd::SetQueue { items, start, play } => {
                if self.stream.is_some() {
                    self.finish_current(false);
                }
                self.queue.set(items, start);
                self.segments.clear();
                if play && let Some(i) = self.queue.current {
                    self.status = Status::Playing;
                    self.start_at(i, 0);
                } else {
                    self.stop_output();
                }
            }
            Cmd::Play => match self.status {
                Status::Paused => {
                    self.status = Status::Playing;
                    self.apply_paused(false);
                    self.publish();
                }
                Status::Stopped => {
                    if let Some(i) = self.queue.current {
                        self.status = Status::Playing;
                        self.start_at(i, 0);
                    }
                }
                Status::Playing => {}
            },
            Cmd::Pause => {
                if self.status == Status::Playing {
                    self.status = Status::Paused;
                    self.apply_paused(true);
                    self.publish();
                }
            }
            Cmd::Toggle => {
                let next = if self.status == Status::Playing {
                    Cmd::Pause
                } else {
                    Cmd::Play
                };
                self.handle(next);
            }
            Cmd::Stop => {
                self.finish_current(false);
                self.stop_output();
            }
            Cmd::Next => {
                let Some(cur) = self.queue.current else {
                    return;
                };
                self.finish_current(false);
                // Skipping moves on even with Repeat One.
                let next = if cur + 1 < self.queue.items.len() {
                    Some(cur + 1)
                } else if self.queue.repeat != Repeat::Off {
                    Some(0)
                } else {
                    None
                };
                match next {
                    Some(n) => self.start_at(n, 0),
                    None => {
                        self.queue.current = Some(cur);
                        self.stop_output();
                    }
                }
            }
            Cmd::Previous => {
                let Some(cur) = self.queue.current else {
                    return;
                };
                if self.position_ms() > 3000 || self.queue.before(cur).is_none() {
                    self.start_at(cur, 0);
                } else if let Some(prev) = self.queue.before(cur) {
                    self.finish_current(false);
                    self.start_at(prev, 0);
                }
            }
            Cmd::PlayIndex(i) => {
                if i < self.queue.items.len() {
                    self.finish_current(false);
                    if self.status == Status::Paused {
                        self.status = Status::Playing;
                    }
                    self.status = Status::Playing;
                    self.start_at(i, 0);
                }
            }
            Cmd::Seek(ms) => {
                if let Some(seg) = self.segments.front().cloned() {
                    let ms = ms.min(seg.duration_ms.saturating_sub(1));
                    if self.cast.is_some() && self.status != Status::Stopped {
                        if let Some(front) = self.segments.front_mut() {
                            front.offset_ms = ms;
                        }
                        self.cast_clock = None;
                        if let Some(c) = self.cast.as_mut() {
                            c.seek(ms);
                        }
                        self.publish();
                    } else {
                        self.start_at(seg.index, ms);
                    }
                }
            }
            Cmd::Volume(v) if self.cast.is_some() => {
                self.cast_volume = v;
                if let Some(c) = self.cast.as_mut() {
                    c.set_volume(v);
                }
                self.publish();
            }
            Cmd::Volume(v) => {
                self.volume = v;
                if let Some(s) = &self.stream {
                    s.set_volume(v);
                }
                self.publish();
            }
            Cmd::InsertNext(items) => {
                self.queue.insert_next(items);
                self.resync_after_queue_change();
            }
            Cmd::Append(items) => {
                self.queue.append(items);
                self.resync_after_queue_change();
            }
            Cmd::Remove(i) => {
                let was_current = self.queue.remove(i);
                if was_current {
                    self.finish_current(false);
                    match (self.queue.current, self.status) {
                        (Some(c), Status::Playing | Status::Paused) => self.start_at(c, 0),
                        _ => self.stop_output(),
                    }
                } else {
                    self.resync_after_queue_change();
                }
            }
            Cmd::Move(from, to) => {
                self.queue.move_item(from, to);
                self.resync_after_queue_change();
            }
            Cmd::ClearUpcoming => {
                self.queue.clear_upcoming();
                self.resync_after_queue_change();
            }
            Cmd::Repeat(r) => {
                self.queue.repeat = r;
                self.resync_after_queue_change();
            }
            Cmd::Shuffle(on) => {
                self.queue.set_shuffle(on);
                self.resync_after_queue_change();
            }
            Cmd::SetOutput(backend) if self.cast.is_some() => {
                // Used when casting stops.
                self.backend = backend;
                self.dsd_unsupported = false;
                self.publish();
            }
            Cmd::SetOutput(backend) => {
                let resume = self
                    .segments
                    .front()
                    .map(|seg| (seg.index, self.position_ms()));
                self.stream = None;
                self.backend = backend;
                self.dsd_unsupported = false;
                match (resume, self.status) {
                    (Some((index, ms)), Status::Playing | Status::Paused) => {
                        self.start_at(index, ms);
                    }
                    _ => self.publish(),
                }
            }
            Cmd::SetReplayGain(settings) if self.cast.is_some() => {
                self.replay_gain = settings;
            }
            Cmd::SetReplayGain(settings) => {
                self.replay_gain = settings;
                // Gains are applied while decoding, ahead of the speakers: restart in place.
                match (self.segments.front().cloned(), self.status) {
                    (Some(seg), Status::Playing | Status::Paused) => {
                        let at = self.position_ms();
                        self.start_at(seg.index, at);
                    }
                    _ => self.publish(),
                }
            }
            Cmd::SetCrossfade(seconds) => {
                self.crossfade_s = seconds.clamp(0.0, 12.0);
            }
            Cmd::SetDsp(settings) => {
                self.dsp = *settings;
                let (dsp, irs) = (&self.dsp, &mut self.irs);
                if let Some(warnings) = self.stream.as_mut().map(|s| s.install_dsp(dsp, irs)) {
                    self.warn(warnings);
                }
                self.publish();
            }
            Cmd::Cast { target, volume } => self.switch_cast(target, volume),
            Cmd::CastProgress {
                track_id,
                position_ms,
                playback,
            } => self.cast_progress(track_id, position_ms, playback),
            Cmd::CastEnded { track_id } => self.cast_ended(track_id),
            Cmd::CastVolume(v) => {
                if self.cast.is_some() {
                    self.cast_volume = v.clamp(0.0, 1.0);
                    self.publish();
                }
            }
            Cmd::Quit => {}
        }
    }
}
