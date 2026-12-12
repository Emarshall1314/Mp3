//! The command schema: everything voice can ask the app to do, as one flat structure. The local
//! grammar produces it directly; an AI model fills it in through tool calling. Every action
//! maps to something the UI already offers, with the UI's own undo.

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

macro_rules! string_enum {
    ($(#[$m:meta])* $name:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
        pub enum $name { $(#[serde(rename = $text)] $variant),+ }
        impl $name {
            pub const ALL: &'static [$name] = &[$($name::$variant),+];
            pub fn as_str(self) -> &'static str { match self { $($name::$variant => $text),+ } }
            pub fn names() -> Vec<&'static str> { vec![$($text),+] }
        }
    };
}

string_enum!(
    /// What to do.
    Action {
        Play = "play",
        Shuffle = "shuffle_play",
        Pause = "pause",
        Resume = "resume",
        Next = "next",
        Previous = "previous",
        SetVolume = "set_volume",
        VolumeUp = "volume_up",
        VolumeDown = "volume_down",
        Mute = "mute",
        ShuffleOn = "shuffle_on",
        ShuffleOff = "shuffle_off",
        RepeatOff = "repeat_off",
        RepeatAll = "repeat_all",
        RepeatOne = "repeat_one",
        Favourite = "favourite",
        Unfavourite = "unfavourite",
        Rate = "rate",
        PlayNext = "play_next",
        PlayLater = "play_later",
        StopAfterTrack = "stop_after_track",
        StopAfterAlbum = "stop_after_album",
        Sleep = "sleep",
        CancelSleep = "cancel_sleep",
        WhatsPlaying = "whats_playing",
        Question = "question",
        AddToPlaylist = "add_to_playlist",
        NeverInMixes = "never_in_mixes",
        StartMix = "start_mix",
        SteadyTempo = "steady_tempo",
        CommonThread = "common_thread",
        PlayOnDevice = "play_on_device",
        PauseDevice = "pause_device",
        ResumeDevice = "resume_device",
        ContinueHere = "continue_here",
        OpenRepair = "open_repair",
        Clarify = "clarify",
        Unsupported = "unsupported",
    }
);

string_enum!(
    /// What kind of thing a name refers to.
    Kind {
        Album = "album",
        Artist = "artist",
        Track = "track",
        Playlist = "playlist",
        Mix = "mix",
        Genre = "genre",
        Decade = "decade",
        Mood = "mood",
        CurrentTrack = "current_track",
        CurrentAlbum = "current_album",
        CurrentArtist = "current_artist",
        Search = "search",
        History = "history",
        Device = "device",
    }
);

string_enum!(
    /// Questions answered from tags and the signal path.
    Question {
        Producer = "producer",
        Composer = "composer",
        Year = "year",
        Format = "format",
        Label = "label",
        Genre = "genre",
        Album = "album",
        Artist = "artist",
        Other = "other",
    }
);

/// One command. Fields that don't apply are null.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Intent {
    pub action: Option<Action>,
    pub kind: Option<Kind>,
    /// The name as the person meant it ("OK Computer"), or a search for loose requests.
    pub name: Option<String>,
    /// The artist, when it narrows an album or track.
    pub artist: Option<String>,
    /// Which of the listed candidates the model picked (0-based), if it picked one.
    pub candidate: Option<i64>,
    /// Volume 0–100, star rating 1–5, or tempo in BPM.
    pub number: Option<f64>,
    /// Durations: sleep timers, mix length.
    pub minutes: Option<f64>,
    pub device: Option<String>,
    pub playlist: Option<String>,
    /// A mix's name ("Wind Down").
    pub mix: Option<String>,
    pub question: Option<Question>,
    /// Loose requests about play history: how many days back the window starts and ends.
    pub since_days: Option<f64>,
    pub until_days: Option<f64>,
    /// Artwork colour family for loose requests ("blue").
    pub colour: Option<String>,
    /// Decade for "90s jazz" (1990), with `name` holding the genre.
    pub decade: Option<i64>,
    /// A mood or activity for "some chill music" (one of [`crate::mood::MOODS`]), with `name`
    /// holding the genre if one was said.
    #[serde(default)]
    pub mood: Option<String>,
    /// When unsure: the question to ask back.
    pub ask: Option<String>,
}

/// Colour families the artwork analysis knows (brown and beige are earth; black, white and
/// grey are monochrome).
pub const COLOURS: &[&str] = &[
    "red",
    "orange",
    "yellow",
    "green",
    "teal",
    "blue",
    "purple",
    "pink",
    "earth",
    "monochrome",
];

fn nullable(t: &str) -> Value {
    json!({"type": [t, "null"]})
}

fn nullable_enum(values: Vec<&str>) -> Value {
    let mut vals: Vec<Value> = values.into_iter().map(Value::from).collect();
    vals.push(Value::Null);
    json!({"type": ["string", "null"], "enum": vals})
}

/// The JSON Schema for [`Intent`], strict-compatible: every property required, nullable when
/// optional, no others allowed.
pub fn intent_schema() -> Value {
    let props = json!({
        "action": {"type": "string", "enum": Action::names()},
        "kind": nullable_enum(Kind::names()),
        "name": nullable("string"),
        "artist": nullable("string"),
        "candidate": nullable("integer"),
        "number": nullable("number"),
        "minutes": nullable("number"),
        "device": nullable("string"),
        "playlist": nullable("string"),
        "mix": nullable("string"),
        "question": nullable_enum(Question::names()),
        "since_days": nullable("number"),
        "until_days": nullable("number"),
        "colour": nullable_enum(COLOURS.to_vec()),
        "decade": nullable("integer"),
        "mood": nullable_enum(crate::mood::MOODS.to_vec()),
        "ask": nullable("string"),
    });
    let required: Vec<&str> = props
        .as_object()
        .map(|m| m.keys().map(String::as_str).collect())
        .unwrap_or_default();
    json!({
        "type": "object",
        "properties": props,
        "required": required,
        "additionalProperties": false,
    })
}

impl Intent {
    pub fn new(action: Action) -> Self {
        Intent {
            action: Some(action),
            ..Intent::default()
        }
    }

    pub fn with_kind(mut self, kind: Kind, name: Option<&str>) -> Self {
        self.kind = Some(kind);
        self.name = name.map(str::to_owned);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_matches_the_struct() {
        let s = intent_schema();
        let props = s["properties"].as_object().unwrap();
        let fields = serde_json::to_value(Intent::default()).unwrap();
        let names: Vec<&String> = fields.as_object().unwrap().keys().collect();
        assert_eq!(props.len(), names.len());
        for n in names {
            assert!(props.contains_key(n), "{n}");
        }
        // A full answer round-trips through the schema check.
        let mut i = Intent::new(Action::Play).with_kind(Kind::Album, Some("OK Computer"));
        i.artist = Some("Radiohead".to_owned());
        let v = serde_json::to_value(&i).unwrap();
        cadenza_ai::capability::validate(&s, &v).unwrap();
    }
}
