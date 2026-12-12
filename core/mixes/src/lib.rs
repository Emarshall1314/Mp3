//! Auto mixes (docs/AUTO_MIXES.md): automated, temporary playlists from the owner's own library
//! and listening. This crate is pure: it reads a snapshot the library gathers and returns
//! editions, so every rule is tested without a database or files.
//!
//! - [`config`]: every number the mixes use, in one place.
//! - [`energy`]: the energy score.
//! - [`analysis`]: tempo, key, onsets and brightness from audio, for untagged tracks.
//! - [`keys`]: musical keys and the Camelot wheel.
//! - [`colour`]: artwork colours in OKLCH and colour families.
//! - [`snapshot`]: what generators read.
//! - [`engine`]: the generator interface, editions and the shared rules.
//! - [`order`]: ordering helpers (flow, energy curve, gradient, artist spacing).
//! - [`time`]: local calendar maths.

pub mod analysis;
pub mod colour;
pub mod config;
pub mod energy;
pub mod engine;
pub mod generators;
pub mod keys;
pub mod order;
pub mod snapshot;
#[doc(hidden)]
pub mod testlib;
pub mod time;

pub use config::MixConfig;
