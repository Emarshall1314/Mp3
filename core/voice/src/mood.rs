//! Moods and activities ("chill", "something upbeat", "music to study to"): what was said, and
//! what it means in the measurements the library already has (energy 0–1, tempo, key). There is
//! no measure of happy or sad as such: "sad" is the quieter songs in minor keys, "upbeat" the
//! livelier ones in major keys.

use crate::normalise::fold;

/// The moods voice understands, as the schema names them.
pub const MOODS: &[&str] = &[
    "chill",
    "upbeat",
    "energetic",
    "sad",
    "focus",
    "sleep",
    "party",
    "workout",
];

/// What a mood means in measurements. Unknown tempo or key doesn't rule a song out.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoodSpec {
    pub energy: (f64, f64),
    pub bpm: (f64, f64),
    /// Minor keys only (`Some(true)`), major only (`Some(false)`), or either.
    pub minor: Option<bool>,
}

pub fn spec(mood: &str) -> Option<MoodSpec> {
    let s = |energy, bpm, minor| Some(MoodSpec { energy, bpm, minor });
    match mood {
        "chill" => s((0.0, 0.45), (0.0, 115.0), None),
        "upbeat" => s((0.55, 1.0), (100.0, 999.0), Some(false)),
        "energetic" => s((0.7, 1.0), (0.0, 999.0), None),
        "sad" => s((0.0, 0.5), (0.0, 999.0), Some(true)),
        "focus" => s((0.0, 0.5), (60.0, 125.0), None),
        "sleep" => s((0.0, 0.3), (0.0, 100.0), None),
        "party" => s((0.6, 1.0), (110.0, 135.0), None),
        "workout" => s((0.7, 1.0), (120.0, 180.0), None),
        _ => None,
    }
}

/// How it's said back: "Playing chill jazz", "Playing music to focus to".
pub fn label(mood: &str, genre: Option<&str>) -> String {
    let g = genre.filter(|g| !g.is_empty());
    match (mood, g) {
        ("focus", None) => "music to focus to".to_owned(),
        ("focus", Some(g)) => format!("{g} to focus to"),
        ("sleep", None) => "music to sleep to".to_owned(),
        ("sleep", Some(g)) => format!("{g} to sleep to"),
        ("party", None) => "party music".to_owned(),
        ("workout", None) => "workout music".to_owned(),
        ("sad", None) => "sad songs".to_owned(),
        (m, None) => format!("{m} music"),
        (m, Some(g)) => format!("{m} {g}"),
    }
}

/// Words and phrases for each mood, folded. Longer phrases are tried first.
const WORDS: &[(&str, &str)] = &[
    ("chill out", "chill"),
    ("chillout", "chill"),
    ("chilled out", "chill"),
    ("chilled", "chill"),
    ("chill", "chill"),
    ("chilling", "chill"),
    ("relaxing", "chill"),
    ("relaxed", "chill"),
    ("relax", "chill"),
    ("calm", "chill"),
    ("calming", "chill"),
    ("mellow", "chill"),
    ("laid back", "chill"),
    ("peaceful", "chill"),
    ("gentle", "chill"),
    ("quiet", "chill"),
    ("soft", "chill"),
    ("easy listening", "chill"),
    ("unwind", "chill"),
    ("unwinding", "chill"),
    ("upbeat", "upbeat"),
    ("happy", "upbeat"),
    ("cheerful", "upbeat"),
    ("feel good", "upbeat"),
    ("feelgood", "upbeat"),
    ("fun", "upbeat"),
    ("positive", "upbeat"),
    ("sunny", "upbeat"),
    ("energetic", "energetic"),
    ("high energy", "energetic"),
    ("hype", "energetic"),
    ("hyped", "energetic"),
    ("intense", "energetic"),
    ("pump up", "energetic"),
    ("pumped up", "energetic"),
    ("aggressive", "energetic"),
    ("loud", "energetic"),
    ("sad", "sad"),
    ("melancholy", "sad"),
    ("melancholic", "sad"),
    ("depressing", "sad"),
    ("gloomy", "sad"),
    ("moody", "sad"),
    ("emotional", "sad"),
    ("heartbreak", "sad"),
    ("heartbroken", "sad"),
    ("somber", "sad"),
    ("sombre", "sad"),
    ("focus", "focus"),
    ("focused", "focus"),
    ("concentration", "focus"),
    ("concentrate", "focus"),
    ("study", "focus"),
    ("studying", "focus"),
    ("work", "focus"),
    ("working", "focus"),
    ("reading", "focus"),
    ("read", "focus"),
    ("sleep", "sleep"),
    ("sleepy", "sleep"),
    ("sleeping", "sleep"),
    ("bedtime", "sleep"),
    ("fall asleep", "sleep"),
    ("party", "party"),
    ("dance", "party"),
    ("dancing", "party"),
    ("danceable", "party"),
    ("club", "party"),
    ("workout", "workout"),
    ("work out", "workout"),
    ("working out", "workout"),
    ("gym", "workout"),
    ("exercise", "workout"),
    ("exercising", "workout"),
    ("running", "workout"),
    ("run", "workout"),
    ("training", "workout"),
    ("lifting", "workout"),
];

/// Words that only say "music": dropped around a mood ("chill music", "sad songs").
const FILLER: &[&str] = &[
    "music", "songs", "song", "stuff", "tunes", "tracks", "vibes", "vibe", "jams", "beats",
];

/// Genres common enough to recognise after a mood without "music" ("chill jazz").
const COMMON_GENRES: &[&str] = &[
    "jazz",
    "rock",
    "pop",
    "hip hop",
    "rap",
    "classical",
    "electronic",
    "house",
    "techno",
    "folk",
    "country",
    "metal",
    "indie",
    "soul",
    "funk",
    "blues",
    "reggae",
    "ambient",
    "lofi",
    "lo fi",
    "r and b",
    "rnb",
    "piano",
    "acoustic",
    "punk",
    "edm",
    "disco",
    "gospel",
    "latin",
];

/// The mood a whole phrase starts with, and the rest.
fn leading(words: &str) -> Option<(&'static str, &str)> {
    let mut best: Option<(&'static str, &str, usize)> = None;
    for (phrase, mood) in WORDS {
        if let Some(rest) = words.strip_prefix(phrase)
            && (rest.is_empty() || rest.starts_with(' '))
            && best.is_none_or(|b| phrase.len() > b.2)
        {
            best = Some((mood, rest.trim(), phrase.len()));
        }
    }
    best.map(|(m, r, _)| (m, r))
}

fn mood_word(words: &str) -> Option<&'static str> {
    WORDS.iter().find(|(p, _)| *p == words).map(|(_, m)| *m)
}

/// Drops "music", "songs" and the like; says whether any were there.
fn without_filler(s: &str) -> (String, bool) {
    let mut had = false;
    let kept: Vec<&str> = s
        .split_whitespace()
        .filter(|w| {
            let f = FILLER.contains(w);
            had |= f;
            !f
        })
        .collect();
    (kept.join(" "), had)
}

/// "chill music", "some chill jazz", "something upbeat", "music to study to", "songs for the
/// gym": the mood, and a genre if one was said. `loose` is true when the request said "some"
/// or "something", so whatever follows the mood is taken as a genre; otherwise only a filler
/// word or a common genre makes it a mood ("play chill bill" stays a name).
pub fn parse(body: &str, loose: bool) -> Option<(&'static str, Option<String>)> {
    let body = fold(body);
    let genre = |g: String| (!g.is_empty()).then_some(g);
    // "music for studying", "music to study to", "songs for the gym", "jazz for a party",
    // "something to relax to"
    // A leading space so "to relax to" (after "something") splits too.
    let spaced = format!(" {body}");
    for sep in [" for ", " to "] {
        if let Some((before, after)) = spaced.split_once(sep) {
            let after = after.strip_suffix(" to").unwrap_or(after);
            let after = after
                .strip_prefix("the ")
                .or_else(|| after.strip_prefix("a "))
                .unwrap_or(after);
            if let Some(m) = mood_word(after.trim()) {
                let (g, filler) = without_filler(before);
                let something = matches!(g.as_str(), "something" | "anything" | "");
                let g = if something { String::new() } else { g };
                // "Born to Run" and "Back to Black" are titles, not activities.
                if filler || something || loose || COMMON_GENRES.contains(&g.as_str()) {
                    return Some((m, genre(g)));
                }
            }
        }
    }
    // "chill music", "relaxing piano music", "upbeat", "sad songs"
    let (m, rest) = leading(&body)?;
    let (g, filler) = without_filler(rest);
    // "Work", "Happy" and "Run" alone are songs; "some happy stuff" is a mood.
    if loose || filler || COMMON_GENRES.contains(&g.as_str()) {
        return Some((m, genre(g)));
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moods_and_genres_from_what_was_said() {
        let p = |s: &str, loose| parse(s, loose);
        assert_eq!(p("chill music", false), Some(("chill", None)));
        assert_eq!(p("chill", true), Some(("chill", None)));
        assert_eq!(p("chill jazz", false), Some(("chill", Some("jazz".into()))));
        assert_eq!(
            p("relaxing piano music", false),
            Some(("chill", Some("piano".into())))
        );
        assert_eq!(p("upbeat", true), Some(("upbeat", None)));
        assert_eq!(p("music to study to", false), Some(("focus", None)));
        assert_eq!(p("songs for the gym", false), Some(("workout", None)));
        assert_eq!(
            p("jazz for a party", false),
            Some(("party", Some("jazz".into())))
        );
        assert_eq!(p("something to relax to", true), Some(("chill", None)));
        assert_eq!(p("sad songs", false), Some(("sad", None)));
        assert_eq!(
            p("chilled out electronic music", false),
            Some(("chill", Some("electronic".into())))
        );
        // A name that merely starts with a mood word stays a name.
        assert_eq!(p("chill bill", false), None);
        assert_eq!(p("work", false), None);
        assert_eq!(p("happy", false), None);
        assert_eq!(p("born to run", false), None);
        assert_eq!(p("back to black", false), None);
        assert_eq!(p("happy birthday", false), None);
        assert_eq!(p("radiohead", true), None);
    }

    #[test]
    fn every_mood_has_a_meaning_and_a_label() {
        for m in MOODS {
            assert!(spec(m).is_some(), "{m}");
            assert!(!label(m, None).is_empty());
        }
    }
}
