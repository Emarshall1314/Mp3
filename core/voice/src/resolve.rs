//! From an [`Intent`] with spoken names to a command with library ids, a picker when several
//! things match, or a plain message when nothing does.

use serde::{Deserialize, Serialize};

use crate::matcher::FLOOR;
use crate::matcher::{Entry, Index, Match, decisive};
use crate::mood::{label as mood_label, spec};
use crate::normalise::fold;
use crate::schema::{Action, Intent, Kind, Question};

/// What the app knows besides the library.
#[derive(Debug, Default)]
pub struct Context {
    /// Albums, artists, tracks, playlists, mixes and genres.
    pub library: Index,
    /// Other devices on this library (kind [`Kind::Device`]).
    pub devices: Index,
    /// Whether something is loaded in the player ("this" means something).
    pub has_current: bool,
}

/// One resolved thing.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Choice {
    pub kind: Kind,
    pub id: String,
    pub label: String,
    #[serde(default)]
    pub detail: Option<String>,
}

impl Choice {
    fn of(e: &Entry) -> Choice {
        let detail = match (&e.artist, &e.detail) {
            (Some(a), Some(d)) => Some(format!("{a} · {d}")),
            (Some(a), None) => Some(a.clone()),
            (None, d) => d.clone(),
        };
        Choice {
            kind: e.kind,
            id: e.id.clone(),
            label: e.name.clone(),
            detail,
        }
    }

    fn spoken(&self) -> String {
        match (self.kind, &self.detail) {
            (Kind::Album | Kind::Track, Some(d)) => {
                let artist = d.split(" · ").next().unwrap_or(d);
                format!("{} by {artist}", self.label)
            }
            _ => self.label.clone(),
        }
    }
}

/// Which part of a command a picker fills in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Field {
    Target,
    Playlist,
    Mix,
    Device,
}

/// A command ready to run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Resolved {
    pub intent: Intent,
    pub target: Option<Choice>,
    pub playlist: Option<Choice>,
    pub mix: Option<Choice>,
    pub device: Option<Choice>,
    /// What the confirmation says ("Playing OK Computer by Radiohead").
    pub say: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
#[allow(clippy::large_enum_variant)] // one per utterance
pub enum Outcome {
    Run(Resolved),
    Choose {
        intent: Intent,
        field: Field,
        options: Vec<Choice>,
        prompt: String,
    },
    /// The model wasn't sure and asks this.
    Ask {
        question: String,
    },
    NotFound {
        message: String,
    },
    /// The grammar didn't understand; the AI path may.
    NeedsAi,
    Unsupported {
        message: String,
    },
}

/// Kinds a bare "play X" may mean, in the order ties are broken.
const PLAYABLE: &[Kind] = &[
    Kind::Artist,
    Kind::Album,
    Kind::Playlist,
    Kind::Mix,
    Kind::Genre,
    Kind::Track,
];

fn kind_bias(k: Kind) -> f64 {
    match k {
        Kind::Artist => 0.012,
        Kind::Album | Kind::Playlist | Kind::Mix => 0.008,
        Kind::Genre => 0.004,
        _ => 0.0,
    }
}

fn find(index: &Index, name: &str, artist: Option<&str>, kinds: &[Kind]) -> Vec<Match> {
    let mut m = index.find(name, artist, kinds, 12);
    if kinds.len() > 1 {
        for x in &mut m {
            x.score += kind_bias(x.entry.kind);
        }
        m.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(b.entry.weight.total_cmp(&a.entry.weight))
        });
    }
    m
}

enum Found {
    One(Choice),
    Many(Vec<Choice>),
    None,
}

fn lookup(index: &Index, name: &str, artist: Option<&str>, kinds: &[Kind]) -> Found {
    let m = find(index, name, artist, kinds);
    if m.is_empty() {
        return Found::None;
    }
    if decisive(&m) {
        return Found::One(Choice::of(&m[0].entry));
    }
    // Nothing close enough to play: better "couldn't find" (and the AI path, when it's set up)
    // than a list of near-misses.
    if m[0].score < CONFIDENT {
        return Found::None;
    }
    match settle(&m) {
        Ok(best) => Found::One(Choice::of(&best.entry)),
        Err(tied) => Found::Many(tied.iter().map(|x| Choice::of(&x.entry)).collect()),
    }
}

/// Below this the best match is a guess, not a match.
const CONFIDENT: f64 = 0.84;

/// Scores this close are a tie: the matcher can't tell them apart.
const TIE: f64 = 0.03;

/// Which kind wins a tie between different things of the same name: the artist, then the
/// album (so "Back in Black" plays the album, not its title song), then the rest.
fn kind_rank(k: Kind) -> u8 {
    match k {
        Kind::Artist => 0,
        Kind::Album => 1,
        Kind::Playlist => 2,
        Kind::Mix => 3,
        Kind::Genre => 4,
        Kind::Track => 5,
        _ => 6,
    }
}

/// Picks one without asking whenever there's a sensible way to: a clear leader; else, among
/// the tied, the most important kind; else the one played far more. Asks (returning the tied
/// few) only when they're the same kind of thing and nothing separates them, like two albums
/// called "Live" by different bands that are played about as much.
fn settle(m: &[Match]) -> Result<&Match, Vec<&Match>> {
    let first = &m[0];
    let tied: Vec<&Match> = m
        .iter()
        .take_while(|x| first.score - x.score < TIE)
        .take(6)
        .collect();
    if tied.len() == 1 {
        return Ok(first);
    }
    let top = tied
        .iter()
        .map(|x| kind_rank(x.entry.kind))
        .min()
        .unwrap_or(6);
    let tied: Vec<&Match> = tied
        .into_iter()
        .filter(|x| kind_rank(x.entry.kind) == top)
        .collect();
    if tied.len() == 1 {
        return Ok(tied[0]);
    }
    let mut by_plays = tied.clone();
    by_plays.sort_by(|a, b| b.entry.weight.total_cmp(&a.entry.weight));
    let (most, next) = (by_plays[0].entry.weight, by_plays[1].entry.weight);
    if most >= 3.0 && most >= 2.0 * next {
        return Ok(by_plays[0]);
    }
    Err(tied)
}

pub fn resolve(intent: &Intent, ctx: &Context) -> Outcome {
    resolve_with(intent, ctx, None)
}

/// Resolves with one field already chosen from a picker.
pub fn pick(intent: &Intent, field: Field, choice: Choice, ctx: &Context) -> Outcome {
    resolve_with(intent, ctx, Some((field, choice)))
}

/// Other ways people say a genre's name, folded: tried when the words themselves don't match.
const GENRE_SAYINGS: &[(&str, &[&str])] = &[
    ("rock and roll", &["rock and roll", "rock n roll", "rock"]),
    ("rock n roll", &["rock and roll", "rock n roll", "rock"]),
    ("rocknroll", &["rock and roll", "rock"]),
    ("hip hop", &["hip hop", "hiphop", "rap"]),
    ("hiphop", &["hip hop", "rap"]),
    ("rap", &["rap", "hip hop"]),
    ("r and b", &["r and b", "rnb", "r n b", "rhythm and blues"]),
    ("r n b", &["r and b", "rnb"]),
    ("rnb", &["r and b", "rnb"]),
    ("rhythm and blues", &["r and b", "rnb", "rhythm and blues"]),
    ("electronic", &["electronic", "electronica", "edm"]),
    ("edm", &["edm", "electronic", "dance"]),
    ("lo fi", &["lo fi", "lofi"]),
    ("lofi", &["lo fi", "lofi"]),
];

/// Words that only say "music" in a genre request ("rock music", "some jazz stuff").
const GENRE_FILLER: &[&str] = &["music", "songs", "stuff", "tunes", "tracks", "some"];

/// The library genre a loosely said style means: by name ("jazz"), by another way of saying
/// it ("rock and roll" when the library calls it Rock), or a genre named inside what was said
/// ("old school hip hop" has Hip Hop in it).
fn loose_genre(index: &Index, said: &str) -> Option<Choice> {
    let good = |q: &str| {
        index
            .find(q, None, &[Kind::Genre], 3)
            .into_iter()
            .find(|m| m.score >= FLOOR + 0.04)
            .map(|m| Choice::of(&m.entry))
    };
    let words: Vec<String> = fold(said)
        .split_whitespace()
        .filter(|w| !GENRE_FILLER.contains(w))
        .map(str::to_owned)
        .collect();
    let q = words.join(" ");
    if q.is_empty() {
        return None;
    }
    if let Some(c) = good(&q) {
        return Some(c);
    }
    if let Some((_, alts)) = GENRE_SAYINGS.iter().find(|(k, _)| *k == q) {
        for a in *alts {
            if let Some(c) = good(a) {
                return Some(c);
            }
        }
    }
    // The longest genre whose every word was said, in order.
    let spoken = format!(" {q} ");
    index
        .entries()
        .iter()
        .filter(|e| e.kind == Kind::Genre)
        .filter(|e| {
            let g = fold(&e.name);
            !g.is_empty() && spoken.contains(&format!(" {g} "))
        })
        .max_by_key(|e| fold(&e.name).len())
        .map(Choice::of)
}

/// One of the artist's albums or songs, at random.
fn one_of_theirs(index: &Index, artist: &Choice, kind: Kind) -> Option<Choice> {
    use std::hash::{BuildHasher, Hasher};
    let who = fold(&artist.label);
    let theirs: Vec<&Entry> = index
        .entries()
        .iter()
        .filter(|e| e.kind == kind && e.artist.as_deref().is_some_and(|a| fold(a) == who))
        .collect();
    if theirs.is_empty() {
        return None;
    }
    let roll = std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish();
    let pick = theirs[(roll % theirs.len() as u64) as usize];
    Some(Choice::of(pick))
}

fn none_of_theirs(artist: &Choice, kind: Kind) -> Outcome {
    Outcome::NotFound {
        message: format!(
            "No {} by {}",
            if kind == Kind::Album {
                "albums"
            } else {
                "songs"
            },
            artist.label
        ),
    }
}

fn nothing_playing() -> Outcome {
    Outcome::NotFound {
        message: "Nothing is playing".to_owned(),
    }
}

fn resolve_with(intent: &Intent, ctx: &Context, picked: Option<(Field, Choice)>) -> Outcome {
    let Some(action) = intent.action else {
        return Outcome::NeedsAi;
    };
    let picked_for = |f: Field| {
        picked
            .as_ref()
            .filter(|(pf, _)| *pf == f)
            .map(|(_, c)| c.clone())
    };
    let mut r = Resolved {
        intent: intent.clone(),
        target: None,
        playlist: None,
        mix: None,
        device: None,
        say: String::new(),
    };
    let needs_current = matches!(
        intent.kind,
        Some(Kind::CurrentTrack | Kind::CurrentAlbum | Kind::CurrentArtist)
    ) || matches!(
        action,
        Action::Favourite
            | Action::Unfavourite
            | Action::Rate
            | Action::Question
            | Action::WhatsPlaying
            | Action::NeverInMixes
            | Action::CommonThread
            | Action::AddToPlaylist
            | Action::StopAfterTrack
            | Action::StopAfterAlbum
            | Action::PlayOnDevice
    );
    if needs_current && !ctx.has_current {
        return nothing_playing();
    }

    match action {
        Action::Clarify => {
            return Outcome::Ask {
                question: intent
                    .ask
                    .clone()
                    .unwrap_or_else(|| "Could you say that another way?".to_owned()),
            };
        }
        Action::Unsupported => {
            return Outcome::Unsupported {
                message: intent
                    .ask
                    .clone()
                    .unwrap_or_else(|| "That isn't something Cadenza can do".to_owned()),
            };
        }
        Action::Play | Action::Shuffle | Action::PlayNext | Action::PlayLater => {
            // "A random album by D12": no name, just whose.
            let random_kind = match intent.kind {
                Some(k @ (Kind::Album | Kind::Track))
                    if intent.name.as_deref().is_none_or(|n| n.trim().is_empty()) =>
                {
                    Some(k)
                }
                _ => None,
            };
            if let Some(c) = picked_for(Field::Target) {
                r.target = Some(match random_kind {
                    Some(k) if c.kind == Kind::Artist => match one_of_theirs(&ctx.library, &c, k) {
                        Some(x) => x,
                        None => return none_of_theirs(&c, k),
                    },
                    _ => c,
                });
            } else if let (Some(k), Some(artist)) = (random_kind, intent.artist.as_deref()) {
                match lookup(&ctx.library, artist, None, &[Kind::Artist]) {
                    Found::One(a) => match one_of_theirs(&ctx.library, &a, k) {
                        Some(x) => r.target = Some(x),
                        None => return none_of_theirs(&a, k),
                    },
                    Found::Many(options) => {
                        return Outcome::Choose {
                            intent: intent.clone(),
                            field: Field::Target,
                            prompt: format!("Which {artist}?"),
                            options,
                        };
                    }
                    Found::None => {
                        return Outcome::NotFound {
                            message: format!("Couldn't find {artist}"),
                        };
                    }
                }
            } else {
                match intent.kind {
                    Some(k @ (Kind::CurrentTrack | Kind::CurrentAlbum | Kind::CurrentArtist)) => {
                        r.target = Some(Choice {
                            kind: k,
                            id: String::new(),
                            label: match k {
                                Kind::CurrentTrack => "this song",
                                Kind::CurrentAlbum => "this album",
                                _ => "this artist",
                            }
                            .to_owned(),
                            detail: None,
                        });
                    }
                    Some(Kind::History) => {}
                    Some(Kind::Decade) => {
                        let decade = intent.decade.unwrap_or(0);
                        let genre = match intent.name.as_deref().filter(|n| !n.is_empty()) {
                            None => None,
                            Some(g) => match lookup(&ctx.library, g, None, &[Kind::Genre]) {
                                Found::One(c) => Some(c.label),
                                Found::Many(cs) => cs.into_iter().next().map(|c| c.label),
                                Found::None => {
                                    return Outcome::NotFound {
                                        message: format!("No {g} in the library"),
                                    };
                                }
                            },
                        };
                        let label = match &genre {
                            Some(g) => format!("{}s {g}", decade),
                            None => format!("music from the {decade}s"),
                        };
                        r.target = Some(Choice {
                            kind: Kind::Decade,
                            id: format!("{decade}|{}", genre.unwrap_or_default()),
                            label,
                            detail: None,
                        });
                    }
                    Some(Kind::Mood) => {
                        let Some(mood) = intent.mood.as_deref().filter(|m| spec(m).is_some())
                        else {
                            return Outcome::NeedsAi;
                        };
                        let genre = match intent.name.as_deref().filter(|n| !n.trim().is_empty()) {
                            None => None,
                            Some(g) => match loose_genre(&ctx.library, g) {
                                Some(c) => Some(c.label),
                                None => {
                                    return Outcome::NotFound {
                                        message: format!("No {g} in the library"),
                                    };
                                }
                            },
                        };
                        r.target = Some(Choice {
                            kind: Kind::Mood,
                            id: format!("{mood}|{}", genre.clone().unwrap_or_default()),
                            label: mood_label(mood, genre.as_deref()),
                            detail: None,
                        });
                    }
                    kind => {
                        let Some(name) = intent.name.as_deref().filter(|n| !n.trim().is_empty())
                        else {
                            return Outcome::NeedsAi;
                        };
                        // A style first ("some rock and roll", "rock and roll music"), even
                        // when it's only near a genre's name; then anything by that name.
                        let style = matches!(kind, Some(Kind::Search | Kind::Genre))
                            .then(|| loose_genre(&ctx.library, name))
                            .flatten();
                        let kinds: Vec<Kind> = match kind {
                            Some(Kind::Search) | None => PLAYABLE.to_vec(),
                            Some(k) => vec![k],
                        };
                        let found = match style {
                            Some(g) => Found::One(g),
                            None => lookup(&ctx.library, name, intent.artist.as_deref(), &kinds),
                        };
                        match found {
                            Found::One(c) => r.target = Some(c),
                            Found::Many(options) => {
                                return Outcome::Choose {
                                    intent: intent.clone(),
                                    field: Field::Target,
                                    prompt: format!("Which {name}?"),
                                    options,
                                };
                            }
                            Found::None => {
                                return Outcome::NotFound {
                                    message: format!("Couldn't find {name}"),
                                };
                            }
                        }
                    }
                }
            }
        }
        Action::AddToPlaylist => {
            let Some(name) = intent.playlist.as_deref() else {
                return Outcome::NeedsAi;
            };
            r.target = Some(current_track());
            match picked_for(Field::Playlist)
                .map(Found::One)
                .unwrap_or_else(|| lookup(&ctx.library, name, None, &[Kind::Playlist]))
            {
                Found::One(c) => r.playlist = Some(c),
                Found::Many(options) => {
                    return Outcome::Choose {
                        intent: intent.clone(),
                        field: Field::Playlist,
                        prompt: "Which playlist?".to_owned(),
                        options,
                    };
                }
                Found::None => {
                    return Outcome::NotFound {
                        message: format!("No playlist called {name}"),
                    };
                }
            }
        }
        Action::StartMix => {
            let Some(name) = intent.mix.as_deref().or(intent.name.as_deref()) else {
                return Outcome::NeedsAi;
            };
            match picked_for(Field::Mix)
                .map(Found::One)
                .unwrap_or_else(|| lookup(&ctx.library, name, None, &[Kind::Mix]))
            {
                Found::One(c) => r.mix = Some(c),
                Found::Many(options) => {
                    return Outcome::Choose {
                        intent: intent.clone(),
                        field: Field::Mix,
                        prompt: "Which mix?".to_owned(),
                        options,
                    };
                }
                // "start the dishwasher" isn't ours: let the AI path (or a message) decide.
                Found::None => return Outcome::NeedsAi,
            }
        }
        Action::PlayOnDevice
        | Action::PauseDevice
        | Action::ResumeDevice
        | Action::ContinueHere => {
            let Some(name) = intent.device.as_deref() else {
                return Outcome::NeedsAi;
            };
            match picked_for(Field::Device)
                .map(Found::One)
                .unwrap_or_else(|| lookup(&ctx.devices, name, None, &[Kind::Device]))
            {
                Found::One(c) => r.device = Some(c),
                Found::Many(options) => {
                    return Outcome::Choose {
                        intent: intent.clone(),
                        field: Field::Device,
                        prompt: "Which device?".to_owned(),
                        options,
                    };
                }
                Found::None => {
                    // "pause the music" was handled by the grammar; "pause the kettle" isn't ours.
                    return if ctx.devices.is_empty() {
                        Outcome::NotFound {
                            message: "No other devices are linked".to_owned(),
                        }
                    } else {
                        Outcome::NotFound {
                            message: format!("No device called {name}"),
                        }
                    };
                }
            }
        }
        Action::Favourite
        | Action::Unfavourite
        | Action::Question
        | Action::NeverInMixes
        | Action::CommonThread
        | Action::WhatsPlaying => {
            r.target = Some(current_track());
        }
        Action::Rate => {
            // Cadenza has favourites instead of star ratings: 4–5 stars favourites, 1–2 removes.
            let stars = intent.number.unwrap_or(5.0);
            if (2.5..3.5).contains(&stars) {
                return Outcome::Unsupported {
                    message:
                        "Cadenza uses favourites instead of star ratings; say \"favourite this\""
                            .to_owned(),
                };
            }
            r.target = Some(current_track());
            r.intent.action = Some(if stars >= 3.5 {
                Action::Favourite
            } else {
                Action::Unfavourite
            });
        }
        _ => {}
    }
    r.say = confirmation(&r);
    Outcome::Run(r)
}

fn current_track() -> Choice {
    Choice {
        kind: Kind::CurrentTrack,
        id: String::new(),
        label: "this song".to_owned(),
        detail: None,
    }
}

/// The confirmation line for a resolved command.
pub fn confirmation(r: &Resolved) -> String {
    let target = r.target.as_ref().map(Choice::spoken).unwrap_or_default();
    let i = &r.intent;
    let mins = |m: Option<f64>| {
        let m = m.unwrap_or(0.0).round() as i64;
        if m >= 60 && m % 60 == 0 {
            format!("{} hour{}", m / 60, if m == 60 { "" } else { "s" })
        } else {
            format!("{m} minutes")
        }
    };
    match i.action.unwrap_or(Action::Unsupported) {
        Action::Play if i.kind == Some(Kind::History) => "Looking through your history".to_owned(),
        Action::Play => format!("Playing {target}"),
        Action::Shuffle => format!("Shuffling {target}"),
        Action::PlayNext => format!("Playing {target} next"),
        Action::PlayLater => format!("Added {target} to the queue"),
        Action::Pause => "Paused".to_owned(),
        Action::Resume => "Playing".to_owned(),
        Action::Next => "Next song".to_owned(),
        Action::Previous => "Previous song".to_owned(),
        Action::SetVolume => format!("Volume {}%", i.number.unwrap_or(0.0).round()),
        Action::VolumeUp => "Volume up".to_owned(),
        Action::VolumeDown => "Volume down".to_owned(),
        Action::Mute => "Muted".to_owned(),
        Action::ShuffleOn => "Shuffle on".to_owned(),
        Action::ShuffleOff => "Shuffle off".to_owned(),
        Action::RepeatOff => "Repeat off".to_owned(),
        Action::RepeatAll => "Repeating the queue".to_owned(),
        Action::RepeatOne => "Repeating this song".to_owned(),
        Action::Favourite => "Added to favourites".to_owned(),
        Action::Unfavourite => "Removed from favourites".to_owned(),
        Action::Rate => "Rated".to_owned(),
        Action::StopAfterTrack => "Stopping after this song".to_owned(),
        Action::StopAfterAlbum => "Stopping after this album".to_owned(),
        Action::Sleep => format!("Sleeping in {}", mins(i.minutes)),
        Action::CancelSleep => "Sleep timer off".to_owned(),
        Action::WhatsPlaying | Action::Question => String::new(),
        Action::AddToPlaylist => format!(
            "Added to {}",
            r.playlist
                .as_ref()
                .map_or("the playlist", |p| p.label.as_str())
        ),
        Action::NeverInMixes => "This song won't be in mixes".to_owned(),
        Action::StartMix => format!(
            "Starting {}",
            r.mix.as_ref().map_or("the mix", |m| m.label.as_str())
        ),
        Action::SteadyTempo => match i.minutes {
            Some(_) => format!(
                "Steady tempo around {} BPM for {}",
                i.number.unwrap_or(0.0).round(),
                mins(i.minutes)
            ),
            None => format!(
                "Steady tempo around {} BPM",
                i.number.unwrap_or(0.0).round()
            ),
        },
        Action::CommonThread => "Making a Common Thread mix from this song".to_owned(),
        Action::PlayOnDevice => format!("Playing on {}", device(r)),
        Action::PauseDevice => format!("Paused {}", device(r)),
        Action::ResumeDevice => format!("Playing on {}", device(r)),
        Action::ContinueHere => format!("Continuing here from {}", device(r)),
        Action::OpenRepair => "Opening Repair".to_owned(),
        Action::Clarify | Action::Unsupported => String::new(),
    }
}

fn device(r: &Resolved) -> &str {
    r.device
        .as_ref()
        .map_or("the other device", |d| d.label.as_str())
}

/// The spoken answer to a question, from what's known about the current track.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TrackFacts {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub year: Option<i64>,
    pub producer: Option<String>,
    pub composer: Option<String>,
    pub label: Option<String>,
    pub genre: Option<String>,
    /// "FLAC 24-bit / 96 kHz", from the signal path.
    pub format: Option<String>,
}

pub fn answer(q: Option<Question>, action: Action, f: &TrackFacts) -> String {
    let unknown = |what: &str| format!("The tags don't say {what}");
    if action == Action::WhatsPlaying {
        return format!("{} by {}, from {}", f.title, f.artist, f.album);
    }
    match q.unwrap_or(Question::Other) {
        Question::Producer => f.producer.as_ref().map_or_else(
            || unknown("who produced it"),
            |p| format!("Produced by {p}"),
        ),
        Question::Composer => f
            .composer
            .as_ref()
            .map_or_else(|| unknown("who wrote it"), |c| format!("Written by {c}")),
        Question::Year => f
            .year
            .map_or_else(|| unknown("the year"), |y| format!("It's from {y}")),
        Question::Format => f.format.clone().unwrap_or_else(|| unknown("the format")),
        Question::Label => f
            .label
            .as_ref()
            .map_or_else(|| unknown("the label"), |l| format!("Released on {l}")),
        Question::Genre => f.genre.clone().unwrap_or_else(|| unknown("the genre")),
        Question::Album => format!("From {}", f.album),
        Question::Artist => f.artist.clone(),
        Question::Other => format!("{} by {}, from {}", f.title, f.artist, f.album),
    }
}
