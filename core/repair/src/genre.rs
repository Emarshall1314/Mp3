//! Genres that don't fit the music: "Rock" on a Rammstein album, "Pop" on a film score.
//!
//! The evidence is MusicBrainz's: the genres its users voted for the album (its release group)
//! and for the album's artist, and the release group's type (a "Soundtrack" is a soundtrack
//! whoever wrote it). Offline, an album titled "Original Motion Picture Score" is one too.
//!
//! Genres are proposed as broad families (Metal, Rock, Hip-Hop, Soundtrack…), spelled as the
//! owner's genre list or library already spells them, unless the style guide asks for
//! MusicBrainz's specific genre ("Industrial Metal"). A genre already in the right family is left
//! alone, so "Industrial Metal" is never flattened to "Metal".

use std::collections::BTreeMap;

use crate::model::{Album, Change, Check, Confidence, Finding, Source};
use crate::musicbrainz::{Genre, Release};
use crate::style::Style;

/// The broad genres proposed, in the spelling used when the library has none of its own.
pub const FAMILIES: &[&str] = &[
    "Metal",
    "Rock",
    "Punk",
    "Pop",
    "Hip-Hop",
    "R&B",
    "Electronic",
    "Jazz",
    "Blues",
    "Classical",
    "Soundtrack",
    "Country",
    "Folk",
    "Reggae",
    "Latin",
    "Gospel",
    "World",
];

/// Whole genre names whose family the words alone don't give away.
const NAMED: &[(&str, &str)] = &[
    ("neue deutsche harte", "Metal"),
    ("djent", "Metal"),
    ("grindcore", "Metal"),
    ("deathcore", "Metal"),
    ("metalcore", "Metal"),
    ("doom", "Metal"),
    ("sludge", "Metal"),
    ("grunge", "Rock"),
    ("shoegaze", "Rock"),
    ("emo", "Rock"),
    ("post-punk", "Rock"),
    ("new wave", "Rock"),
    ("britpop", "Rock"),
    ("indie", "Rock"),
    ("alternative", "Rock"),
    ("krautrock", "Rock"),
    ("hardcore", "Punk"),
    ("trap", "Hip-Hop"),
    ("drill", "Hip-Hop"),
    ("grime", "Hip-Hop"),
    ("g-funk", "Hip-Hop"),
    ("boom bap", "Hip-Hop"),
    ("horrorcore", "Hip-Hop"),
    ("crunk", "Hip-Hop"),
    ("film score", "Soundtrack"),
    ("soundtrack", "Soundtrack"),
    ("video game music", "Soundtrack"),
    ("television music", "Soundtrack"),
    ("show tunes", "Soundtrack"),
    ("musical", "Soundtrack"),
    ("score", "Soundtrack"),
    ("motown", "R&B"),
    ("new jack swing", "R&B"),
    ("disco", "Pop"),
    ("schlager", "Pop"),
    ("chanson", "Pop"),
    ("ambient", "Electronic"),
    ("idm", "Electronic"),
    ("edm", "Electronic"),
    ("dubstep", "Electronic"),
    ("drum and bass", "Electronic"),
    ("jungle", "Electronic"),
    ("breakbeat", "Electronic"),
    ("downtempo", "Electronic"),
    ("trip hop", "Electronic"),
    ("synthwave", "Electronic"),
    ("vaporwave", "Electronic"),
    ("bebop", "Jazz"),
    ("swing", "Jazz"),
    ("big band", "Jazz"),
    ("bossa nova", "Latin"),
    ("reggaeton", "Latin"),
    ("salsa", "Latin"),
    ("bachata", "Latin"),
    ("cumbia", "Latin"),
    ("merengue", "Latin"),
    ("tango", "Latin"),
    ("baroque", "Classical"),
    ("opera", "Classical"),
    ("romanticism", "Classical"),
    ("chamber music", "Classical"),
    ("choral", "Classical"),
    ("orchestral", "Classical"),
    ("symphony", "Classical"),
    ("minimalism", "Classical"),
    ("bluegrass", "Country"),
    ("americana", "Folk"),
    ("singer-songwriter", "Folk"),
    ("ska", "Reggae"),
    ("dub", "Reggae"),
    ("dancehall", "Reggae"),
    ("rocksteady", "Reggae"),
    ("afrobeat", "World"),
    ("afrobeats", "World"),
    ("highlife", "World"),
    ("flamenco", "World"),
    ("christian", "Gospel"),
    ("worship", "Gospel"),
];

/// Words that settle the family wherever they appear: "rap metal" is metal, "pop punk" punk.
const STRONG: &[(&str, &str)] = &[
    ("metal", "Metal"),
    ("hip hop", "Hip-Hop"),
    ("hip-hop", "Hip-Hop"),
    ("rap", "Hip-Hop"),
    ("punk", "Punk"),
    ("soundtrack", "Soundtrack"),
    ("classical", "Classical"),
];

/// Words that give the family unless the name ends in rock or pop ("folk rock" is rock).
const WEAK: &[(&str, &str)] = &[
    ("jazz", "Jazz"),
    ("blues", "Blues"),
    ("country", "Country"),
    ("gospel", "Gospel"),
    ("reggae", "Reggae"),
    ("r&b", "R&B"),
    ("rnb", "R&B"),
    ("soul", "R&B"),
    ("funk", "R&B"),
    ("house", "Electronic"),
    ("techno", "Electronic"),
    ("trance", "Electronic"),
    ("electro", "Electronic"),
    ("electronic", "Electronic"),
    ("electronica", "Electronic"),
    ("latin", "Latin"),
    ("folk", "Folk"),
];

/// The broad family of a genre name, if it has one ("industrial metal" → Metal, "synth-pop" →
/// Pop, "pop rock" → Rock). Names like "industrial" or "experimental" have none.
pub fn family(name: &str) -> Option<&'static str> {
    let n = fold(name);
    if n.is_empty() {
        return None;
    }
    if let Some(f) = FAMILIES.iter().find(|f| fold(f) == n) {
        return Some(f);
    }
    if let Some((_, f)) = NAMED.iter().find(|(k, _)| *k == n) {
        return Some(f);
    }
    let words: Vec<&str> = n.split([' ', '/']).filter(|w| !w.is_empty()).collect();
    let has = |w: &str| {
        if w.contains(' ') {
            n.contains(w)
        } else {
            words
                .iter()
                .any(|x| *x == w || x.split('-').any(|p| p == w))
        }
    };
    if let Some((_, f)) = STRONG.iter().find(|(w, _)| has(w)) {
        return Some(f);
    }
    // The last word names the kind: "pop rock" is rock, "dance-pop" and "synthpop" pop.
    let last = words.last()?.rsplit('-').next()?;
    if last.ends_with("rock") {
        return Some("Rock");
    }
    if last.ends_with("pop") {
        return Some("Pop");
    }
    if let Some((_, f)) = WEAK.iter().find(|(w, _)| has(w)) {
        return Some(f);
    }
    NAMED.iter().find(|(k, _)| *k == last).map(|(_, f)| *f)
}

/// Lower case, accents dropped ("härte" → "harte"), spaces collapsed.
fn fold(s: &str) -> String {
    let s: String = s
        .to_lowercase()
        .chars()
        .map(|c| match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' => 'a',
            'è' | 'é' | 'ê' | 'ë' => 'e',
            'ì' | 'í' | 'î' | 'ï' => 'i',
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ù' | 'ú' | 'û' | 'ü' => 'u',
            '_' => ' ',
            '‐' | '‑' | '–' => '-',
            c => c,
        })
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What MusicBrainz says an album's genre is.
#[derive(Debug, Clone, PartialEq)]
pub struct Verdict {
    /// The broad family.
    pub family: &'static str,
    /// The most-voted specific genre in that family ("industrial metal"), when there is one.
    pub specific: Option<String>,
    pub confidence: Confidence,
    /// One line: the evidence.
    pub why: String,
}

/// Each genre's share of its list's votes, counted towards its family.
fn shares(genres: &[Genre], weight: f64, into: &mut BTreeMap<&'static str, f64>) -> u32 {
    let total: u32 = genres.iter().map(|g| g.count.max(1)).sum();
    if total == 0 {
        return 0;
    }
    for g in genres {
        if let Some(f) = family(&g.name) {
            *into.entry(f).or_default() += weight * f64::from(g.count.max(1)) / f64::from(total);
        }
    }
    total
}

/// The album's genre from a looked-up release (with `genres`): a release group typed
/// "Soundtrack" is a soundtrack; otherwise the family with most votes, the album's own votes
/// counting more than its artist's. `None` when there are too few votes or no clear winner.
pub fn from_release(release: &Release) -> Option<Verdict> {
    let group = release.release_group.as_ref();
    if group.is_some_and(|g| g.secondary_types.iter().any(|t| t == "Soundtrack")) {
        return Some(Verdict {
            family: "Soundtrack",
            specific: None,
            confidence: Confidence::High,
            why: format!("MusicBrainz lists “{}” as a soundtrack", release.title),
        });
    }
    let album: &[Genre] = group.map_or(&[], |g| g.genres.as_slice());
    let artist: Vec<Genre> = release
        .artist_credit
        .iter()
        .filter_map(|c| c.artist.as_ref())
        .flat_map(|a| a.genres.iter().cloned())
        .collect();
    let mut score: BTreeMap<&'static str, f64> = BTreeMap::new();
    let album_votes = shares(album, 0.6, &mut score);
    let artist_votes = shares(&artist, if album_votes > 0 { 0.4 } else { 1.0 }, &mut score);
    if album_votes + artist_votes < 3 {
        return None;
    }
    let mut ranked: Vec<(&'static str, f64)> = score.into_iter().collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    let (family, best) = *ranked.first()?;
    let next = ranked.get(1).map_or(0.0, |r| r.1);
    if best < 0.3 || best < next * 1.5 {
        return None;
    }
    let confidence = if best >= next * 3.0 && album_votes + artist_votes >= 10 {
        Confidence::High
    } else {
        Confidence::Medium
    };
    // The family's genres, most votes first (album and artist votes added up).
    let mut votes: Vec<(String, u32)> = Vec::new();
    for g in album.iter().chain(&artist) {
        if !family_is(&g.name, family) {
            continue;
        }
        match votes.iter_mut().find(|(n, _)| *n == g.name) {
            Some((_, c)) => *c += g.count,
            None => votes.push((g.name.clone(), g.count)),
        }
    }
    votes.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    let specific = votes.first().map(|(n, _)| n.clone());
    let named: Vec<String> = votes.iter().take(3).map(|(n, _)| n.clone()).collect();
    Some(Verdict {
        family,
        specific,
        confidence,
        why: format!(
            "MusicBrainz voters call {} {}",
            if album_votes > 0 {
                "this album and its artist"
            } else {
                "this artist"
            },
            named.join(", ")
        ),
    })
}

fn family_is(name: &str, f: &str) -> bool {
    family(name) == Some(f)
}

/// Offline: the album's title says it's a film, game or show's music.
pub fn title_says_soundtrack(album: &Album) -> bool {
    const SAYS: &[&str] = &[
        "original motion picture",
        "motion picture soundtrack",
        "motion picture score",
        "original soundtrack",
        "original score",
        "film score",
        "music from the motion picture",
        "music from the film",
        "music from and inspired by",
        "original television soundtrack",
        "original game soundtrack",
        "original cast recording",
        "original broadway cast",
        "(ost)",
        "[ost]",
    ];
    album
        .tracks
        .first()
        .and_then(|t| t.get("album"))
        .is_some_and(|title| {
            let t = fold(title);
            SAYS.iter().any(|s| t.contains(s)) || t.ends_with(" ost")
        })
}

/// The spelling to write: the owner's genre list's, else the library's most used spelling of
/// that family, else the family's own name. With `specific` (and the style asking for it), the
/// specific genre in title case. `None` when the owner keeps a genre list without that family.
pub fn spelling(
    family: &'static str,
    specific: Option<&str>,
    style: &Style,
    library: &BTreeMap<String, usize>,
) -> Option<String> {
    if !style.genres.is_empty() {
        return style
            .genres
            .iter()
            .filter(|g| family_is(g, family))
            .find(|g| fold(g) == fold(family) || specific.is_some_and(|s| fold(s) == fold(g)))
            .or_else(|| style.genres.iter().find(|g| family_is(g, family)))
            .cloned();
    }
    if style.specific_genres
        && let Some(s) = specific
    {
        let s = fold(s);
        if let Some((have, _)) = library.iter().find(|(g, _)| fold(g) == s) {
            return Some(have.clone());
        }
        return Some(title_case(&s));
    }
    library
        .iter()
        .filter(|(g, _)| key(g) == key(family))
        .max_by_key(|(_, n)| **n)
        .map(|(g, _)| g.clone())
        .or_else(|| Some(family.to_owned()))
}

/// "Hip Hop", "hip-hop" and "HipHop" are one spelling apart.
fn key(s: &str) -> String {
    fold(s).replace(['-', ' '], "")
}

fn title_case(s: &str) -> String {
    s.split(' ')
        .map(|w| {
            if w == "r&b" {
                return "R&B".to_owned();
            }
            w.split('-')
                .map(|p| {
                    let mut c = p.chars();
                    c.next()
                        .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join("-")
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// The finding for an album whose genre isn't in `family`: every song gets `to`. Songs whose
/// genre is already in the family (any of its values) are left alone; so is an album where
/// most songs already are (a mixed album is the owner's call).
pub fn propose(
    album: &Album,
    family: &'static str,
    to: &str,
    confidence: Confidence,
    source: Source,
    why: &str,
) -> Option<Finding> {
    let fits = |vals: &[String]| vals.iter().any(|v| family_is(v, family));
    let fitting = album
        .tracks
        .iter()
        .filter(|t| fits(&t.values("genre")))
        .count();
    if fitting * 2 > album.tracks.len() {
        return None;
    }
    let changes: Vec<Change> = album
        .tracks
        .iter()
        .filter(|t| !fits(&t.values("genre")))
        .map(|t| Change {
            track_id: t.id,
            field: "genre".to_owned(),
            before: t.values("genre"),
            after: vec![to.to_owned()],
        })
        .collect();
    if changes.is_empty() {
        return None;
    }
    let mut was: Vec<String> = changes.iter().map(|c| c.before.join("; ")).collect();
    was.sort();
    was.dedup();
    let was = match was.as_slice() {
        [one] if one.is_empty() => "no genre".to_owned(),
        [one] => format!("“{one}”"),
        _ => "mixed genres".to_owned(),
    };
    let tracks = changes.iter().map(|c| c.track_id).collect();
    Some(Finding {
        album_id: album.id,
        check: Check::Genre,
        confidence,
        source,
        reason: format!("{to}, not {was}: {why}"),
        changes,
        tracks,
    })
}

/// The MusicBrainz genre finding for an album matched to `release`.
pub fn from_musicbrainz(
    album: &Album,
    release: &Release,
    style: &Style,
    library: &BTreeMap<String, usize>,
) -> Option<Finding> {
    let v = from_release(release)?;
    let to = spelling(v.family, v.specific.as_deref(), style, library)?;
    propose(
        album,
        v.family,
        &to,
        v.confidence,
        Source::MusicBrainz {
            release: release.id.clone(),
        },
        &v.why,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn families_follow_the_words() {
        for (name, f) in [
            ("industrial metal", Some("Metal")),
            ("neue deutsche härte", Some("Metal")),
            ("Neue Deutsche Härte", Some("Metal")),
            ("rap metal", Some("Metal")),
            ("nu metal", Some("Metal")),
            ("metalcore", Some("Metal")),
            ("pop rock", Some("Rock")),
            ("pop punk", Some("Punk")),
            ("synth-pop", Some("Pop")),
            ("synthpop", Some("Pop")),
            ("dance-pop", Some("Pop")),
            ("k-pop", Some("Pop")),
            ("hip hop", Some("Hip-Hop")),
            ("Hip-Hop", Some("Hip-Hop")),
            ("gangsta rap", Some("Hip-Hop")),
            ("trap", Some("Hip-Hop")),
            ("contemporary r&b", Some("R&B")),
            ("neo soul", Some("R&B")),
            ("film score", Some("Soundtrack")),
            ("modern classical", Some("Classical")),
            ("deep house", Some("Electronic")),
            ("drum and bass", Some("Electronic")),
            ("alternative rock", Some("Rock")),
            ("indie", Some("Rock")),
            ("indie pop", Some("Pop")),
            ("bossa nova", Some("Latin")),
            ("folk rock", Some("Rock")),
            ("blues rock", Some("Rock")),
            ("country", Some("Country")),
            ("deep house", Some("Electronic")),
            ("industrial", None),
            ("experimental", None),
            ("", None),
        ] {
            assert_eq!(family(name), f, "{name}");
        }
    }

    #[test]
    fn soundtrack_titles() {
        let album = |title: &str| Album {
            tracks: vec![crate::Track {
                fields: [("album".to_owned(), vec![title.to_owned()])].into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert!(title_says_soundtrack(&album(
            "Spider-Man (Original Motion Picture Score)"
        )));
        assert!(title_says_soundtrack(&album("Interstellar OST")));
        assert!(title_says_soundtrack(&album(
            "Guardians of the Galaxy: Awesome Mix Vol. 1 (Original Motion Picture Soundtrack)"
        )));
        assert!(!title_says_soundtrack(&album("Mutter")));
        assert!(!title_says_soundtrack(&album("Most Wanted")));
    }

    #[test]
    fn spelled_as_the_library_spells_it() {
        let style = Style::default();
        let lib: BTreeMap<String, usize> =
            [("Hip Hop".to_owned(), 40), ("Hip-Hop".to_owned(), 3)].into();
        assert_eq!(
            spelling("Hip-Hop", None, &style, &lib).as_deref(),
            Some("Hip Hop")
        );
        assert_eq!(
            spelling("Metal", Some("industrial metal"), &style, &lib).as_deref(),
            Some("Metal")
        );
        let specific = Style {
            specific_genres: true,
            ..Style::default()
        };
        assert_eq!(
            spelling("Metal", Some("industrial metal"), &specific, &lib).as_deref(),
            Some("Industrial Metal")
        );
        let listed = Style {
            genres: vec!["Heavy Metal".into(), "Rock".into()],
            ..Style::default()
        };
        assert_eq!(
            spelling("Metal", None, &listed, &lib).as_deref(),
            Some("Heavy Metal")
        );
        assert_eq!(spelling("Soundtrack", None, &listed, &lib), None);
    }
}
