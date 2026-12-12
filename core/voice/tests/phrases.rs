//! The synthesised phrase set: every phrase must do what the table says.

#![allow(clippy::unwrap_used)]

use cadenza_voice::{Context, Entry, Index, Kind, Outcome, local, wants_ai};

fn entry(kind: Kind, id: &str, name: &str, artist: Option<&str>) -> Entry {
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

pub fn library() -> Context {
    use Kind::*;
    let mut beatles = entry(Artist, "beatles", "The Beatles", None);
    beatles.aliases.push("Beatles, The".to_owned());
    let entries = vec![
        entry(Artist, "radiohead", "Radiohead", None),
        entry(Album, "1", "OK Computer", Some("Radiohead")),
        entry(
            Album,
            "2",
            "OK Computer OKNOTOK 1997 2017",
            Some("Radiohead"),
        ),
        entry(Track, "t1", "Paranoid Android", Some("Radiohead")),
        entry(Artist, "sigur", "Sigur Rós", None),
        entry(Album, "8", "( )", Some("Sigur Rós")),
        entry(Artist, "acdc", "AC/DC", None),
        entry(Album, "11", "Back in Black", Some("AC/DC")),
        entry(Artist, "vanhalen", "Van Halen", None),
        entry(Album, "3", "1984", Some("Van Halen")),
        entry(Artist, "bjork", "Björk", None),
        entry(Album, "12", "Homogenic", Some("Björk")),
        beatles,
        entry(Album, "4", "Abbey Road", Some("The Beatles")),
        entry(Artist, "kesha", "Ke$ha", None),
        entry(Artist, "pink", "P!nk", None),
        entry(Artist, "blink", "blink-182", None),
        entry(Artist, "zep", "Led Zeppelin", None),
        entry(Album, "7", "Led Zeppelin IV", Some("Led Zeppelin")),
        entry(Album, "5", "Live", Some("Band A")),
        entry(Album, "6", "Live", Some("Band B")),
        entry(Artist, "banda", "Band A", None),
        entry(Artist, "bandb", "Band B", None),
        entry(Playlist, "9", "Road Trip", None),
        entry(Playlist, "10", "Sunday Morning", None),
        entry(Mix, "wind-down", "Wind Down", None),
        entry(Mix, "rediscover", "Rediscover", None),
        entry(Genre, "Jazz", "Jazz", None),
        entry(Genre, "Rock", "Rock", None),
        entry(Track, "t2", "So What", Some("Miles Davis")),
        {
            let mut t = entry(Track, "t3", "Rock n Roll", Some("Pusha T"));
            t.weight = 12.0;
            t
        },
        entry(Track, "t4", "Rock N Roll", Some("Mos Def")),
        entry(Track, "t5", "Back in Black", Some("AC/DC")),
        entry(Track, "t6", "Feedback", Some("Kanye West")),
        entry(Track, "t7", "Feedback", Some("Janet Jackson")),
        entry(Genre, "Hip Hop", "Hip Hop", None),
    ];
    Context {
        library: Index::new(entries),
        devices: Index::new(vec![
            entry(Kind::Device, "dev-desk", "Desktop", None),
            entry(Kind::Device, "dev-phone", "Phone", None),
        ]),
        has_current: true,
    }
}

fn describe(transcript: &str, ctx: &Context) -> String {
    let i = local(transcript, ctx);
    if wants_ai(&i) {
        return "ai".to_owned();
    }
    match i.outcome {
        Outcome::Run(r) => {
            let action = r.intent.action.map(|a| a.as_str()).unwrap_or("?");
            match r.target {
                Some(t) => format!("run {action} {}:{}", t.kind.as_str(), t.id),
                None => format!("run {action}"),
            }
        }
        Outcome::Choose { field, .. } => format!("choose {}", format!("{field:?}").to_lowercase()),
        Outcome::NotFound { .. } => "notfound".to_owned(),
        Outcome::NeedsAi => "ai".to_owned(),
        Outcome::Unsupported { .. } => "unsupported".to_owned(),
        Outcome::Ask { .. } => "ask".to_owned(),
    }
}

#[test]
fn every_phrase_does_what_the_table_says() {
    let ctx = library();
    let table = include_str!("phrases.txt");
    let mut failures = Vec::new();
    let mut count = 0;
    for line in table
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let (phrase, want) = line.split_once(" | ").expect("phrase | expected");
        count += 1;
        let got = describe(phrase, &ctx);
        if got != want.trim() {
            failures.push(format!("{phrase:?}: wanted {want:?}, got {got:?}"));
        }
    }
    assert!(count >= 80, "only {count} phrases");
    assert!(
        failures.is_empty(),
        "{} of {count} wrong:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn a_random_album_is_one_of_theirs_and_varies() {
    let ctx = library();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..60 {
        seen.insert(describe("play a random album by radiohead", &ctx));
    }
    let want: std::collections::HashSet<String> = ["run play album:1", "run play album:2"]
        .map(str::to_owned)
        .into();
    assert_eq!(seen, want);
    // An artist with no albums isn't played some other way: it's not found locally, which
    // hands it to the AI path (when there is one).
    assert_eq!(describe("play a random album by kesha", &ctx), "ai");
}
