//! What Repair looks at and what it proposes.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Field name → values, with Cadenza's canonical names (`cadenza_tags::FIELDS`).
pub type Fields = BTreeMap<String, Vec<String>>;

/// One file's tags and facts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Track {
    pub id: i64,
    /// The file name, without its folder.
    pub file_name: String,
    pub fields: Fields,
    pub duration_ms: u64,
    /// The largest embedded picture's size, if any.
    pub art: Option<(u32, u32)>,
}

impl Track {
    pub fn get(&self, field: &str) -> Option<&str> {
        self.fields
            .get(field)
            .and_then(|v| v.first())
            .map(String::as_str)
            .filter(|s| !s.trim().is_empty())
    }

    pub fn values(&self, field: &str) -> Vec<String> {
        self.fields.get(field).cloned().unwrap_or_default()
    }
}

/// The tracks the library groups as one album.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Album {
    pub id: i64,
    /// The folder's name (not its path).
    pub folder: String,
    pub tracks: Vec<Track>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Confidence {
    Low,
    Medium,
    High,
}

/// Where a proposed value comes from. Every factual value has one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    tag = "kind",
    rename_all = "camelCase",
    rename_all_fields = "camelCase"
)]
pub enum Source {
    /// Another tag on the same file or album.
    Tag {
        field: String,
    },
    /// The same text re-read with the right encoding.
    Encoding,
    FileName,
    /// The same name spelled differently elsewhere in the library.
    Library,
    StyleGuide,
    MusicBrainz {
        release: String,
    },
    AcoustId {
        id: String,
    },
    CoverArtArchive {
        release: String,
    },
    /// The same words as the existing tag, reformatted (case, spacing, "feat.") by an AI model.
    Reformatted {
        field: String,
        model: String,
    },
    /// The genre family an AI model named for the artist and album.
    AiGenre {
        model: String,
    },
}

impl Source {
    pub fn describe(&self) -> String {
        match self {
            Source::Tag { field } => format!("existing {field} tag"),
            Source::Encoding => "the same text, read as UTF-8".to_owned(),
            Source::FileName => "the file name".to_owned(),
            Source::Library => "the spelling used elsewhere in the library".to_owned(),
            Source::StyleGuide => "your style guide".to_owned(),
            Source::MusicBrainz { release } => format!("MusicBrainz release {release}"),
            Source::AcoustId { id } => format!("AcoustID {id}"),
            Source::CoverArtArchive { release } => format!("Cover Art Archive, release {release}"),
            Source::Reformatted { field, model } => {
                format!("existing {field} tag, reformatted by {model}")
            }
            Source::AiGenre { model } => format!("genre suggested by {model}"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Check {
    /// UTF-8 text that was read as Latin-1 or Windows-1252 ("BjÃ¶rk").
    Mojibake,
    /// "01 - Song" in the title.
    TitleTrackNumber,
    MissingAlbumArtist,
    InconsistentAlbumArtist,
    /// The album artist names a featured artist ("X feat. Y").
    FeaturedAlbumArtist,
    MissingTrackNumber,
    MissingTrackTotal,
    /// Two songs with the same disc and track number: possibly two releases merged.
    DuplicateTrackNumbers,
    /// Different MusicBrainz release ids in one album.
    ConflictingReleaseIds,
    /// One album split in two by a differing year.
    SplitAlbum,
    /// One artist spelled two ways across the library ("The Beatles" / "Beatles", "Bjork").
    ArtistVariant,
    CompilationFlag,
    Genre,
    MissingArtwork,
    SmallArtwork,
    /// The matched release's cover is a different picture from the files'.
    DifferentArtwork,
    /// Matched against an online source (MusicBrainz).
    Identified,
    /// Spacing, capitalisation or the form of "feat." (same words).
    TextCleanup,
    /// Version info ("Remastered 2011", "Live") where the style guide doesn't want it.
    VersionInfo,
    /// The year field holds this edition's year where the style guide wants the original's.
    OriginalYear,
    /// A missing sort name ("Beatles, The").
    SortName,
    /// Classical: work and movement only in the title.
    WorkMovement,
    /// From an old local check, no longer made (composers come from MusicBrainz); kept so
    /// saved reports still read.
    ComposerVariant,
}

/// One field's new value on one file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub track_id: i64,
    pub field: String,
    pub before: Vec<String>,
    pub after: Vec<String>,
}

/// Something a check found, with the changes it proposes (none when it only flags).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Finding {
    pub album_id: i64,
    pub check: Check,
    pub confidence: Confidence,
    pub source: Source,
    /// One line: why.
    pub reason: String,
    pub changes: Vec<Change>,
    /// The songs concerned (those changed, or flagged).
    pub tracks: Vec<i64>,
}

impl Finding {
    pub fn flag_only(&self) -> bool {
        self.changes.is_empty()
    }
}
