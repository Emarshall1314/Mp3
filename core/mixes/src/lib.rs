//! Auto mixes (docs/AUTO_MIXES.md): automated, temporary playlists from the owner's own library
//! and listening. This crate is pure: it reads a snapshot the library gathers and returns
//! editions, so every rule is tested without a database or files.
//!
//! - [`config`]: every number the mixes use, in one place.
//! - [`energy`]: the energy score.
//! - [`analysis`]: tempo, key, onsets and brightness from audio, for untagged tracks.
//! - [`keys`]: musical keys and the Camelot wheel.
//! - [`colour`]: artwork colours in OKLCH and colour families.

pub mod analysis;
pub mod colour;
pub mod config;
pub mod energy;
pub mod keys;

pub use config::MixConfig;
