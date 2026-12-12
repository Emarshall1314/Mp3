//! Text helpers: encoding repair, numbers in titles and file names, artist names.

use unicode_normalization::UnicodeNormalization;

/// Windows-1252's 0x80–0x9F, as the characters a decoder shows for them.
const CP1252: [(char, u8); 27] = [
    ('€', 0x80),
    ('‚', 0x82),
    ('ƒ', 0x83),
    ('„', 0x84),
    ('…', 0x85),
    ('†', 0x86),
    ('‡', 0x87),
    ('ˆ', 0x88),
    ('‰', 0x89),
    ('Š', 0x8A),
    ('‹', 0x8B),
    ('Œ', 0x8C),
    ('Ž', 0x8E),
    ('‘', 0x91),
    ('’', 0x92),
    ('“', 0x93),
    ('”', 0x94),
    ('•', 0x95),
    ('–', 0x96),
    ('—', 0x97),
    ('˜', 0x98),
    ('™', 0x99),
    ('š', 0x9A),
    ('›', 0x9B),
    ('œ', 0x9C),
    ('ž', 0x9E),
    ('Ÿ', 0x9F),
];

fn byte_of(c: char) -> Option<u8> {
    if (c as u32) < 0x80 || (0xA0..=0xFF).contains(&(c as u32)) {
        return Some(c as u32 as u8);
    }
    if (0x80..0xA0).contains(&(c as u32)) {
        // C1 controls: what a Latin-1 (not 1252) reading leaves.
        return Some(c as u32 as u8);
    }
    CP1252.iter().find(|(ch, _)| *ch == c).map(|(_, b)| *b)
}

/// UTF-8 text that was read as Latin-1 or Windows-1252, read again correctly: "BjÃ¶rk" →
/// "Björk". `None` when the text isn't like that (plain ASCII, or real accented text).
pub fn fix_mojibake(s: &str) -> Option<String> {
    if s.is_ascii() {
        return None;
    }
    let bytes: Option<Vec<u8>> = s.chars().map(byte_of).collect();
    let bytes = bytes?;
    // Only multi-byte UTF-8 sequences count; a lone "é" stays.
    let fixed = String::from_utf8(bytes).ok()?;
    if fixed == s || fixed.chars().count() == s.chars().count() {
        return None;
    }
    // The repaired text must not still look broken, or contain controls.
    if fixed.chars().any(|c| c.is_control() && c != '\t') {
        return None;
    }
    Some(fixed)
}

/// "3", "03", "3/12" → (3, Some(12)).
pub fn parse_number(s: &str) -> Option<(u32, Option<u32>)> {
    let s = s.trim();
    let (n, total) = match s.split_once('/') {
        Some((a, b)) => (a.trim(), b.trim().parse().ok()),
        None => (s, None),
    };
    let n: u32 = n.parse().ok()?;
    Some((n, total))
}

/// A track number at the start of `s` with what follows: "01 - Song" → (1, "Song"). Needs a
/// clear separator, so "99 Luftballons", "1979" and "7 Seconds" don't count.
pub fn leading_number(s: &str) -> Option<(u32, &str)> {
    let digits = s.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let (num, rest) = s.split_at(digits);
    let rest_trim = [" - ", " – ", ". ", " . ", "-", "_", ") ", "."]
        .iter()
        .find_map(|sep| rest.strip_prefix(sep))?;
    let rest_trim = rest_trim.trim_start();
    if rest_trim.is_empty() {
        return None;
    }
    Some((num.parse().ok()?, rest_trim))
}

/// The track number a file name starts with: "03 Song.flac", "03 - Song.flac", "1-03 Song.flac"
/// (disc 1) → (disc, track).
pub fn file_number(name: &str) -> Option<(Option<u32>, u32)> {
    let stem = name.rsplit_once('.').map_or(name, |(s, _)| s);
    // "1-03 " / "1.03 ": disc and track.
    let digits = stem.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || digits > 3 {
        return None;
    }
    let (first, rest) = stem.split_at(digits);
    if let Some(r) = rest.strip_prefix('-').or_else(|| rest.strip_prefix('.')) {
        let d2 = r.chars().take_while(char::is_ascii_digit).count();
        if (2..=3).contains(&d2) && digits == 1 {
            let (track, after) = r.split_at(d2);
            if after.starts_with([' ', '-', '_', '.']) {
                return Some((first.parse().ok(), track.parse().ok()?));
            }
        }
    }
    if rest.starts_with([' ', '-', '_', '.']) {
        return Some((None, first.parse().ok()?));
    }
    None
}

/// The main artist of a credit: "X feat. Y" → "X".
pub fn main_artist(s: &str) -> &str {
    const SEPS: [&str; 7] = [
        " feat. ",
        " feat ",
        " ft. ",
        " ft ",
        " featuring ",
        " (feat. ",
        " (feat ",
    ];
    for (i, _) in s.char_indices() {
        let rest = &s[i..];
        if SEPS.iter().any(|sep| {
            rest.len() >= sep.len()
                && rest.is_char_boundary(sep.len())
                && rest[..sep.len()].eq_ignore_ascii_case(sep)
        }) {
            return s[..i].trim();
        }
    }
    s.trim()
}

/// Whether a credit names a featured artist.
pub fn has_featured(s: &str) -> bool {
    main_artist(s).len() < s.trim().len()
}

/// A key for spotting one artist spelled two ways: case, accents, "The ", "&"/"and" and
/// punctuation don't count.
pub fn artist_key(s: &str) -> String {
    let lower: String = s
        .nfkd()
        .filter(|c| !unicode_normalization::char::is_combining_mark(*c))
        .collect::<String>()
        .to_lowercase()
        .replace('&', " and ");
    let words: Vec<String> = lower
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_owned)
        .collect();
    let words = match words.first().map(String::as_str) {
        // "The The" stays itself.
        Some("the") if words.len() > 1 && words[1..] != ["the"] => &words[1..],
        _ => &words[..],
    };
    words.join(" ")
}

pub fn has_accents(s: &str) -> bool {
    s.nfkd().any(unicode_normalization::char::is_combining_mark)
}

/// Doubled, leading or trailing spaces collapsed. `None` when there's nothing to fix.
pub fn fix_spaces(s: &str) -> Option<String> {
    let fixed = s.split_whitespace().collect::<Vec<_>>().join(" ");
    (fixed != s && !fixed.is_empty()).then_some(fixed)
}

/// The words of a text, for checking that a tidy-up only reformatted it: lower case, without
/// punctuation or brackets, "ft"/"ft."/"featuring"/"feat" all as "feat", "&" as "and", sorted
/// (a featured credit may move from the artist to the title).
fn words(s: &str) -> Vec<String> {
    s.to_lowercase()
        .replace('&', " and ")
        .replace(['\u{2019}', '\u{2018}'], "'")
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\''))
        .filter(|w| !w.is_empty())
        .map(|w| match w {
            "ft" | "feat" | "featuring" => "feat".to_owned(),
            _ => w.to_owned(),
        })
        .collect()
}

/// Whether `after` has the same words as `before`: only case, spacing, punctuation and the
/// form of "feat." changed. An AI tidy-up that fails this is thrown away.
pub fn same_words(before: &[&str], after: &[&str]) -> bool {
    let all = |v: &[&str]| {
        let mut w: Vec<String> = v.iter().flat_map(|s| words(s)).collect();
        w.sort();
        w
    };
    let (b, a) = (all(before), all(after));
    !b.is_empty() && b == a
}

/// Text that looks like it wants tidying: all capitals (three words or more; short ones are
/// often how the artist writes it), all lower case, or a featured credit written other than
/// "feat.".
pub fn looks_untidy(s: &str) -> bool {
    let letters: Vec<char> = s.chars().filter(|c| c.is_alphabetic()).collect();
    if letters.len() >= 4 {
        let all_upper = letters.iter().all(|c| c.is_uppercase());
        let all_lower = letters.iter().all(|c| c.is_lowercase());
        if (all_upper && s.split_whitespace().count() >= 3) || all_lower {
            return true;
        }
    }
    s.split(|c: char| c.is_whitespace() || c == '(' || c == '[')
        .any(|w| {
            let l = w.to_lowercase();
            matches!(l.as_str(), "ft" | "ft." | "feat" | "featuring")
                || (w != "feat." && l == "feat.")
        })
}

/// Words that mark version info rather than part of a song's name.
const VERSION_WORDS: &[&str] = &[
    "remaster",
    "remastered",
    "live",
    "demo",
    "bonus",
    "mono",
    "stereo",
    "edit",
    "version",
    "mix",
    "remix",
    "acoustic",
    "instrumental",
    "take",
    "single",
    "unplugged",
    "outtake",
];

pub fn is_version(s: &str) -> bool {
    let lower = s.to_lowercase();
    !lower.contains("feat")
        && lower
            .split(|c: char| !c.is_alphanumeric())
            .any(|w| VERSION_WORDS.contains(&w))
}

/// A title's trailing version info: "Song (Remastered 2011) [Bonus]" → ("Song",
/// ["Remastered 2011", "Bonus"]); also "Song - Live". `None` when there is none.
pub fn split_version(title: &str) -> Option<(String, Vec<String>)> {
    let mut rest = title.trim_end().to_owned();
    let mut found = Vec::new();
    loop {
        let close = rest.chars().last();
        let open = match close {
            Some(')') => '(',
            Some(']') => '[',
            _ => break,
        };
        let Some(at) = rest.rfind(open) else { break };
        let inner = rest[at + 1..rest.len() - 1].trim().to_owned();
        if at == 0 || !is_version(&inner) {
            break;
        }
        found.insert(0, inner);
        rest = rest[..at].trim_end().to_owned();
    }
    if found.is_empty()
        && let Some((head, tail)) = rest.rsplit_once(" - ")
        && !head.trim().is_empty()
        && is_version(tail)
        && tail.split_whitespace().count() <= 4
    {
        found.push(tail.trim().to_owned());
        rest = head.trim_end().to_owned();
    }
    (!found.is_empty() && !rest.is_empty()).then_some((rest, found))
}

/// "The Beatles" → "Beatles, The"; `None` for names without a leading "The" (and "The The").
pub fn sort_name(name: &str) -> Option<String> {
    let rest = name.strip_prefix("The ")?.trim();
    (!rest.is_empty() && !rest.eq_ignore_ascii_case("the")).then(|| format!("{rest}, The"))
}

/// Whether a title has a word of four letters or more starting in lower case (other than words
/// in `keep`): not title case.
pub fn not_title_case(s: &str, keep: &[String]) -> bool {
    s.split_whitespace().skip(1).any(|w| {
        let word = w.trim_matches(|c: char| !c.is_alphanumeric());
        word.chars().filter(|c| c.is_alphabetic()).count() >= 4
            && word.chars().next().is_some_and(char::is_lowercase)
            && !matches!(word, "from" | "with" | "into" | "onto" | "upon" | "over")
            && !keep.iter().any(|k| k == word)
    })
}

/// A Roman numeral from I to XL as a number ("IV" → 4).
fn roman(s: &str) -> Option<u32> {
    let value = |c| match c {
        'I' => Some(1),
        'V' => Some(5),
        'X' => Some(10),
        'L' => Some(50),
        _ => None,
    };
    let digits: Vec<u32> = s.chars().map(value).collect::<Option<_>>()?;
    let mut total = 0i64;
    for (i, &d) in digits.iter().enumerate() {
        if digits.get(i + 1).is_some_and(|&n| n > d) {
            total -= i64::from(d);
        } else {
            total += i64::from(d);
        }
    }
    let n = u32::try_from(total).ok().filter(|n| (1..=40).contains(n))?;
    // Only the standard spelling ("IIII" and "IIV" aren't numerals).
    (to_roman(n) == s).then_some(n)
}

fn to_roman(mut n: u32) -> String {
    let mut out = String::new();
    for (v, r) in [
        (40, "XL"),
        (10, "X"),
        (9, "IX"),
        (5, "V"),
        (4, "IV"),
        (1, "I"),
    ] {
        while n >= v {
            out.push_str(r);
            n -= v;
        }
    }
    out
}

/// A classical title's parts: "Symphony No. 5 in C minor, Op. 67: I. Allegro con brio" →
/// (work, movement number, movement name, the movement as written). Only titles with a
/// numbered movement after the last ": " count.
pub fn split_movement(title: &str) -> Option<(String, u32, String, String)> {
    let (work, rest) = title.rsplit_once(": ")?;
    let work = work.trim();
    let (num, name) = rest.trim().split_once(". ")?;
    let n = roman(num).or_else(|| {
        num.parse::<u32>()
            .ok()
            .filter(|n| (1..=40).contains(n) && num.len() <= 2)
    })?;
    let name = name.trim();
    if work.is_empty() || name.is_empty() {
        return None;
    }
    Some((work.to_owned(), n, name.to_owned(), rest.trim().to_owned()))
}

/// Whether `short` names the same person as `full` by its last words: "Beethoven" and
/// "Ludwig van Beethoven", "J. S. Bach" isn't matched by "Bach" alone unless it ends the name.
pub fn shorter_name_of(short: &str, full: &str) -> bool {
    let s: Vec<String> = short.split_whitespace().map(str::to_lowercase).collect();
    let f: Vec<String> = full.split_whitespace().map(str::to_lowercase).collect();
    !s.is_empty() && s.len() < f.len() && f.ends_with(&s)
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_info_and_sort_names() {
        use super::{sort_name, split_version};
        assert_eq!(
            split_version("Song (Remastered 2011) [Bonus]"),
            Some((
                "Song".into(),
                vec!["Remastered 2011".into(), "Bonus".into()]
            ))
        );
        assert_eq!(
            split_version("Song - Live"),
            Some(("Song".into(), vec!["Live".into()]))
        );
        assert_eq!(split_version("Live Forever"), None);
        assert_eq!(split_version("Neon (feat. Delta)"), None);
        assert_eq!(split_version("Love (Part 2)"), None);
        assert_eq!(split_version("(Live)"), None);
        assert_eq!(split_version("Up - Down"), None);
        assert_eq!(sort_name("The Beatles").as_deref(), Some("Beatles, The"));
        assert_eq!(sort_name("The The"), None);
        assert_eq!(sort_name("Theory"), None);
        assert!(super::not_title_case("Song of the year", &[]));
        assert!(!super::not_title_case("Song of the Year", &[]));
        assert!(!super::not_title_case("Ode to iPhone", &["iPhone".into()]));
        assert!(!super::not_title_case("Back from the Dead", &[]));
    }
    #[test]
    fn tidy_helpers() {
        assert_eq!(
            super::fix_spaces("  Song  Title "),
            Some("Song Title".into())
        );
        assert_eq!(super::fix_spaces("Song Title"), None);
        assert!(super::same_words(
            &["SONG OF THE YEAR"],
            &["Song of the Year"]
        ));
        assert!(super::same_words(
            &["Gamma", "Neon ft Delta"],
            &["Gamma feat. Delta", "Neon"]
        ));
        assert!(super::same_words(&["dont stop"], &["Dont Stop"]));
        assert!(super::same_words(&["don't stop"], &["Don\u{2019}t Stop"]));
        assert!(!super::same_words(&["Neon"], &["Neon (Remastered)"]));
        assert!(!super::same_words(&["Neon"], &["Neone"]));
        assert!(super::looks_untidy("the long road home"));
        assert!(super::looks_untidy("SONG OF THE YEAR"));
        assert!(!super::looks_untidy("ABBA"));
        assert!(super::looks_untidy("Neon ft Delta"));
        assert!(super::looks_untidy("Neon (Feat. Delta)"));
        assert!(!super::looks_untidy("Neon (feat. Delta)"));
        assert!(!super::looks_untidy("Night Drive"));
    }
    use super::*;

    #[test]
    fn mojibake() {
        assert_eq!(fix_mojibake("BjÃ¶rk").as_deref(), Some("Björk"));
        assert_eq!(fix_mojibake("Sigur RÃ³s").as_deref(), Some("Sigur Rós"));
        assert_eq!(fix_mojibake("Donâ€™t Stop").as_deref(), Some("Don’t Stop"));
        assert_eq!(fix_mojibake("Björk"), None);
        assert_eq!(fix_mojibake("Café"), None);
        assert_eq!(fix_mojibake("Plain"), None);
        assert_eq!(fix_mojibake("Motörhead"), None);
    }

    #[test]
    fn numbers() {
        assert_eq!(leading_number("01 - Song"), Some((1, "Song")));
        assert_eq!(leading_number("3. Song"), Some((3, "Song")));
        assert_eq!(leading_number("12_Song"), Some((12, "Song")));
        assert_eq!(leading_number("99 Luftballons"), None);
        assert_eq!(leading_number("1979"), None);
        assert_eq!(leading_number("7 Seconds"), None);
        assert_eq!(leading_number("2 + 2 = 5"), None);
        assert_eq!(file_number("03 Song.flac"), Some((None, 3)));
        assert_eq!(file_number("03 - Song.flac"), Some((None, 3)));
        assert_eq!(file_number("1-03 Song.flac"), Some((Some(1), 3)));
        assert_eq!(file_number("Song.flac"), None);
        assert_eq!(file_number("1979.flac"), None);
        assert_eq!(parse_number("3/12"), Some((3, Some(12))));
    }

    #[test]
    fn artists() {
        assert_eq!(
            main_artist("Daft Punk feat. Pharrell Williams"),
            "Daft Punk"
        );
        assert_eq!(main_artist("Calvin Harris ft. Rihanna"), "Calvin Harris");
        assert_eq!(main_artist("Simon & Garfunkel"), "Simon & Garfunkel");
        assert_eq!(artist_key("The Beatles"), artist_key("Beatles"));
        assert_eq!(artist_key("Björk"), artist_key("Bjork"));
        assert_eq!(
            artist_key("Simon & Garfunkel"),
            artist_key("Simon and Garfunkel")
        );
        assert_ne!(artist_key("The The"), artist_key("The"));
    }

    #[test]
    fn movements() {
        assert_eq!(
            split_movement("Symphony No. 5 in C minor, Op. 67: I. Allegro con brio"),
            Some((
                "Symphony No. 5 in C minor, Op. 67".into(),
                1,
                "Allegro con brio".into(),
                "I. Allegro con brio".into()
            ))
        );
        assert_eq!(
            split_movement("Goldberg Variations, BWV 988: 12. Variatio 11").map(|m| m.1),
            Some(12)
        );
        assert_eq!(
            split_movement("Piano Sonata No. 14: IV. Presto").map(|m| m.1),
            Some(4)
        );
        // A colon alone isn't a movement.
        assert_eq!(split_movement("Interlude: Night Drive"), None);
        assert_eq!(split_movement("Mr. Brightside"), None);
        assert_eq!(split_movement("Live: 1999. Tour"), None);
        assert_eq!(split_movement("Work: IIII. Wrong"), None);
        assert!(shorter_name_of("Beethoven", "Ludwig van Beethoven"));
        assert!(!shorter_name_of("Ludwig van Beethoven", "Beethoven"));
        assert!(!shorter_name_of("Bach", "Bach"));
        assert!(!shorter_name_of("Strauss", "Strauss II"));
    }
}
