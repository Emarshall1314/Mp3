//! The changes that sync between devices.

use serde::{Deserialize, Serialize};

use crate::hlc::Hlc;

/// A song, the same on every device: its audio hash as the library stores it (D5, D20; a song
/// from a cue sheet has its index appended). Paths and database ids differ between devices, so
/// ops never use them.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct TrackKey {
    pub audio_hash: String,
}

impl TrackKey {
    pub fn new(audio_hash: impl Into<String>) -> Self {
        Self {
            audio_hash: audio_hash.into(),
        }
    }
}

/// What a listen records beyond when and how long (docs/AUTO_MIXES.md §2).
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayInfo {
    /// Minutes east of UTC on the device when the listen started.
    pub utc_offset_min: Option<i32>,
    pub device: Option<String>,
    /// `album`, `playlist`, `mix`, `shuffle`, `queue` or `import`.
    pub source: Option<String>,
    pub source_id: Option<String>,
    pub skipped: Option<bool>,
}

/// One track of an auto-mix edition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EditionItem {
    pub track: TrackKey,
    pub reason: String,
}

/// An auto-mix edition as it syncs (docs/AUTO_MIXES.md §3): a playlist marked automatic.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MixEdition {
    pub mix: String,
    pub period: String,
    /// When it was made, ms since the epoch: of two made offline, the first wins.
    pub created_at: i64,
    pub title: String,
    pub subtitle: String,
    #[serde(default)]
    pub header: Option<String>,
    #[serde(default)]
    pub tint: Option<String>,
    #[serde(default)]
    pub topic: Option<String>,
    #[serde(default)]
    pub still_learning: bool,
    #[serde(default)]
    pub params: String,
    #[serde(default)]
    pub art: Vec<String>,
    #[serde(default)]
    pub duration_ms: i64,
    pub items: Vec<EditionItem>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Change {
    /// A tag field's values (empty: removed). Last writer wins per field.
    SetField {
        track: TrackKey,
        field: String,
        values: Vec<String>,
    },
    SetFavourite {
        track: TrackKey,
        on: bool,
    },
    /// Moved to (or back out of) the trash.
    Trash {
        track: TrackKey,
        trashed: bool,
    },
    /// A device has the song's audio in the store's blobs, for devices that don't have it.
    /// The first device to share a song decides where it goes on the others.
    Shared {
        track: TrackKey,
        /// Where it is under its music folder, with `/` between parts.
        rel_path: String,
        size: u64,
    },
    /// A listen. These only accumulate, so play counts add up across devices.
    Play {
        track: TrackKey,
        /// Seconds since the Unix epoch.
        at: i64,
        played_ms: i64,
        completed: bool,
        /// What auto mixes learn from; absent in listens from older devices.
        #[serde(default)]
        info: PlayInfo,
    },
    /// An auto-mix edition; for each (mix, period) the one made first wins everywhere.
    Edition(MixEdition),
    /// An edition pinned (kept) or unpinned. Last writer wins.
    PinEdition {
        mix: String,
        period: String,
        pinned: bool,
    },
    /// "Never suggest in this mix" for a song, or taken back. Last writer wins.
    MixFeedback {
        mix: String,
        track: TrackKey,
        never: bool,
    },
}

impl Change {
    /// The song a change is about; none for mix editions and pins.
    pub fn track(&self) -> Option<&TrackKey> {
        match self {
            Change::SetField { track, .. }
            | Change::SetFavourite { track, .. }
            | Change::Trash { track, .. }
            | Change::Shared { track, .. }
            | Change::Play { track, .. }
            | Change::MixFeedback { track, .. } => Some(track),
            Change::Edition(_) | Change::PinEdition { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Op {
    pub hlc: Hlc,
    /// For a value change: the timestamp of the value the device had when it made the change
    /// (none if it had none). An op that saw another replaced it on purpose; ops that didn't see
    /// each other were concurrent, and the one that loses is kept as a conflict.
    /// More than one when the owner resolved a conflict: the edit replaces every version listed.
    pub seen: Vec<Hlc>,
    pub change: Change,
}
