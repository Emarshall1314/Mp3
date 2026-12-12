//! AcoustID: which recordings (and so releases) an album's songs are, from Chromaprint
//! fingerprints computed on the device. Only the fingerprint and the duration are sent, never
//! audio. The API crate computes fingerprints and makes the requests (AcoustID allows three a
//! second); this module builds the queries and reads the answers.

use std::collections::BTreeMap;

use serde::Deserialize;

pub const BASE: &str = "https://api.acoustid.org/v2/lookup";
/// Answers below this score are ignored.
pub const MIN_SCORE: f64 = 0.5;
/// Seconds of audio fingerprinted from the start of each song (as `fpcalc` does).
pub const SECONDS: u32 = 120;
/// Songs fingerprinted per album: enough to agree on a release without decoding everything.
pub const SONGS_PER_ALBUM: usize = 3;

/// Chromaprint's text form of a compressed fingerprint: URL-safe base64 without padding.
pub fn encode(compressed: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(compressed.len().div_ceil(3) * 4);
    for chunk in compressed.chunks(3) {
        let b = [
            chunk[0],
            chunk.get(1).copied().unwrap_or(0),
            chunk.get(2).copied().unwrap_or(0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        let chars = chunk.len() + 1;
        for i in 0..chars {
            out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// The lookup for one song. `client` is the application's AcoustID key.
pub fn lookup_url(client: &str, duration_secs: u64, fingerprint: &str) -> String {
    format!(
        "{BASE}?format=json&client={client}&meta=recordings+releaseids&duration={duration_secs}&fingerprint={fingerprint}"
    )
}

#[derive(Debug, Deserialize)]
struct Answer {
    status: String,
    #[serde(default)]
    results: Vec<Result_>,
    #[serde(default)]
    error: Option<ErrorBody>,
}

#[derive(Debug, Deserialize)]
struct ErrorBody {
    #[serde(default)]
    message: String,
}

#[derive(Debug, Deserialize)]
struct Result_ {
    id: String,
    score: f64,
    #[serde(default)]
    recordings: Vec<Recording>,
}

#[derive(Debug, Deserialize)]
struct Recording {
    id: String,
    #[serde(default)]
    releases: Vec<ReleaseRef>,
}

#[derive(Debug, Deserialize)]
struct ReleaseRef {
    id: String,
}

/// One song's identification.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SongMatch {
    /// The AcoustID track id of the best result.
    pub acoustid: String,
    pub score: f64,
    pub recordings: Vec<String>,
    pub releases: Vec<String>,
}

/// Reads a lookup answer. `Ok(None)`: no result good enough. An error answer (bad key, rate
/// limit) is an `Err` with AcoustID's message.
pub fn parse(body: &str) -> Result<Option<SongMatch>, String> {
    let a: Answer = serde_json::from_str(body).map_err(|e| format!("AcoustID answer: {e}"))?;
    if a.status != "ok" {
        return Err(a
            .error
            .map(|e| format!("AcoustID: {}", e.message))
            .unwrap_or_else(|| "AcoustID refused the request".to_owned()));
    }
    let Some(best) = a
        .results
        .into_iter()
        .filter(|r| r.score >= MIN_SCORE)
        .max_by(|x, y| x.score.total_cmp(&y.score))
    else {
        return Ok(None);
    };
    let mut releases = Vec::new();
    for r in &best.recordings {
        for rel in &r.releases {
            if !releases.contains(&rel.id) {
                releases.push(rel.id.clone());
            }
        }
    }
    Ok(Some(SongMatch {
        acoustid: best.id,
        score: best.score,
        recordings: best.recordings.into_iter().map(|r| r.id).collect(),
        releases,
    }))
}

/// Releases that most of the album's identified songs appear on, best first (at most `n`):
/// candidates for MusicBrainz to score.
pub fn releases(songs: &[SongMatch], n: usize) -> Vec<String> {
    let mut votes: BTreeMap<&str, usize> = BTreeMap::new();
    for s in songs {
        for r in &s.releases {
            *votes.entry(r.as_str()).or_default() += 1;
        }
    }
    // More than half of the songs.
    let need = songs.len() / 2 + 1;
    let mut ranked: Vec<(&str, usize)> = votes.into_iter().filter(|(_, v)| *v >= need).collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    ranked
        .into_iter()
        .take(n)
        .map(|(r, _)| r.to_owned())
        .collect()
}

/// Which songs to fingerprint: the first, the middle and the last (up to `SONGS_PER_ALBUM`).
pub fn pick(count: usize) -> Vec<usize> {
    let mut idx = vec![0, count / 2, count.saturating_sub(1)];
    idx.retain(|&i| i < count);
    idx.dedup();
    idx.truncate(SONGS_PER_ALBUM);
    idx
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_like_chromaprint() {
        // RFC 4648 vectors, URL-safe alphabet, no padding.
        assert_eq!(encode(b""), "");
        assert_eq!(encode(b"f"), "Zg");
        assert_eq!(encode(b"fo"), "Zm8");
        assert_eq!(encode(b"foo"), "Zm9v");
        assert_eq!(encode(b"foobar"), "Zm9vYmFy");
        assert_eq!(encode(&[0xfb, 0xff]), "-_8");
    }

    #[test]
    fn picks_first_middle_last() {
        assert_eq!(pick(0), Vec::<usize>::new());
        assert_eq!(pick(1), vec![0]);
        assert_eq!(pick(2), vec![0, 1]);
        assert_eq!(pick(9), vec![0, 4, 8]);
    }
}
