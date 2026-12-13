//! A queue entry as a 16-bit stereo WAV byte stream, for Cast devices that can't play its file
//! as it is (ALAC, WavPack, APE, DSD, CUE tracks, very high sample rates). The stream can start
//! at any byte, so a device's HTTP range requests (its way of seeking) work.

use std::io::{self, Read};

use cadenza_decode::{Bounded, Decoder, DsdToPcm, SampleFormat};

use crate::convert::{Resampler, remix, to_f64};
use crate::{QueueItem, Result};

const HEADER: u64 = 44;
const CHANNELS: u16 = 2;
const FRAME_BYTES: u64 = 4;

/// The sample rate a stream at `rate` is sent at: unchanged up to 48 kHz, else 44.1 or 48 kHz.
pub fn cast_rate(rate: u32) -> u32 {
    match rate {
        0..=48_000 => rate.max(8_000),
        r if r % 44_100 == 0 => 44_100,
        _ => 48_000,
    }
}

pub struct WavStream {
    dec: Box<dyn Decoder>,
    format: SampleFormat,
    in_rate: u32,
    in_channels: u16,
    out_rate: u32,
    /// Output frames in the whole stream, when the file says how long it is.
    total_frames: Option<u64>,
    resampler: Option<Resampler>,
    /// Absolute byte position of the next byte `read` returns.
    pos: u64,
    /// Output frames produced since the last seek, and where that seek landed.
    produced: u64,
    start_frame: u64,
    /// Bytes ready to hand out, and how many of them were already handed out.
    buf: Vec<u8>,
    buf_at: usize,
    /// Bytes still to drop from the next output (a seek to the middle of a frame).
    skip: usize,
    ended: bool,
    f64_buf: Vec<f64>,
    remix_buf: Vec<f64>,
    rs_buf: Vec<f64>,
    seed: u64,
}

impl std::fmt::Debug for WavStream {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WavStream")
            .field("out_rate", &self.out_rate)
            .field("total_frames", &self.total_frames)
            .finish_non_exhaustive()
    }
}

impl WavStream {
    pub fn open(item: &QueueItem) -> Result<Self> {
        let mut dec = cadenza_decode::open(&item.path)?;
        if item.start_frame.is_some() || item.end_frame.is_some() {
            dec = Box::new(Bounded::new(
                dec,
                item.start_frame.unwrap_or(0),
                item.end_frame,
            )?);
        }
        if dec.spec().format == SampleFormat::Dsd {
            dec = Box::new(DsdToPcm::new(dec)?);
        }
        let spec = dec.spec().clone();
        let out_rate = cast_rate(spec.sample_rate);
        let total_frames = spec
            .total_frames
            .map(|f| f * out_rate as u64 / spec.sample_rate.max(1) as u64);
        let mut me = Self {
            dec,
            format: spec.format,
            in_rate: spec.sample_rate,
            in_channels: spec.channels,
            out_rate,
            total_frames,
            resampler: None,
            pos: 0,
            produced: 0,
            start_frame: 0,
            buf: Vec::new(),
            buf_at: 0,
            skip: 0,
            ended: false,
            f64_buf: Vec::new(),
            remix_buf: Vec::new(),
            rs_buf: Vec::new(),
            seed: 0x9E37_79B9_7F4A_7C15,
        };
        me.reset_resampler()?;
        Ok(me)
    }

    fn reset_resampler(&mut self) -> Result<()> {
        self.resampler = if self.out_rate != self.in_rate {
            Some(Resampler::new(self.in_rate, self.out_rate, CHANNELS)?)
        } else {
            None
        };
        Ok(())
    }

    /// The whole stream's length in bytes, when known.
    pub fn len(&self) -> Option<u64> {
        self.total_frames.map(|f| HEADER + f * FRAME_BYTES)
    }

    pub fn is_empty(&self) -> bool {
        self.total_frames == Some(0)
    }

    pub fn sample_rate(&self) -> u32 {
        self.out_rate
    }

    fn header(&self) -> [u8; HEADER as usize] {
        // Unknown length: the largest sizes WAV allows, which players read as "until the end".
        let data = self.total_frames.map_or(u32::MAX - HEADER as u32, |f| {
            (f * FRAME_BYTES).min(u64::from(u32::MAX) - HEADER) as u32
        });
        let mut h = [0u8; HEADER as usize];
        h[0..4].copy_from_slice(b"RIFF");
        h[4..8].copy_from_slice(&data.saturating_add(36).to_le_bytes());
        h[8..12].copy_from_slice(b"WAVE");
        h[12..16].copy_from_slice(b"fmt ");
        h[16..20].copy_from_slice(&16u32.to_le_bytes());
        h[20..22].copy_from_slice(&1u16.to_le_bytes());
        h[22..24].copy_from_slice(&CHANNELS.to_le_bytes());
        h[24..28].copy_from_slice(&self.out_rate.to_le_bytes());
        h[28..32].copy_from_slice(&(self.out_rate * FRAME_BYTES as u32).to_le_bytes());
        h[32..34].copy_from_slice(&(FRAME_BYTES as u16).to_le_bytes());
        h[34..36].copy_from_slice(&16u16.to_le_bytes());
        h[36..40].copy_from_slice(b"data");
        h[40..44].copy_from_slice(&data.to_le_bytes());
        h
    }

    /// Makes the next `read` start at byte `at` of the stream.
    pub fn seek(&mut self, at: u64) -> Result<()> {
        self.pos = at;
        self.buf.clear();
        self.buf_at = 0;
        self.ended = false;
        let data = at.saturating_sub(HEADER);
        let frame = data / FRAME_BYTES;
        self.skip = (data % FRAME_BYTES) as usize;
        let in_frame = frame * self.in_rate as u64 / self.out_rate.max(1) as u64;
        let reached = self.dec.seek(in_frame)?;
        self.start_frame = reached * self.out_rate as u64 / self.in_rate.max(1) as u64;
        self.produced = 0;
        self.reset_resampler()?;
        Ok(())
    }

    /// Decodes the next stretch into `buf`; false at the end.
    fn refill(&mut self) -> io::Result<bool> {
        self.buf.clear();
        self.buf_at = 0;
        let limit = self
            .total_frames
            .map(|t| t.saturating_sub(self.start_frame));
        while self.buf.is_empty() && !self.ended {
            let chunk = self.dec.next_chunk().map_err(io::Error::other)?;
            self.rs_buf.clear();
            match chunk {
                Some(chunk) => {
                    to_f64(chunk, self.format, &mut self.f64_buf);
                    remix(
                        &self.f64_buf,
                        self.in_channels,
                        CHANNELS,
                        &mut self.remix_buf,
                    );
                    match self.resampler.as_mut() {
                        Some(r) => r
                            .process(&self.remix_buf, &mut self.rs_buf)
                            .map_err(io::Error::other)?,
                        None => self.rs_buf.extend_from_slice(&self.remix_buf),
                    }
                }
                None => {
                    self.ended = true;
                    if let Some(r) = self.resampler.as_mut() {
                        r.flush(&mut self.rs_buf, limit, self.produced)
                            .map_err(io::Error::other)?;
                    }
                    // Exactly the length the header promised.
                    if let Some(limit) = limit {
                        let have = self.produced + (self.rs_buf.len() / 2) as u64;
                        let missing = limit.saturating_sub(have) as usize;
                        self.rs_buf.extend(std::iter::repeat_n(0.0, missing * 2));
                    }
                }
            }
            let mut frames = (self.rs_buf.len() / 2) as u64;
            if let Some(limit) = limit {
                frames = frames.min(limit.saturating_sub(self.produced));
            }
            self.produced += frames;
            let samples = &self.rs_buf[..frames as usize * 2];
            self.buf.reserve(samples.len() * 2);
            // Samples already on the 16-bit grid pass unchanged; anything else gets TPDF dither.
            let exact = self.resampler.is_none()
                && matches!(self.format, SampleFormat::Int(b) if b <= 16)
                && self.in_channels <= 2;
            for &v in samples {
                let d = if exact {
                    0.0
                } else {
                    (rand(&mut self.seed) - rand(&mut self.seed)) / 32768.0
                };
                let q = ((v + d) * 32768.0).round().clamp(-32768.0, 32767.0) as i16;
                self.buf.extend_from_slice(&q.to_le_bytes());
            }
            let skip = self.skip.min(self.buf.len());
            self.buf_at = skip;
            self.skip -= skip;
            if self.buf_at >= self.buf.len() {
                self.buf.clear();
                self.buf_at = 0;
            }
        }
        Ok(!self.buf.is_empty())
    }
}

/// xorshift64: 0 to 1.
fn rand(seed: &mut u64) -> f64 {
    *seed ^= *seed << 13;
    *seed ^= *seed >> 7;
    *seed ^= *seed << 17;
    (*seed >> 11) as f64 / (1u64 << 53) as f64
}

impl Read for WavStream {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if out.is_empty() {
            return Ok(0);
        }
        if self.pos < HEADER {
            let h = self.header();
            let from = self.pos as usize;
            let n = out.len().min(h.len() - from);
            out[..n].copy_from_slice(&h[from..from + n]);
            self.pos += n as u64;
            return Ok(n);
        }
        if self.buf_at >= self.buf.len() && !self.refill()? {
            return Ok(0);
        }
        let n = out.len().min(self.buf.len() - self.buf_at);
        out[..n].copy_from_slice(&self.buf[self.buf_at..self.buf_at + n]);
        self.buf_at += n;
        self.pos += n as u64;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_for_cast() {
        assert_eq!(cast_rate(44_100), 44_100);
        assert_eq!(cast_rate(48_000), 48_000);
        assert_eq!(cast_rate(96_000), 48_000);
        assert_eq!(cast_rate(88_200), 44_100);
        assert_eq!(cast_rate(176_400), 44_100);
        assert_eq!(cast_rate(192_000), 48_000);
    }
}
