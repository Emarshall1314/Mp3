//! Musical keys: reading them from tags, naming them, and how far apart two are on the Camelot
//! wheel (which is what smooth key flow uses).

const NAMES: [&str; 12] = [
    "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
];

/// A key: tonic pitch class (0 = C) and mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Key {
    pub tonic: u8,
    pub minor: bool,
}

impl Key {
    /// "C", "F#m", "Bbm"...
    pub fn name(self) -> String {
        format!(
            "{}{}",
            NAMES[usize::from(self.tonic % 12)],
            if self.minor { "m" } else { "" }
        )
    }

    /// "D minor", "C major", for titles.
    pub fn long_name(self) -> String {
        format!(
            "{} {}",
            NAMES[usize::from(self.tonic % 12)],
            if self.minor { "minor" } else { "major" }
        )
    }

    /// Camelot position: 1–12, and whether it's the minor (A) ring.
    pub fn camelot(self) -> (u8, bool) {
        // C major is 8B; each fifth up is one step round the wheel. A minor (relative of C) is 8A.
        let major_tonic = if self.minor {
            (self.tonic + 3) % 12
        } else {
            self.tonic
        };
        let fifths = (major_tonic * 7) % 12; // C=0, G=1, D=2...
        (((fifths + 7) % 12) + 1, self.minor)
    }

    /// Steps between two keys on the Camelot wheel: 0 same key, 1 a neighbour (a fifth apart,
    /// or the relative major/minor), more for distant keys.
    pub fn distance(self, other: Key) -> u8 {
        let (a, am) = self.camelot();
        let (b, bm) = other.camelot();
        let d = a.abs_diff(b);
        let around = d.min(12 - d);
        around + u8::from(am != bm)
    }

    /// Reads a key as tags write it: "Am", "A minor", "Amin", "F#", "Gb major", "8A" (Camelot),
    /// "o" or other junk gives none.
    pub fn parse(text: &str) -> Option<Key> {
        let t = text.trim();
        if t.is_empty() {
            return None;
        }
        // Camelot: 1–12 then A or B.
        let lower = t.to_ascii_lowercase();
        if let Some(num) = lower
            .strip_suffix('a')
            .or_else(|| lower.strip_suffix('b'))
            .and_then(|n| n.parse::<u8>().ok())
            .filter(|n| (1..=12).contains(n))
        {
            let minor = lower.ends_with('a');
            // Invert `camelot`: position → fifths from C → major tonic.
            let fifths = (num + 12 - 8) % 12;
            let major_tonic = (fifths * 7) % 12;
            let tonic = if minor {
                (major_tonic + 9) % 12
            } else {
                major_tonic
            };
            return Some(Key { tonic, minor });
        }
        let mut chars = t.chars();
        let letter = chars.next()?.to_ascii_uppercase();
        let base: i32 = match letter {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        let rest: String = chars.collect();
        let rest = rest.trim_start();
        let (shift, rest) = if let Some(r) = rest.strip_prefix(['#', '♯']) {
            (1, r)
        } else if let Some(r) = rest.strip_prefix(['b', '♭']) {
            (-1, r)
        } else {
            (0, rest)
        };
        let mode = rest.trim().to_ascii_lowercase();
        let minor = match mode.as_str() {
            "" | "maj" | "major" | "dur" => false,
            "m" | "min" | "minor" | "moll" => true,
            _ => return None,
        };
        Some(Key {
            tonic: (base + shift).rem_euclid(12) as u8,
            minor,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_read_however_they_are_tagged() {
        let k = |s: &str| Key::parse(s).map(Key::name);
        assert_eq!(k("Am").as_deref(), Some("Am"));
        assert_eq!(k("A minor").as_deref(), Some("Am"));
        assert_eq!(k("F#").as_deref(), Some("F#"));
        assert_eq!(k("Gb major").as_deref(), Some("F#"));
        assert_eq!(k("Bbm").as_deref(), Some("Bbm"));
        assert_eq!(k("8A").as_deref(), Some("Am"));
        assert_eq!(k("8B").as_deref(), Some("C"));
        assert_eq!(k("1B").as_deref(), Some("B"));
        assert_eq!(k("12A").as_deref(), Some("C#m"));
        assert_eq!(k("o"), None);
        assert_eq!(k(""), None);
    }

    #[test]
    fn camelot_neighbours_are_one_step() {
        let c = Key::parse("C").expect("C");
        assert_eq!(c.camelot(), (8, false));
        assert_eq!(c.distance(Key::parse("G").expect("G")), 1);
        assert_eq!(c.distance(Key::parse("F").expect("F")), 1);
        assert_eq!(c.distance(Key::parse("Am").expect("Am")), 1);
        assert_eq!(c.distance(c), 0);
        assert_eq!(c.distance(Key::parse("F#").expect("F#")), 6);
        // Camelot round trip for every key.
        for tonic in 0..12 {
            for minor in [false, true] {
                let key = Key { tonic, minor };
                let (n, m) = key.camelot();
                let back = Key::parse(&format!("{n}{}", if m { "A" } else { "B" }));
                assert_eq!(back, Some(key), "{}", key.name());
            }
        }
    }
}
