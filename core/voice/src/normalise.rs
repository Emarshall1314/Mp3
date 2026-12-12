//! Turning spoken text and library names into the same comparable form: no accents or case,
//! symbols spelled out, spoken numbers as digits, Roman numerals as digits.

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

/// Lowercase, accents removed, symbols replaced, punctuation dropped, numbers as digits.
/// "Sigur Rós" → "sigur ros"; "Nineteen Eighty-Four" → "1984"; "AC/DC" → "ac dc".
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.nfkd().filter(|c| !is_combining_mark(*c)).collect();
    for (i, &c) in chars.iter().enumerate() {
        let inside = i > 0
            && chars[i - 1].is_alphanumeric()
            && chars.get(i + 1).is_some_and(|n| n.is_alphanumeric());
        match c {
            '&' => out.push_str(" and "),
            '+' if !inside => out.push_str(" plus "),
            '@' => out.push_str(if inside { "a" } else { " at " }),
            '$' if inside || i > 0 && chars[i - 1].is_alphanumeric() => out.push('s'),
            '!' if inside => out.push('i'),
            '\'' | '’' | '‘' | '`' => {}
            'ß' => out.push_str("ss"),
            'æ' | 'Æ' => out.push_str("ae"),
            'œ' | 'Œ' => out.push_str("oe"),
            'ø' | 'Ø' => out.push('o'),
            'ð' | 'Ð' => out.push('d'),
            'þ' | 'Þ' => out.push_str("th"),
            'ł' | 'Ł' => out.push('l'),
            c if c.is_alphanumeric() => out.extend(c.to_lowercase()),
            _ => out.push(' '),
        }
    }
    let words: Vec<&str> = out.split_whitespace().collect();
    let words = numbers(&words);
    words.join(" ")
}

/// Joins the letters of spelled-out names and drops spaces: "a c d c" and "ac dc" → "acdc".
pub fn compact(folded: &str) -> String {
    folded.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Drops a leading article: "the beatles" → "beatles".
pub fn without_article(folded: &str) -> &str {
    for a in ["the ", "a ", "an "] {
        if let Some(rest) = folded.strip_prefix(a)
            && !rest.is_empty()
        {
            return rest;
        }
    }
    folded
}

fn unit(w: &str) -> Option<u64> {
    Some(match w {
        "zero" | "oh" => 0,
        "one" => 1,
        "two" => 2,
        "three" => 3,
        "four" => 4,
        "five" => 5,
        "six" => 6,
        "seven" => 7,
        "eight" => 8,
        "nine" => 9,
        "ten" => 10,
        "eleven" => 11,
        "twelve" => 12,
        "thirteen" => 13,
        "fourteen" => 14,
        "fifteen" => 15,
        "sixteen" => 16,
        "seventeen" => 17,
        "eighteen" => 18,
        "nineteen" => 19,
        _ => return None,
    })
}

fn tens(w: &str) -> Option<u64> {
    Some(match w {
        "twenty" => 20,
        "thirty" => 30,
        "forty" => 40,
        "fifty" => 50,
        "sixty" => 60,
        "seventy" => 70,
        "eighty" => 80,
        "ninety" => 90,
        _ => return None,
    })
}

fn roman(w: &str) -> Option<u64> {
    // Multi-letter numerals only: "i", "v" and "x" are too often words or letters.
    Some(match w {
        "ii" => 2,
        "iii" => 3,
        "iv" => 4,
        "vi" => 6,
        "vii" => 7,
        "viii" => 8,
        "ix" => 9,
        "xi" => 11,
        "xii" => 12,
        "xiii" => 13,
        "xiv" => 14,
        "xv" => 15,
        "xvi" => 16,
        "xx" => 20,
        _ => return None,
    })
}

/// Reads a number of 0–99 from the start of `words`: "seventy", "seventy one", "11", "oh".
fn small(words: &[&str]) -> Option<(u64, usize)> {
    let first = *words.first()?;
    if let Some(t) = tens(first) {
        if let Some(u) = words
            .get(1)
            .and_then(|w| unit(w))
            .filter(|u| (1..=9).contains(u))
        {
            return Some((t + u, 2));
        }
        return Some((t, 1));
    }
    if first == "oh" {
        // "oh" only as part of a year ("nineteen oh four"); never on its own.
        return None;
    }
    unit(first).map(|u| (u, 1))
}

/// Replaces runs of number words with digits.
fn numbers(words: &[&str]) -> Vec<String> {
    let mut out = Vec::with_capacity(words.len());
    let mut i = 0;
    while i < words.len() {
        let rest = &words[i..];
        if let Some(r) = roman(rest[0]) {
            out.push(r.to_string());
            i += 1;
            continue;
        }
        let Some((first, used)) = small(rest) else {
            out.push(rest[0].to_owned());
            i += 1;
            continue;
        };
        let mut value = first;
        let mut n = used;
        // "one hundred (and) twenty three", "two thousand (and) four".
        loop {
            match rest.get(n).copied() {
                Some("hundred") => {
                    value *= 100;
                    n += 1;
                }
                Some("thousand") => {
                    value *= 1_000;
                    n += 1;
                }
                _ => break,
            }
            let skip_and = usize::from(rest.get(n) == Some(&"and"));
            if let Some((more, m)) = small(&rest[n + skip_and..]) {
                value += more;
                n += skip_and + m;
            }
        }
        // Years said in pairs: "nineteen eighty four", "nineteen oh four", "twenty twenty".
        if n == used && (10..=99).contains(&first) && first >= 10 {
            let after = &rest[n..];
            if after.first() == Some(&"oh")
                && let Some(u) = after
                    .get(1)
                    .and_then(|w| unit(w))
                    .filter(|u| (1..=9).contains(u))
            {
                value = first * 100 + u;
                n += 2;
            } else if let Some((second, m)) = small(after).filter(|(s, _)| (10..=99).contains(s)) {
                value = first * 100 + second;
                n += m;
            } else if after.first() == Some(&"hundred") {
                // handled above
            }
        }
        out.push(value.to_string());
        i += n;
    }
    out
}

/// A rough sound-alike key per word, for names spelled differently from how they sound.
pub fn phonetic(folded: &str) -> String {
    folded
        .split_whitespace()
        .map(phonetic_word)
        .collect::<Vec<_>>()
        .join(" ")
}

fn phonetic_word(w: &str) -> String {
    if w.chars().all(|c| c.is_ascii_digit()) {
        return w.to_owned();
    }
    // Digits inside a word are said as words: "2pac" sounds like "tupac", "b2k" like "bitwok".
    let mut spoken = String::with_capacity(w.len() + 8);
    for c in w.chars() {
        match c {
            '0' => spoken.push('o'),
            '1' => spoken.push_str("wan"),
            '2' => spoken.push_str("tu"),
            '3' => spoken.push_str("thre"),
            '4' => spoken.push_str("for"),
            '5' => spoken.push_str("faif"),
            '6' => spoken.push_str("siks"),
            '7' => spoken.push_str("sefen"),
            '8' => spoken.push_str("eit"),
            '9' => spoken.push_str("nain"),
            c => spoken.push(c),
        }
    }
    let s: Vec<char> = spoken.chars().filter(char::is_ascii_alphabetic).collect();
    let mut out = String::new();
    let mut i = 0;
    let at = |i: usize| s.get(i).copied().unwrap_or(' ');
    let vowel = |c: char| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | 'y');
    // Silent starts.
    if s.len() > 1 {
        match (s[0], s[1]) {
            ('k' | 'g' | 'p', 'n') | ('w', 'r') | ('p', 's') => i = 1,
            ('w', 'h') => {
                out.push('w');
                i = 2;
            }
            ('x', _) => {
                out.push('s');
                i = 1;
            }
            _ => {}
        }
    }
    while i < s.len() {
        let c = s[i];
        let next = at(i + 1);
        let code: Option<&str> = match c {
            'a' | 'e' | 'i' | 'o' | 'u' => (i == 0).then_some("a"),
            'y' => {
                if i == 0 && !vowel(next) {
                    Some("a")
                } else if i == 0 {
                    Some("y")
                } else {
                    None
                }
            }
            // "Björk" sounds like "Byork": a j after a consonant is a vowel sound.
            'j' if i > 0 && !vowel(s[i - 1]) => None,
            'b' => Some("p"),
            'c' => {
                if next == 'h' {
                    i += 1;
                    Some("x")
                } else if matches!(next, 'e' | 'i' | 'y') {
                    Some("s")
                } else {
                    Some("k")
                }
            }
            'd' => {
                if next == 'g' && matches!(at(i + 2), 'e' | 'i' | 'y') {
                    i += 1;
                    Some("j")
                } else {
                    Some("t")
                }
            }
            'g' => {
                if next == 'h' {
                    i += 1;
                    if vowel(at(i + 1)) && i == 1 {
                        Some("k")
                    } else {
                        None
                    }
                } else if matches!(next, 'e' | 'i' | 'y') {
                    Some("j")
                } else {
                    Some("k")
                }
            }
            'h' => {
                if i == 0 && vowel(next) {
                    Some("h")
                } else {
                    None
                }
            }
            'k' | 'q' => Some("k"),
            'p' if next == 'h' => {
                i += 1;
                Some("f")
            }
            'p' => Some("p"),
            's' if next == 'h' => {
                i += 1;
                Some("x")
            }
            's' | 'z' => Some("s"),
            't' if next == 'h' => {
                i += 1;
                Some("0")
            }
            't' => Some("t"),
            'v' | 'f' => Some("f"),
            'w' => vowel(next).then_some("w"),
            'x' => Some("ks"),
            'l' | 'm' | 'n' | 'r' | 'j' => Some(match c {
                'l' => "l",
                'm' => "m",
                'n' => "n",
                'r' => "r",
                _ => "j",
            }),
            _ => None,
        };
        if let Some(code) = code
            && !out.ends_with(code)
        {
            out.push_str(code);
        }
        i += 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folds_names() {
        assert_eq!(fold("Sigur Rós"), "sigur ros");
        assert_eq!(fold("Björk"), "bjork");
        assert_eq!(fold("AC/DC"), "ac dc");
        assert_eq!(fold("Simon & Garfunkel"), "simon and garfunkel");
        assert_eq!(fold("Ke$ha"), "kesha");
        assert_eq!(fold("P!nk"), "pink");
        assert_eq!(fold("Don't Stop Me Now"), "dont stop me now");
        assert_eq!(fold("Mötley Crüe"), "motley crue");
        assert_eq!(fold("Led Zeppelin IV"), "led zeppelin 4");
        assert_eq!(fold("Røyksopp"), "royksopp");
    }

    #[test]
    fn spoken_numbers() {
        assert_eq!(fold("nineteen eighty-four"), "1984");
        assert_eq!(fold("Nineteen Eighty Four"), "1984");
        assert_eq!(fold("nineteen oh four"), "1904");
        assert_eq!(fold("twenty twenty one"), "2021");
        assert_eq!(fold("two thousand and four"), "2004");
        assert_eq!(fold("one hundred and twenty three"), "123");
        assert_eq!(fold("volume to seventy"), "volume to 70");
        assert_eq!(fold("sleep in thirty minutes"), "sleep in 30 minutes");
        assert_eq!(fold("blink one eighty two"), "blink 1 82");
        assert_eq!(fold("Blink-182"), "blink 182");
        assert_eq!(fold("one more time"), "1 more time");
    }

    #[test]
    fn sounds_alike() {
        assert_eq!(phonetic("bjork"), phonetic("byork"));
        assert_eq!(phonetic("philip glass"), phonetic("filip glas"));
        assert_eq!(phonetic("knife"), phonetic("nife"));
        assert_eq!(compact("a c d c"), compact("ac dc"));
    }
}
