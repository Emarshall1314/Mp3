//! Cover art from the Cover Art Archive for a matched release, checked against the artwork the
//! files already have by a perceptual hash: the same picture, bigger, replaces it; a different
//! picture is only flagged. Nothing is generated or upscaled.

use serde::Deserialize;

use crate::model::{Album, Change, Check, Confidence, Finding, Source};

/// Two pictures whose hashes differ in at most this many of 64 bits are the same picture
/// (re-encoded, resized, slightly cropped).
pub const SAME_PICTURE_BITS: u32 = 10;

/// The size asked for: the archive's 1200 px thumbnail (originals can be scans of 50 MB).
pub const THUMB: &str = "1200";

pub fn release_url(release: &str) -> String {
    format!("https://coverartarchive.org/release/{release}")
}

#[derive(Debug, Deserialize)]
struct Listing {
    #[serde(default)]
    images: Vec<Image>,
}

#[derive(Debug, Deserialize)]
struct Image {
    #[serde(default)]
    front: bool,
    #[serde(default)]
    image: String,
    #[serde(default)]
    thumbnails: std::collections::BTreeMap<String, String>,
}

/// The front cover's URL in a release listing (its 1200 px version when there is one).
pub fn front_url(listing: &str) -> Option<String> {
    let l: Listing = serde_json::from_str(listing).ok()?;
    let front = l.images.into_iter().find(|i| i.front)?;
    let url = front
        .thumbnails
        .get(THUMB)
        .or_else(|| front.thumbnails.get("large"))
        .cloned()
        .unwrap_or(front.image);
    (!url.is_empty()).then(|| url.replacen("http://", "https://", 1))
}

/// Difference hash of a picture already shrunk to 9×8 grey pixels (row by row): one bit per
/// neighbouring pair, set when the left is brighter.
pub fn dhash(grey_9x8: &[u8; 72]) -> u64 {
    let mut h = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            h <<= 1;
            if grey_9x8[y * 9 + x] > grey_9x8[y * 9 + x + 1] {
                h |= 1;
            }
        }
    }
    h
}

pub fn same_picture(a: u64, b: u64) -> bool {
    (a ^ b).count_ones() <= SAME_PICTURE_BITS
}

/// A picture: its size and perceptual hash.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pic {
    pub width: u32,
    pub height: u32,
    pub hash: u64,
}

impl Pic {
    fn short_side(&self) -> u32 {
        self.width.min(self.height)
    }
}

/// What to do with the archive's front cover for an album. `current` is the album's largest
/// embedded front picture; `stored` names the downloaded image in the artwork cache, which the
/// change carries as `front:<hash>` in the `picture` field.
pub fn decide(
    album: &Album,
    release: &str,
    current: Option<Pic>,
    found: Pic,
    stored: &str,
    min_px: u32,
) -> Option<Finding> {
    let source = Source::CoverArtArchive {
        release: release.to_owned(),
    };
    let all: Vec<i64> = album.tracks.iter().map(|t| t.id).collect();
    let set = |confidence, reason: String| Finding {
        album_id: album.id,
        check: if current.is_some() {
            Check::SmallArtwork
        } else {
            Check::MissingArtwork
        },
        confidence,
        source: source.clone(),
        reason,
        changes: album
            .tracks
            .iter()
            .map(|t| Change {
                track_id: t.id,
                field: "picture".to_owned(),
                before: t
                    .art
                    .map(|(w, h)| vec![format!("{w}×{h}")])
                    .unwrap_or_default(),
                after: vec![format!("front:{stored}")],
            })
            .collect(),
        tracks: all.clone(),
    };
    let size = format!("{}×{}", found.width, found.height);
    match current {
        None => Some(set(
            Confidence::Medium,
            format!("No artwork; the matched release's front cover is {size}"),
        )),
        Some(cur) if same_picture(cur.hash, found.hash) => {
            (cur.short_side() < min_px && found.short_side() > cur.short_side()).then(|| {
                set(
                    Confidence::High,
                    format!(
                        "The same picture at {size} instead of {}×{}",
                        cur.width, cur.height
                    ),
                )
            })
        }
        Some(_) => Some(Finding {
            album_id: album.id,
            check: Check::DifferentArtwork,
            confidence: Confidence::Low,
            source,
            reason: format!(
                "The matched release's front cover ({size}) is a different picture from the one in the files; left as it is"
            ),
            changes: vec![],
            tracks: all,
        }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grad(rev: bool) -> [u8; 72] {
        let mut g = [0u8; 72];
        for y in 0..8 {
            for x in 0..9 {
                let v = (x * 25 + y * 3) as u8;
                g[y * 9 + x] = if rev { 255 - v } else { v };
            }
        }
        g
    }

    #[test]
    fn hashes_tell_pictures_apart() {
        let a = dhash(&grad(false));
        let mut noisy = grad(false);
        noisy[4] = noisy[4].saturating_add(40);
        assert!(same_picture(a, dhash(&noisy)));
        assert!(!same_picture(a, dhash(&grad(true))));
    }

    #[test]
    fn front_url_prefers_the_1200_thumbnail() {
        let l = r#"{"images":[{"front":false,"image":"http://x/back.jpg"},
            {"front":true,"image":"http://x/front.jpg","thumbnails":{"1200":"http://x/front-1200.jpg","large":"http://x/l.jpg"}}]}"#;
        assert_eq!(front_url(l).as_deref(), Some("https://x/front-1200.jpg"));
        assert_eq!(front_url(r#"{"images":[]}"#), None);
    }
}
