//! Deezer's public catalogue (api.deezer.com, no key): artist pictures, artists that fans of one
//! artist also play, and an artist's albums. Only URLs and parsers here; the API crate fetches.

use serde::Deserialize;

use crate::text::artist_key;

pub const BASE: &str = "https://api.deezer.com";

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct DzArtist {
    pub id: u64,
    pub name: String,
    #[serde(default)]
    pub link: String,
    /// 250 px.
    #[serde(default)]
    pub picture_medium: String,
    /// 1000 px.
    #[serde(default)]
    pub picture_xl: String,
    #[serde(default)]
    pub nb_album: u32,
    #[serde(default)]
    pub nb_fan: u64,
}

impl DzArtist {
    /// Deezer's placeholder for artists without a picture has an empty image id
    /// (".../images/artist//1000x1000...").
    pub fn has_picture(&self) -> bool {
        !self.picture_xl.is_empty() && !self.picture_xl.contains("/artist//")
    }
}

#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
pub struct DzAlbum {
    pub id: u64,
    pub title: String,
    #[serde(default)]
    pub link: String,
    /// 500 px.
    #[serde(default)]
    pub cover_big: String,
    #[serde(default)]
    pub cover_xl: String,
    #[serde(default)]
    pub fans: u64,
    /// "YYYY-MM-DD".
    #[serde(default)]
    pub release_date: String,
    /// "album", "ep", "single" or "compile".
    #[serde(default)]
    pub record_type: String,
}

impl DzAlbum {
    pub fn year(&self) -> Option<i32> {
        self.release_date.get(..4)?.parse().ok()
    }
}

#[derive(Deserialize)]
struct List<T> {
    #[serde(default = "Vec::new")]
    data: Vec<T>,
    #[serde(default)]
    error: Option<serde_json::Value>,
}

fn list<T: for<'de> Deserialize<'de>>(body: &str) -> Result<Vec<T>, String> {
    let l: List<T> =
        serde_json::from_str(body).map_err(|e| format!("Deezer sent something unexpected: {e}"))?;
    match l.error {
        Some(e) => Err(format!(
            "Deezer said: {}",
            e.get("message").and_then(|m| m.as_str()).unwrap_or("error")
        )),
        None => Ok(l.data),
    }
}

pub fn search_artist_url(name: &str) -> String {
    format!("{BASE}/search/artist?q={}&limit=8", encode(name))
}

pub fn related_url(id: u64) -> String {
    format!("{BASE}/artist/{id}/related?limit=25")
}

pub fn albums_url(id: u64) -> String {
    format!("{BASE}/artist/{id}/albums?limit=100")
}

pub fn parse_artists(body: &str) -> Result<Vec<DzArtist>, String> {
    list(body)
}

pub fn parse_albums(body: &str) -> Result<Vec<DzAlbum>, String> {
    list(body)
}

/// Names compared the way the library compares them: case, accents and punctuation aside
/// ("KoЯn" stays itself; "OOMPH!" = "Oomph").
pub fn same_name(a: &str, b: &str) -> bool {
    let (ka, kb) = (artist_key(a), artist_key(b));
    !ka.is_empty() && ka == kb
}

/// Of a search's results, those with this name, most followed first.
pub fn named(results: Vec<DzArtist>, name: &str) -> Vec<DzArtist> {
    let mut out: Vec<DzArtist> = results
        .into_iter()
        .filter(|a| same_name(&a.name, name))
        .collect();
    out.sort_by_key(|a| std::cmp::Reverse(a.nb_fan));
    out
}

/// Percent-encodes a query parameter.
pub fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char)
            }
            b' ' => out.push_str("%20"),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}
