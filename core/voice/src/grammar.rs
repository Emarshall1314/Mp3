//! The fast path: common commands understood on the device, instantly, with no AI. Names are
//! left as spoken; [`crate::resolve`] matches them against the library.

use crate::normalise::fold;
use crate::schema::{Action, Intent, Kind, Question};

/// Understands `transcript`, or returns `None` for the AI path.
pub fn parse(transcript: &str) -> Option<Intent> {
    let t = fold(transcript);
    let t = strip_politeness(&t);
    if t.is_empty() {
        return None;
    }
    simple(t)
        .or_else(|| volume(t))
        .or_else(|| rate(t))
        .or_else(|| sleep(t))
        .or_else(|| question(t))
        .or_else(|| edits(t))
        .or_else(|| devices(t))
        .or_else(|| mixes(t))
        .or_else(|| queue(t))
        .or_else(|| play(t))
}

fn strip_politeness(t: &str) -> &str {
    let mut t = t.trim();
    loop {
        let before = t;
        for p in [
            "hey cadenza ",
            "cadenza ",
            "ok ",
            "okay ",
            "please ",
            "can you ",
            "could you ",
            "would you ",
            "i want to ",
            "i would like to ",
            "id like to ",
            "lets ",
            "let s ",
            "just ",
        ] {
            if let Some(rest) = t.strip_prefix(p) {
                t = rest.trim();
            }
        }
        for s in [" please", " thanks", " thank you", " now", " for me"] {
            if let Some(rest) = t.strip_suffix(s) {
                t = rest.trim();
            }
        }
        if t == before {
            return t;
        }
    }
}

fn one_of(t: &str, options: &[&str]) -> bool {
    options.contains(&t)
}

fn simple(t: &str) -> Option<Intent> {
    let action = if one_of(
        t,
        &[
            "pause",
            "pause it",
            "pause the music",
            "pause music",
            "pause playback",
            "stop",
            "stop the music",
            "stop playing",
            "stop music",
            "hold on",
            "be quiet",
            "silence",
        ],
    ) {
        Action::Pause
    } else if one_of(
        t,
        &[
            "play",
            "resume",
            "continue",
            "unpause",
            "keep playing",
            "carry on",
            "play music",
            "resume playback",
            "start playing",
        ],
    ) {
        Action::Resume
    } else if one_of(
        t,
        &[
            "next",
            "skip",
            "next track",
            "next song",
            "skip this",
            "skip this song",
            "skip track",
            "skip song",
            "skip it",
            "play the next song",
            "play next song",
            "next 1",
        ],
    ) {
        Action::Next
    } else if one_of(
        t,
        &[
            "back",
            "previous",
            "go back",
            "previous track",
            "previous song",
            "last song",
            "play the previous song",
            "play the last song",
            "back 1",
        ],
    ) {
        Action::Previous
    } else if one_of(t, &["mute", "mute it", "mute the music"]) {
        Action::Mute
    } else if one_of(
        t,
        &[
            "shuffle on",
            "turn on shuffle",
            "turn shuffle on",
            "shuffle",
            "start shuffling",
            "enable shuffle",
        ],
    ) {
        Action::ShuffleOn
    } else if one_of(
        t,
        &[
            "shuffle off",
            "turn off shuffle",
            "turn shuffle off",
            "stop shuffling",
            "disable shuffle",
            "no shuffle",
        ],
    ) {
        Action::ShuffleOff
    } else if one_of(
        t,
        &[
            "repeat",
            "repeat on",
            "repeat all",
            "turn on repeat",
            "turn repeat on",
            "loop",
            "repeat the queue",
        ],
    ) {
        Action::RepeatAll
    } else if one_of(
        t,
        &[
            "repeat 1",
            "repeat this",
            "repeat this song",
            "repeat this track",
            "repeat the song",
            "loop this song",
            "loop this",
            "repeat song",
            "repeat track",
        ],
    ) {
        Action::RepeatOne
    } else if one_of(
        t,
        &[
            "repeat off",
            "turn off repeat",
            "turn repeat off",
            "stop repeating",
            "no repeat",
            "dont repeat",
        ],
    ) {
        Action::RepeatOff
    } else if one_of(
        t,
        &[
            "favourite",
            "favorite",
            "favourite this",
            "favorite this",
            "like this",
            "love this",
            "i like this",
            "i love this",
            "like this song",
            "love this song",
            "favourite this song",
            "favorite this song",
            "add this to favourites",
            "add this to favorites",
            "add to favourites",
            "add to favorites",
            "heart this",
        ],
    ) {
        Action::Favourite
    } else if one_of(
        t,
        &[
            "unfavourite",
            "unfavorite",
            "unfavourite this",
            "unfavorite this",
            "remove from favourites",
            "remove from favorites",
            "remove this from favourites",
            "remove this from favorites",
            "unlike this",
            "i dont like this",
        ],
    ) {
        Action::Unfavourite
    } else if one_of(
        t,
        &[
            "whats playing",
            "what is playing",
            "whats this",
            "what is this",
            "what song is this",
            "whats this song",
            "what is this song",
            "who is this",
            "who is playing",
            "whos this",
            "who sings this",
            "what am i listening to",
            "whats on",
        ],
    ) {
        Action::WhatsPlaying
    } else if one_of(
        t,
        &[
            "stop after this song",
            "stop after this track",
            "stop after this 1",
            "stop after the current song",
            "stop after this",
        ],
    ) {
        Action::StopAfterTrack
    } else if one_of(
        t,
        &[
            "stop after this album",
            "stop after the album",
            "stop at the end of the album",
            "stop after the current album",
        ],
    ) {
        Action::StopAfterAlbum
    } else if one_of(
        t,
        &[
            "cancel sleep",
            "cancel the sleep timer",
            "cancel sleep timer",
            "turn off the sleep timer",
            "turn off sleep timer",
            "no sleep timer",
            "stop the sleep timer",
        ],
    ) {
        Action::CancelSleep
    } else if one_of(
        t,
        &[
            "never play this in mixes",
            "never put this in mixes",
            "keep this out of mixes",
            "no more of this in mixes",
            "never in mixes",
            "dont play this in mixes",
            "never play this in a mix",
        ],
    ) {
        return Some(Intent::new(Action::NeverInMixes).with_kind(Kind::CurrentTrack, None));
    } else if one_of(
        t,
        &[
            "fix my tags",
            "repair my library",
            "fix my library",
            "open repair",
            "repair",
            "fix the tags",
            "repair tags",
            "fix tags",
        ],
    ) {
        Action::OpenRepair
    } else {
        let rest = t
            .strip_prefix("add this album next")
            .or_else(|| t.strip_prefix("play this album next"))?;
        return rest
            .is_empty()
            .then(|| Intent::new(Action::PlayNext).with_kind(Kind::CurrentAlbum, None));
    };
    Some(Intent::new(action))
}

fn number_in(t: &str) -> Option<f64> {
    t.split_whitespace().find_map(|w| w.parse::<f64>().ok())
}

fn volume(t: &str) -> Option<Intent> {
    if one_of(
        t,
        &[
            "volume up",
            "louder",
            "turn it up",
            "turn up the volume",
            "turn the volume up",
            "increase volume",
            "increase the volume",
            "make it louder",
            "a bit louder",
            "up the volume",
            "turn up",
        ],
    ) {
        return Some(Intent::new(Action::VolumeUp));
    }
    if one_of(
        t,
        &[
            "volume down",
            "quieter",
            "softer",
            "turn it down",
            "turn down the volume",
            "turn the volume down",
            "decrease volume",
            "decrease the volume",
            "lower the volume",
            "make it quieter",
            "a bit quieter",
            "turn down",
        ],
    ) {
        return Some(Intent::new(Action::VolumeDown));
    }
    let rest = [
        "set the volume to ",
        "set volume to ",
        "set volume ",
        "volume to ",
        "volume ",
        "turn the volume to ",
        "turn volume to ",
        "turn it to ",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(p))?;
    let rest = rest
        .trim_end_matches(" percent")
        .trim_end_matches(" %")
        .trim();
    let n: f64 = rest.parse().ok()?;
    let mut i = Intent::new(Action::SetVolume);
    i.number = Some(n.clamp(0.0, 100.0));
    Some(i)
}

fn rate(t: &str) -> Option<Intent> {
    let rest = [
        "rate this ",
        "rate this song ",
        "rate it ",
        "give this ",
        "give it ",
        "rate ",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(p))?;
    if !(rest.ends_with(" stars") || rest.ends_with(" star")) {
        return None;
    }
    let n = number_in(rest)?;
    let mut i = Intent::new(Action::Rate).with_kind(Kind::CurrentTrack, None);
    i.number = Some(n.clamp(0.0, 5.0));
    Some(i)
}

fn duration_minutes(rest: &str) -> Option<f64> {
    let words: Vec<&str> = rest.split_whitespace().collect();
    let mut total = 0.0;
    let mut seen = false;
    let mut i = 0;
    while i < words.len() {
        match (words[i], words.get(i + 1).copied()) {
            ("an" | "a" | "1", Some("hour")) => {
                total += 60.0;
                seen = true;
                i += 2;
            }
            ("a", Some("half")) | ("half", Some("hour")) => {
                total += 30.0;
                seen = true;
                i += 2;
            }
            ("half", Some("an" | "a")) if words.get(i + 2) == Some(&"hour") => {
                total += 30.0;
                seen = true;
                i += 3;
            }
            (n, Some(unit)) if n.parse::<f64>().is_ok() => {
                let n: f64 = n.parse().unwrap_or(0.0);
                if unit.starts_with("hour") {
                    total += n * 60.0;
                } else if unit.starts_with("min") {
                    total += n;
                } else {
                    return None;
                }
                seen = true;
                i += 2;
            }
            ("and", _) => i += 1,
            ("hour", _) if seen => i += 1,
            _ => return None,
        }
    }
    seen.then_some(total)
}

fn sleep(t: &str) -> Option<Intent> {
    let rest = [
        "sleep in ",
        "sleep timer ",
        "set a sleep timer for ",
        "set sleep timer for ",
        "set the sleep timer for ",
        "sleep timer for ",
        "stop in ",
        "stop playing in ",
        "stop the music in ",
        "pause in ",
        "turn off in ",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(p))?;
    let minutes = duration_minutes(rest)?;
    let mut i = Intent::new(Action::Sleep);
    i.minutes = Some(minutes);
    Some(i)
}

fn question(t: &str) -> Option<Intent> {
    let q = if one_of(
        t,
        &[
            "who produced this",
            "who produced this song",
            "who produced this album",
            "whos the producer",
            "who is the producer",
            "who was the producer",
        ],
    ) {
        Question::Producer
    } else if one_of(
        t,
        &[
            "who wrote this",
            "who composed this",
            "whos the composer",
            "who is the composer",
            "who wrote this song",
        ],
    ) {
        Question::Composer
    } else if one_of(
        t,
        &[
            "what year is this",
            "what year is this from",
            "when was this released",
            "when is this from",
            "what year was this released",
            "how old is this",
        ],
    ) {
        Question::Year
    } else if one_of(
        t,
        &[
            "what format is this",
            "what quality is this",
            "what bit rate is this",
            "what bitrate is this",
            "is this lossless",
            "what sample rate is this",
            "what file is this",
            "what codec is this",
            "what resolution is this",
        ],
    ) {
        Question::Format
    } else if one_of(
        t,
        &[
            "what label is this",
            "what label is this on",
            "which label is this",
            "who released this",
        ],
    ) {
        Question::Label
    } else if one_of(
        t,
        &[
            "what genre is this",
            "what kind of music is this",
            "what style is this",
        ],
    ) {
        Question::Genre
    } else if one_of(
        t,
        &[
            "what album is this",
            "what album is this from",
            "which album is this",
            "what album is this on",
        ],
    ) {
        Question::Album
    } else if one_of(
        t,
        &[
            "who is the artist",
            "whos the artist",
            "what artist is this",
            "which artist is this",
            "what band is this",
            "who sings this song",
        ],
    ) {
        Question::Artist
    } else {
        return None;
    };
    let mut i = Intent::new(Action::Question).with_kind(Kind::CurrentTrack, None);
    i.question = Some(q);
    Some(i)
}

fn edits(t: &str) -> Option<Intent> {
    // "add this to Road Trip", "add this song to the playlist Road Trip".
    let rest = [
        "add this song to ",
        "add this track to ",
        "add this to ",
        "put this in ",
        "put this on ",
        "save this to ",
        "add it to ",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(p))?;
    if rest.contains("queue")
        || rest == "favourites"
        || rest == "favorites"
        || rest == "my favourites"
        || rest == "my favorites"
    {
        return None;
    }
    let name = rest
        .strip_prefix("the playlist ")
        .or_else(|| rest.strip_prefix("playlist "))
        .or_else(|| rest.strip_prefix("my playlist "))
        .or_else(|| rest.strip_prefix("my "))
        .or_else(|| rest.strip_prefix("the "))
        .unwrap_or(rest);
    let name = name.strip_suffix(" playlist").unwrap_or(name).trim();
    if name.is_empty() {
        return None;
    }
    let mut i = Intent::new(Action::AddToPlaylist).with_kind(Kind::CurrentTrack, None);
    i.playlist = Some(name.to_owned());
    Some(i)
}

fn devices(t: &str) -> Option<Intent> {
    let device_name = |s: &str| {
        let s = s.trim();
        let s = s
            .strip_prefix("the ")
            .or_else(|| s.strip_prefix("my "))
            .unwrap_or(s);
        s.strip_suffix(" device").unwrap_or(s).trim().to_owned()
    };
    for (prefix, action) in [
        ("play this on ", Action::PlayOnDevice),
        ("move this to ", Action::PlayOnDevice),
        ("send this to ", Action::PlayOnDevice),
        ("switch to ", Action::PlayOnDevice),
        ("play it on ", Action::PlayOnDevice),
        ("continue on ", Action::PlayOnDevice),
        ("pause the music on ", Action::PauseDevice),
        ("pause music on ", Action::PauseDevice),
        ("resume the music on ", Action::ResumeDevice),
        ("resume on ", Action::ResumeDevice),
        ("continue from ", Action::ContinueHere),
        ("bring the music from ", Action::ContinueHere),
        ("take over from ", Action::ContinueHere),
        ("play here from ", Action::ContinueHere),
    ] {
        if let Some(rest) = t.strip_prefix(prefix) {
            let mut i = Intent::new(action);
            i.device = Some(device_name(rest));
            return Some(i);
        }
    }
    // "pause the desktop" / "resume the phone": a device only if the rest names one, which
    // resolve checks; plain "pause" was handled above.
    for (prefix, action) in [
        ("pause the ", Action::PauseDevice),
        ("resume the ", Action::ResumeDevice),
        ("pause my ", Action::PauseDevice),
    ] {
        if let Some(rest) = t.strip_prefix(prefix) {
            let mut i = Intent::new(action);
            i.device = Some(device_name(rest));
            return Some(i);
        }
    }
    None
}

fn mixes(t: &str) -> Option<Intent> {
    // "steady tempo 170 for 30 minutes"
    if let Some(rest) = t
        .strip_prefix("steady tempo ")
        .or_else(|| t.strip_prefix("play a steady tempo of "))
        .or_else(|| t.strip_prefix("steady tempo at "))
    {
        let mut words = rest.split_whitespace();
        let bpm: f64 = words.next()?.parse().ok()?;
        let rest: Vec<&str> = words.collect();
        let rest = rest.join(" ");
        let rest = rest.trim_start_matches("bpm").trim();
        let mut i = Intent::new(Action::SteadyTempo);
        i.number = Some(bpm);
        if let Some(d) = rest.strip_prefix("for ") {
            i.minutes = Some(duration_minutes(d)?);
        } else if !rest.is_empty() {
            return None;
        }
        return Some(i);
    }
    if one_of(
        t,
        &[
            "make a common thread mix from this song",
            "make a common thread mix from this",
            "common thread from this song",
            "common thread mix from this",
            "make a common thread mix",
            "common thread",
            "start a common thread mix from this song",
        ],
    ) {
        return Some(Intent::new(Action::CommonThread).with_kind(Kind::CurrentTrack, None));
    }
    let rest = [
        "start the ",
        "start my ",
        "start ",
        "play the mix ",
        "play my mix ",
    ]
    .iter()
    .find_map(|p| t.strip_prefix(p))?;
    let name = rest.strip_suffix(" mix").unwrap_or(rest).trim();
    if name.is_empty() || name == "playing" || name == "music" {
        return None;
    }
    let mut i = Intent::new(Action::StartMix);
    i.mix = Some(name.to_owned());
    Some(i)
}

fn queue(t: &str) -> Option<Intent> {
    // "play X next", "add X next", "queue X", "add X to the queue", "play X after this".
    let (body, action) = if let Some(b) = t
        .strip_suffix(" next")
        .or_else(|| t.strip_suffix(" after this"))
    {
        let b = b
            .strip_prefix("play ")
            .or_else(|| b.strip_prefix("add "))
            .or_else(|| b.strip_prefix("queue "))?;
        (b, Action::PlayNext)
    } else if let Some(b) = t
        .strip_prefix("queue up ")
        .or_else(|| t.strip_prefix("queue "))
    {
        (b, Action::PlayLater)
    } else if let Some(b) = t.strip_prefix("add ") {
        let b = b
            .strip_suffix(" to the queue")
            .or_else(|| b.strip_suffix(" to queue"))
            .or_else(|| b.strip_suffix(" to the end of the queue"))
            .or_else(|| b.strip_suffix(" to my queue"))?;
        (b, Action::PlayLater)
    } else {
        let b = t
            .strip_prefix("play ")
            .and_then(|b| b.strip_suffix(" later"))?;
        (b, Action::PlayLater)
    };
    let mut i = target(body)?;
    i.action = Some(action);
    Some(i)
}

fn play(t: &str) -> Option<Intent> {
    let (body, action) = if let Some(b) = t.strip_prefix("shuffle ") {
        (b, Action::Shuffle)
    } else {
        let b = t
            .strip_prefix("play ")
            .or_else(|| t.strip_prefix("put on "))
            .or_else(|| t.strip_prefix("listen to "))?;
        if let Some(b) = b
            .strip_suffix(" on shuffle")
            .or_else(|| b.strip_suffix(" shuffled"))
        {
            (b, Action::Shuffle)
        } else {
            (b, Action::Play)
        }
    };
    let mut i = target(body)?;
    i.action = Some(action);
    Some(i)
}

/// The thing in "play the album OK Computer by Radiohead".
fn target(body: &str) -> Option<Intent> {
    let body = body.trim();
    let body = body.strip_prefix("me ").unwrap_or(body);
    // "some X", "something X": a style or a feeling more likely than one song's name.
    let (body, loose) = match ["some ", "a bit of ", "something ", "anything "]
        .iter()
        .find_map(|p| body.strip_prefix(p))
    {
        Some(rest) => (rest.trim(), true),
        None => (body, false),
    };
    if body.is_empty() {
        return None;
    }
    let current = match body {
        "this" | "this song" | "this track" | "it" => Some(Kind::CurrentTrack),
        "this album"
        | "the album"
        | "the whole album"
        | "the rest of the album"
        | "the rest of this album" => Some(Kind::CurrentAlbum),
        "this artist"
        | "more by this artist"
        | "more from this artist"
        | "more of this artist"
        | "more like this artist" => Some(Kind::CurrentArtist),
        _ => None,
    };
    if let Some(kind) = current {
        return Some(Intent::default().with_kind(kind, None));
    }
    // "A random album by D12", "any song by Eminem", "a random D12 album": one of theirs.
    if let Some(i) = random_by(body) {
        return Some(i);
    }
    // Decades and genres: "90s jazz", "jazz from the 90s", "1990s rock".
    if let Some((decade, genre)) = decade_genre(body) {
        let mut i = Intent::default().with_kind(Kind::Decade, genre.as_deref());
        i.decade = Some(decade);
        return Some(i);
    }
    // Feelings and activities: "chill music", "something upbeat", "music to study to".
    if let Some((mood, genre)) = crate::mood::parse(body, loose) {
        let mut i = Intent::default().with_kind(Kind::Mood, genre.as_deref());
        i.mood = Some(mood.to_owned());
        return Some(i);
    }
    let mut kind = None;
    let mut name = body;
    for (prefix, k) in [
        ("the album ", Kind::Album),
        ("album ", Kind::Album),
        ("the record ", Kind::Album),
        ("the song ", Kind::Track),
        ("song ", Kind::Track),
        ("the track ", Kind::Track),
        ("track ", Kind::Track),
        ("the playlist ", Kind::Playlist),
        ("playlist ", Kind::Playlist),
        ("my playlist ", Kind::Playlist),
        ("the artist ", Kind::Artist),
        ("artist ", Kind::Artist),
        ("the band ", Kind::Artist),
        ("music by ", Kind::Artist),
        ("songs by ", Kind::Artist),
        ("something by ", Kind::Artist),
        ("anything by ", Kind::Artist),
        ("the genre ", Kind::Genre),
        ("genre ", Kind::Genre),
    ] {
        if let Some(rest) = name.strip_prefix(prefix) {
            kind = Some(k);
            name = rest;
            break;
        }
    }
    if kind.is_none() {
        for (suffix, k) in [
            (" album", Kind::Album),
            (" playlist", Kind::Playlist),
            (" mix", Kind::Mix),
            (" music", Kind::Genre),
        ] {
            if let Some(rest) = name.strip_suffix(suffix)
                && !rest.is_empty()
            {
                kind = Some(k);
                name = rest;
                break;
            }
        }
    }
    let (name, artist) = match name.rsplit_once(" by ") {
        Some((n, a)) if !n.is_empty() && !a.is_empty() => (n, Some(a)),
        _ => (name, None),
    };
    // "Some rock and roll": a genre first, if there's one like it; else anything by that name.
    let kind = match kind {
        None if loose && artist.is_none() => Some(Kind::Search),
        k => k,
    };
    Some(Intent {
        kind,
        name: Some(name.trim().to_owned()),
        artist: artist.map(|a| a.trim().to_owned()),
        ..Intent::default()
    })
}

/// "A random album by X" and the like: an album or song of the artist's, no name given.
fn random_by(body: &str) -> Option<Intent> {
    let of = |kind: Kind, artist: &str| {
        let artist = artist.trim();
        (!artist.is_empty()).then(|| Intent {
            kind: Some(kind),
            artist: Some(artist.to_owned()),
            ..Intent::default()
        })
    };
    let kind_of = |w: &str| match w {
        "album" | "record" => Some(Kind::Album),
        "song" | "track" => Some(Kind::Track),
        _ => None,
    };
    let lead = ["a random ", "random ", "any ", "an ", "a ", "one ", "1 "];
    // "a random album by X" / "an album from X" / "any of the albums by X"
    for l in lead.iter().chain(["any of the ", "one of the "].iter()) {
        let Some(rest) = body.strip_prefix(l) else {
            continue;
        };
        let rest = rest.strip_prefix("random ").unwrap_or(rest);
        for sep in [" by ", " from ", " of "] {
            if let Some((what, artist)) = rest.split_once(sep)
                && let Some(kind) = kind_of(what.strip_suffix('s').unwrap_or(what))
            {
                return of(kind, artist);
            }
        }
    }
    // "a random X album", "any X song" (only with "random" or "any": "a Radiohead album" is
    // too close to an album's own name).
    for l in ["a random ", "random ", "any "] {
        let Some(rest) = body.strip_prefix(l) else {
            continue;
        };
        if let Some((artist, what)) = rest.rsplit_once(' ')
            && let Some(kind) = kind_of(what)
        {
            return of(kind, artist);
        }
    }
    None
}

fn decade_of(word: &str) -> Option<i64> {
    let digits = word.strip_suffix('s')?;
    let n: i64 = digits.parse().ok()?;
    match digits.len() {
        2 if n % 10 == 0 => Some(if n >= 30 { 1900 + n } else { 2000 + n }),
        4 if n % 10 == 0 && (1900..=2090).contains(&n) => Some(n),
        _ => None,
    }
}

fn decade_genre(body: &str) -> Option<(i64, Option<String>)> {
    let words: Vec<&str> = body.split_whitespace().collect();
    // "90s jazz" / "the 90s" / "jazz from the 90s"
    let pos = words.iter().position(|w| decade_of(w).is_some())?;
    let decade = decade_of(words[pos])?;
    let before: Vec<&str> = words[..pos]
        .iter()
        .copied()
        .filter(|w| {
            !matches!(
                *w,
                "the" | "from" | "of" | "in" | "music" | "songs" | "stuff"
            )
        })
        .collect();
    let after: Vec<&str> = words[pos + 1..]
        .iter()
        .copied()
        .filter(|w| *w != "music")
        .collect();
    let genre: Vec<&str> = before.into_iter().chain(after).collect();
    let genre = (!genre.is_empty()).then(|| genre.join(" "));
    Some((decade, genre))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transport() {
        assert_eq!(parse("Pause").unwrap().action, Some(Action::Pause));
        assert_eq!(
            parse("skip this song please").unwrap().action,
            Some(Action::Next)
        );
        assert_eq!(
            parse("Hey Cadenza, go back").unwrap().action,
            Some(Action::Previous)
        );
        let v = parse("set the volume to seventy percent").unwrap();
        assert_eq!((v.action, v.number), (Some(Action::SetVolume), Some(70.0)));
        assert_eq!(parse("turn it up").unwrap().action, Some(Action::VolumeUp));
        assert_eq!(
            parse("repeat this song").unwrap().action,
            Some(Action::RepeatOne)
        );
    }

    #[test]
    fn targets() {
        let i = parse("play OK Computer by Radiohead").unwrap();
        assert_eq!(i.action, Some(Action::Play));
        assert_eq!(i.name.as_deref(), Some("ok computer"));
        assert_eq!(i.artist.as_deref(), Some("radiohead"));
        let i = parse("play some 90s jazz").unwrap();
        assert_eq!(
            (i.kind, i.decade, i.name.as_deref()),
            (Some(Kind::Decade), Some(1990), Some("jazz"))
        );
        let i = parse("add this album next").unwrap();
        assert_eq!(
            (i.action, i.kind),
            (Some(Action::PlayNext), Some(Kind::CurrentAlbum))
        );
        let i = parse("sleep in 30 minutes").unwrap();
        assert_eq!((i.action, i.minutes), (Some(Action::Sleep), Some(30.0)));
        let i = parse("sleep in an hour and a half").unwrap();
        assert_eq!(i.minutes, Some(90.0));
        let i = parse("start Wind Down").unwrap();
        assert_eq!(
            (i.action, i.mix.as_deref()),
            (Some(Action::StartMix), Some("wind down"))
        );
        let i = parse("steady tempo 170 for 30 minutes").unwrap();
        assert_eq!((i.number, i.minutes), (Some(170.0), Some(30.0)));
        let i = parse("add this to Road Trip").unwrap();
        assert_eq!(
            (i.action, i.playlist.as_deref()),
            (Some(Action::AddToPlaylist), Some("road trip"))
        );
        let i = parse("rate this five stars").unwrap();
        assert_eq!((i.action, i.number), (Some(Action::Rate), Some(5.0)));
        let i = parse("play this on the desktop").unwrap();
        assert_eq!(
            (i.action, i.device.as_deref()),
            (Some(Action::PlayOnDevice), Some("desktop"))
        );
        let i = parse("who produced this?").unwrap();
        assert_eq!(i.question, Some(Question::Producer));
    }

    #[test]
    fn loose_requests_go_to_ai() {
        assert!(parse("I fancy something mellow for a rainy afternoon").is_none());
        assert!(parse("").is_none());
    }
}
