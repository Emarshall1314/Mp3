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
    /// Proposed genres name MusicBrainz's specific genre ("Industrial Metal") rather than the
    /// broad family ("Metal").
    pub specific_genres: bool,
    /// Front covers smaller than this (either side, pixels) are flagged.
    pub min_artwork_px: u32,
    /// "The Beatles" over "Beatles" when both appear equally often.
    pub prefer_the: bool,
    /// Featured artists in the title ("Song (feat. X)") instead of the artist field.
    pub featured_in_title: bool,
    /// Version info ("Remastered 2011", "Live", "Demo") in the title, in brackets; otherwise
    /// in its own field (`subtitle`).
    pub version_in_title: bool,
    /// The year field holds the original release's year, not this edition's.
    pub original_year: bool,
    /// Fill missing sort names with "The" moved to the end ("Beatles, The").
    pub sort_the: bool,
    /// Title case (with `case_exceptions` kept as written) rather than as released, for the AI
    /// tidy-up.
    pub title_case: bool,
    /// Words kept exactly as written whatever the capitalisation rule ("AC/DC", "iPhone").
    pub case_exceptions: Vec<String>,
    /// Classical: fill the work, movement number and movement name from titles like
    /// "Symphony No. 5: I. Allegro con brio".
    pub classical_works: bool,
    /// Classical: once the work is in its own field, the title holds only the movement
    /// ("I. Allegro con brio"); otherwise "Work: Movement".
    pub movement_titles: bool,
    /// Classical: one spelling per composer ("Beethoven" → "Ludwig van Beethoven" where the
    /// fuller name is in the library).
    pub full_composer_names: bool,
}

impl Default for Style {
    fn default() -> Self {
        Style {
            various_artists: "Various Artists".to_owned(),
            fill_album_artist: true,
            join_split_albums: true,
            genres: Vec::new(),
            genre_map: BTreeMap::new(),
            specific_genres: false,
            min_artwork_px: 500,
            prefer_the: true,
            featured_in_title: false,
            version_in_title: true,
            original_year: false,
            sort_the: false,
            title_case: false,
            case_exceptions: Vec::new(),
            classical_works: true,
            movement_titles: false,
            full_composer_names: true,
        }
    }
}
