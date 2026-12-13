//! Casting: the engine keeps the queue and drives a Cast device, and a file a device can't play
//! is sent as WAV.

#![allow(clippy::unwrap_used)]

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cadenza_engine::wav::WavStream;
use cadenza_engine::{
    Capture, CastPlayback, CastTarget, Engine, Event, PlayerState, QueueItem, Status,
};

/// A 16-bit stereo WAV of `frames` frames at `rate`, with a ramp so every sample differs.
fn write_wav(path: &Path, rate: u32, frames: u32) -> Vec<u8> {
    let mut data = Vec::new();
    for i in 0..frames {
        let l = ((i * 7) % 60_000) as i32 - 30_000;
        let r = -l / 2;
        data.extend_from_slice(&(l as i16).to_le_bytes());
        data.extend_from_slice(&(r as i16).to_le_bytes());
    }
    let mut f = std::fs::File::create(path).unwrap();
    let len = data.len() as u32;
    f.write_all(b"RIFF").unwrap();
    f.write_all(&(36 + len).to_le_bytes()).unwrap();
    f.write_all(b"WAVEfmt ").unwrap();
    f.write_all(&16u32.to_le_bytes()).unwrap();
    f.write_all(&1u16.to_le_bytes()).unwrap();
    f.write_all(&2u16.to_le_bytes()).unwrap();
    f.write_all(&rate.to_le_bytes()).unwrap();
    f.write_all(&(rate * 4).to_le_bytes()).unwrap();
    f.write_all(&4u16.to_le_bytes()).unwrap();
    f.write_all(&16u16.to_le_bytes()).unwrap();
    f.write_all(b"data").unwrap();
    f.write_all(&len.to_le_bytes()).unwrap();
    f.write_all(&data).unwrap();
    data
}

fn item(track_id: i64, path: PathBuf) -> QueueItem {
    QueueItem {
        track_id,
        path,
        ..Default::default()
    }
}

#[derive(Clone, Default)]
struct Fake(Arc<Mutex<Vec<String>>>);

impl CastTarget for Fake {
    fn load(&mut self, item: &QueueItem, duration_ms: u64, offset_ms: u64, play: bool) {
        self.0.lock().unwrap().push(format!(
            "load {} {duration_ms} {} {play}",
            item.track_id,
            offset_ms / 100
        ));
    }
    fn set_paused(&mut self, paused: bool) {
        self.0.lock().unwrap().push(format!("paused {paused}"));
    }
    fn seek(&mut self, position_ms: u64) {
        self.0.lock().unwrap().push(format!("seek {position_ms}"));
    }
    fn stop(&mut self) {
        self.0.lock().unwrap().push("stop".into());
    }
    fn set_volume(&mut self, volume: f32) {
        self.0.lock().unwrap().push(format!("volume {volume}"));
    }
}

impl Fake {
    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.0.lock().unwrap())
    }
}

fn wait(engine: &Engine, what: &str, cond: impl Fn(&PlayerState) -> bool) -> PlayerState {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        let s = engine.state();
        if cond(&s) {
            return s;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("timed out waiting for {what}: {:?}", engine.state());
}

#[test]
fn the_queue_plays_on_a_cast_device() {
    let dir = tempfile::tempdir().unwrap();
    let (a, b) = (dir.path().join("a.wav"), dir.path().join("b.wav"));
    write_wav(&a, 44_100, 44_100 * 2);
    write_wav(&b, 44_100, 44_100);
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let engine = Engine::new(Box::new(Capture::paced(1.0)), move |e| {
        sink.lock().unwrap().push(e)
    });
    engine.set_queue(vec![item(1, a), item(2, b)], 0, true);
    wait(&engine, "local playback", |s| s.status == Status::Playing);

    let fake = Fake::default();
    engine.set_cast(Some(Box::new(fake.clone())), 0.25);
    let s = wait(&engine, "casting", |s| s.casting);
    assert!(s.stream.is_none(), "the local output closed");
    assert_eq!(s.volume, 0.25, "the device's volume is shown");
    let calls = fake.take();
    assert_eq!(calls.len(), 1, "{calls:?}");
    assert!(calls[0].starts_with("load 1 2000 "), "{calls:?}");
    assert!(calls[0].ends_with(" true"), "{calls:?}");

    // The device's reports move the position; its own pause shows here.
    engine.cast_progress(1, 1200, CastPlayback::Playing);
    wait(&engine, "position", |s| s.position_ms >= 1200);
    engine.cast_progress(7, 0, CastPlayback::Paused);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        engine.state().status,
        Status::Playing,
        "other tracks ignored"
    );
    engine.cast_progress(1, 1300, CastPlayback::Paused);
    wait(&engine, "paused from the device", |s| {
        s.status == Status::Paused && s.position_ms == 1300
    });

    engine.play();
    engine.seek(500);
    engine.set_volume(0.5);
    wait(&engine, "volume", |s| s.volume == 0.5);
    assert_eq!(fake.take(), ["paused false", "seek 500", "volume 0.5"]);

    // The device finishing a track moves the queue on; the last one stops.
    engine.cast_ended(1);
    wait(&engine, "next track", |s| s.track_id == Some(2));
    assert_eq!(fake.take(), ["load 2 1000 0 true"]);
    engine.cast_ended(2);
    wait(&engine, "the end", |s| s.status == Status::Stopped);
    assert_eq!(fake.take(), ["stop"]);
    let finished: Vec<(i64, bool)> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            Event::TrackFinished {
                track_id,
                completed,
                ..
            } => Some((*track_id, *completed)),
            _ => None,
        })
        .collect();
    assert_eq!(finished, [(1, true), (2, true)]);

    // Taking playback back leaves it paused here.
    engine.play_index(0);
    wait(&engine, "playing on the device", |s| {
        s.status == Status::Playing && s.track_id == Some(1)
    });
    engine.cast_progress(1, 900, CastPlayback::Playing);
    engine.set_cast(None, 0.0);
    let s = wait(&engine, "local again", |s| !s.casting);
    assert_eq!(s.status, Status::Paused);
    assert!(s.position_ms >= 900, "{s:?}");
    assert!(s.stream.is_some(), "the output is open again");
    assert_eq!(s.volume, 1.0, "the local volume is back");
}

#[test]
fn wav_stream_passes_16_bit_audio_unchanged_and_seeks_by_byte() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.wav");
    let data = write_wav(&path, 44_100, 10_000);
    let mut s = WavStream::open(&item(1, path.clone())).unwrap();
    assert_eq!(s.len(), Some(44 + data.len() as u64));
    let mut all = Vec::new();
    s.read_to_end(&mut all).unwrap();
    assert_eq!(&all[..4], b"RIFF");
    assert_eq!(&all[44..], &data[..], "bit for bit");

    let at = 44 + 4 * 1234 + 2;
    let mut s = WavStream::open(&item(1, path)).unwrap();
    s.seek(at).unwrap();
    let mut tail = Vec::new();
    s.read_to_end(&mut tail).unwrap();
    assert_eq!(&tail[..], &all[at as usize..]);
}

#[test]
fn wav_stream_brings_high_rates_down_to_the_promised_length() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hi.wav");
    write_wav(&path, 96_000, 96_000);
    let mut s = WavStream::open(&item(1, path)).unwrap();
    assert_eq!(s.sample_rate(), 48_000);
    assert_eq!(s.len(), Some(44 + 48_000 * 4));
    let mut all = Vec::new();
    s.read_to_end(&mut all).unwrap();
    assert_eq!(all.len() as u64, s.len().unwrap());
    assert_eq!(u32::from_le_bytes(all[24..28].try_into().unwrap()), 48_000);
}
