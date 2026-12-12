//! The style guide: the owner's choices where several spellings are right.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Style {
    /// What albums by many artists are credited to.
    pub various_artists: String,
    /// Fill a missing album artist from the track artists.
    pub fill_album_artist: bool,
    /// Join albums split only by an inconsistent year.
    pub join_split_albums: bool,
    /// Genres to keep as they are. Empty: any genre is fine.
    pub genres: Vec<String>,
    /// Genre spellings to change (matched ignoring case), e.g. "hip hop" → "Hip-Hop".
    pub genre_map: BTreeMap<String, String>,
    /// Front covers smaller than this (either side, pixels) are flagged.
    pub min_artwork_px: u32,
    /// "The Beatles" over "Beatles" when both appear equally often.
    pub prefer_the: bool,
    /// Featured artists in the title ("Song (feat. X)") instead of the artist field.
    pub featured_in_title: bool,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            various_artists: "Various Artists".to_owned(),
            fill_album_artist: true,
            join_split_albums: true,
            genres: Vec::new(),
            genre_map: BTreeMap::new(),
            min_artwork_px: 500,
            prefer_the: true,
            featured_in_title: false,
        }
    }
}
