//! Library Repair (docs/VOICE_AND_REPAIR.md): finds problems in tags and proposes fixes, each
//! with its source and a confidence. This crate decides; the API crate reads the files, runs
//! the online lookups and applies chosen changes as one undoable edit batch.

pub mod acoustid;
pub mod ai;
pub mod artwork;
pub mod checks;
pub mod deezer;
pub mod discover;
pub mod genre;
pub mod model;
pub mod musicbrainz;
pub mod style;
pub mod text;

pub use checks::scan;
pub use model::{Album, Change, Check, Confidence, Fields, Finding, Source, Track};
pub use style::Style;
