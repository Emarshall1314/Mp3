//! Matching what was said against the library's names: fuzzy and sound-alike, tolerant of
//! missing accents, articles, spelled-out letters, spoken numbers and symbols, and of the
//! aliases (sort names, MusicBrainz aliases, spoken aliases the owner added).

use serde::{Deserialize, Serialize};

use crate::normalise::{compact, fold, phonetic, without_article};
use crate::schema::Kind;

/// One nameable thing in the library.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Entry {
    pub kind: Kind,
    /// The app's id for it (a number for albums and tracks, a name or key otherwise).
    pub id: String,
    pub name: String,
    /// The artist for albums and tracks.
    #[serde(default)]
    pub artist: Option<String>,
    /// Other names it answers to.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// How much it's played, to break ties.
    #[serde(default)]
    pub weight: f64,
    /// A detail for pickers ("1997 · 12 songs").
    #[serde(default)]
    pub detail: Option<String>,
}

#[derive(Debug, Clone)]
struct Prepared {
    forms: Vec<Form>,
    artist: Option<Form>,
}

#[derive(Debug, Clone)]
struct Form {
    folded: String,
    bare: String,
    compact: String,
    phonetic: String,
}

impl Form {
    fn new(s: &str) -> Form {
        let folded = fold(s);
        let bare = without_article(&folded).to_owned();
        Form {
            compact: compact(&bare),
            phonetic: phonetic(&bare),
            bare,
            folded,
        }
    }
}

/// How alike two prepared names are, 0–1.
fn similarity(q: &Form, c: &Form) -> f64 {
    if q.bare.is_empty() || c.bare.is_empty() {
        return 0.0;
    }
    if q.bare == c.bare || q.compact == c.compact {
        return 1.0;
    }
    // Every spoken word appears in the name ("ok computer" in "ok computer oknotok").
    let qw: Vec<&str> = q.bare.split_whitespace().collect();
    let cw: Vec<&str> = c.bare.split_whitespace().collect();
    // Jaro-Winkler favours shared starts, so "led zeppelin 4" would nearly equal "led
    // zeppelin"; each word more or fewer costs.
    let gap = 0.08 * qw.len().abs_diff(cw.len()) as f64;
    let jw = strsim::jaro_winkler(&q.bare, &c.bare) - gap;
    let jc = strsim::jaro_winkler(&q.compact, &c.compact) - gap;
    let ph = if q.phonetic.is_empty() || c.phonetic.is_empty() {
        0.0
    } else if q.phonetic == c.phonetic {
        0.97
    } else {
        // Sound keys are short ("deep" is "tp"), so a key that is only part of another
        // ("tupac" is "tpk") isn't a near miss: scale by how much of the longer one it covers.
        let (a, b) = (q.phonetic.len() as f64, c.phonetic.len() as f64);
        strsim::jaro_winkler(&q.phonetic, &c.phonetic) * 0.93 * (a.min(b) / a.max(b)) - gap
    };
    let found = qw
        .iter()
        .filter(|w| {
            cw.iter()
                .any(|c| c == *w || (w.len() > 3 && strsim::jaro_winkler(w, c) > 0.92))
        })
        .count();
    let words = if qw.is_empty() {
        0.0
    } else {
        let coverage = found as f64 / qw.len() as f64;
        let extra = cw.len().saturating_sub(found) as f64 / cw.len().max(1) as f64;
        if coverage >= 1.0 {
            0.95 - 0.15 * extra
        } else {
            coverage * 0.8 - 0.1 * extra
        }
    };
    jw.max(jc).max(ph).max(words).clamp(0.0, 1.0)
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Match {
    pub entry: Entry,
    pub score: f64,
}

#[derive(Debug, Clone, Default)]
pub struct Index {
    entries: Vec<Entry>,
    prepared: Vec<Prepared>,
}

/// A match this good, and this far ahead of the next, is taken without asking.
pub const SURE: f64 = 0.90;
pub const MARGIN: f64 = 0.05;
/// Below this a name doesn't match at all.
pub const FLOOR: f64 = 0.78;

impl Index {
    pub fn new(entries: Vec<Entry>) -> Index {
        let prepared = entries
            .iter()
            .map(|e| Prepared {
                forms: std::iter::once(&e.name)
                    .chain(e.aliases.iter())
                    .map(|n| Form::new(n))
                    .collect(),
                artist: e.artist.as_deref().map(Form::new),
            })
            .collect();
        Index { entries, prepared }
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn entries(&self) -> &[Entry] {
        &self.entries
    }

    /// The best matches for `name` among `kinds` (all kinds when empty), best first.
    /// `artist` narrows albums and tracks.
    pub fn find(
        &self,
        name: &str,
        artist: Option<&str>,
        kinds: &[Kind],
        limit: usize,
    ) -> Vec<Match> {
        let q = Form::new(name);
        let qa = artist.map(Form::new);
        let mut out: Vec<Match> = Vec::new();
        for (e, p) in self.entries.iter().zip(&self.prepared) {
            if !kinds.is_empty() && !kinds.contains(&e.kind) {
                continue;
            }
            let mut score = p
                .forms
                .iter()
                .map(|f| similarity(&q, f))
                .fold(0.0, f64::max);
            // "Play Radiohead OK Computer": the spoken name may hold the artist too.
            if let Some(a) = &p.artist {
                if let Some(qa) = &qa {
                    let sa = similarity(qa, a);
                    score = if sa < FLOOR {
                        score * 0.85
                    } else {
                        score * 0.7 + sa.powi(4) * 0.3
                    };
                } else if score < SURE && similarity(&q, a) < SURE && !p.forms[0].bare.is_empty() {
                    let joined = Form::new(&format!("{} {}", a.folded, p.forms[0].folded));
                    let joined_rev = Form::new(&format!("{} {}", p.forms[0].folded, a.folded));
                    score = score
                        .max(similarity(&q, &joined) * 0.98)
                        .max(similarity(&q, &joined_rev) * 0.98);
                }
            }
            if score >= FLOOR {
                out.push(Match {
                    entry: e.clone(),
                    score,
                });
            }
        }
        out.sort_by(|a, b| {
            b.score
                .total_cmp(&a.score)
                .then(b.entry.weight.total_cmp(&a.entry.weight))
        });
        out.truncate(limit);
        out
    }
}

/// Whether the best match stands clear of the rest. Equal names (five albums called "Live")
/// never do: the person picks.
pub fn decisive(matches: &[Match]) -> bool {
    match matches {
        [] => false,
        [only] => only.score >= FLOOR + 0.04,
        [first, second, ..] => {
            first.score >= SURE
                && first.score - second.score >= MARGIN
                && (
                    fold(&first.entry.name),
                    first.entry.artist.as_deref().map(fold),
                ) != (
                    fold(&second.entry.name),
                    second.entry.artist.as_deref().map(fold),
                )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(kind: Kind, id: &str, name: &str, artist: Option<&str>) -> Entry {
        Entry {
            kind,
            id: id.to_owned(),
            name: name.to_owned(),
            artist: artist.map(str::to_owned),
            aliases: vec![],
            weight: 0.0,
            detail: None,
        }
    }

    fn index() -> Index {
        let mut beatles = e(Kind::Artist, "beatles", "The Beatles", None);
        beatles.aliases.push("Beatles, The".to_owned());
        Index::new(vec![
            e(Kind::Album, "1", "OK Computer", Some("Radiohead")),
            e(
                Kind::Album,
                "2",
                "OK Computer OKNOTOK 1997 2017",
                Some("Radiohead"),
            ),
            e(Kind::Artist, "sigur", "Sigur Rós", None),
            e(Kind::Artist, "acdc", "AC/DC", None),
            e(Kind::Album, "3", "1984", Some("Van Halen")),
            e(Kind::Artist, "bjork", "Björk", None),
            beatles,
            e(Kind::Album, "4", "Live", Some("Band A")),
            e(Kind::Album, "5", "Live", Some("Band B")),
            e(Kind::Playlist, "9", "Road Trip", None),
        ])
    }

    fn best(i: &Index, q: &str) -> String {
        let m = i.find(q, None, &[], 5);
        assert!(decisive(&m), "{q}: {m:?}");
        m[0].entry.id.clone()
    }

    #[test]
    fn tricky_names() {
        let i = index();
        assert_eq!(best(&i, "ok computer"), "1");
        assert_eq!(best(&i, "sigur ros"), "sigur");
        assert_eq!(best(&i, "a c d c"), "acdc");
        assert_eq!(best(&i, "nineteen eighty four"), "3");
        assert_eq!(best(&i, "byork"), "bjork");
        assert_eq!(best(&i, "beatles"), "beatles");
        assert_eq!(best(&i, "road trip"), "9");
        assert_eq!(best(&i, "radiohead ok computer"), "1");
    }

    #[test]
    fn same_names_are_not_decisive() {
        let i = index();
        let m = i.find("live", None, &[Kind::Album], 5);
        assert_eq!(m.len(), 2);
        assert!(!decisive(&m));
        let m = i.find("live", Some("band b"), &[Kind::Album], 5);
        assert_eq!(m[0].entry.id, "5");
        assert!(decisive(&m), "{m:?}");
    }

    #[test]
    fn names_with_digits_and_short_sound_alikes() {
        let i = Index::new(vec![
            e(Kind::Artist, "2pac", "2Pac", None),
            e(Kind::Artist, "diabolic", "Diabolic", None),
            e(Kind::Track, "1", "Feedback", Some("Kanye West")),
            e(Kind::Track, "2", "Deep", Some("Nickelback")),
            e(Kind::Track, "3", "Tobey", Some("Eminem")),
            e(Kind::Artist, "b2k", "B2K", None),
        ]);
        for q in ["tupac", "2pac", "two pac", "2 pac"] {
            assert_eq!(best(&i, q), "2pac", "{q}");
        }
        // A short name that merely shares sounds with the start of another isn't offered.
        let m = i.find("tupac", None, &[], 5);
        assert_eq!(m.len(), 1, "{m:?}");
    }

    #[test]
    fn nonsense_matches_nothing() {
        assert!(index().find("zzzz qqqq", None, &[], 5).is_empty());
    }
}
