//! Voice control: from a transcript to one of the app's commands.
//!
//! 1. The local grammar ([`grammar`]) understands common commands instantly, on the device.
//! 2. Names are matched against the library ([`matcher`]): fuzzy, sound-alike, spoken numbers,
//!    missing accents, aliases.
//! 3. Anything else goes to the AI layer ([`ai`]) with the transcript and a few candidate
//!    names, and comes back as the same structured [`schema::Intent`].
//! 4. [`resolve`] turns the intent into a command with ids, a picker, or a message.
//!
//! Speech to text happens on the device (the Android plugin); audio never reaches this crate.

pub mod ai;
pub mod grammar;
pub mod matcher;
pub mod mood;
pub mod normalise;
pub mod resolve;
pub mod schema;
pub mod station;

use serde::Serialize;

pub use matcher::{Entry, Index};
pub use resolve::{Choice, Context, Field, Outcome, Resolved};
pub use schema::{Action, Intent, Kind, Question};

/// How a transcript was understood.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Interpretation {
    pub transcript: String,
    pub outcome: Outcome,
    /// "grammar" or "ai".
    pub via: &'static str,
}

/// The fast path only. `NeedsAi` (or an unmatched name) means the AI path may do better.
pub fn local(transcript: &str, ctx: &Context) -> Interpretation {
    let outcome = match grammar::parse(transcript) {
        Some(intent) => resolve::resolve(&intent, ctx),
        None => Outcome::NeedsAi,
    };
    Interpretation {
        transcript: transcript.to_owned(),
        outcome,
        via: "grammar",
    }
}

/// Whether to try the AI path after the local one.
pub fn wants_ai(i: &Interpretation) -> bool {
    matches!(i.outcome, Outcome::NeedsAi | Outcome::NotFound { .. })
        && !matches!(&i.outcome, Outcome::NotFound { message } if message == "Nothing is playing")
}

/// Reads an AI answer for `transcript`.
pub fn from_ai(
    transcript: &str,
    value: &serde_json::Value,
    candidates: &[Entry],
    ctx: &Context,
) -> Interpretation {
    let outcome = match ai::intent_from(value, candidates) {
        Some(intent) => match resolve::resolve(&intent, ctx) {
            Outcome::NeedsAi => Outcome::Unsupported {
                message: "That wasn't clear enough to act on".to_owned(),
            },
            o => o,
        },
        None => Outcome::Unsupported {
            message: "The answer couldn't be read".to_owned(),
        },
    };
    Interpretation {
        transcript: transcript.to_owned(),
        outcome,
        via: "ai",
    }
}
