//! Identifying albums on MusicBrainz, from recorded (here synthetic) answers.
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;

use cadenza_repair::musicbrainz::{self, Fetch, Verdict};
use cadenza_repair::{Album, Confidence, Source, Track};

/// Answers from files by URL; remembers what was asked.
struct Recorded {
    answers: Vec<(&'static str, &'static str)>,
    asked: RefCell<Vec<String>>,
}

impl Fetch for Recorded {
    fn get(&self, url: &str) -> Result<(u16, String), String> {
        self.asked.borrow_mut().push(url.to_owned());
        for (part, file) in &self.answers {
            if url.contains(part) {
                let body = std::fs::read_to_string(format!("tests/fixtures/{file}")).unwrap();
                return Ok((200, body));
            }
        }
        Ok((404, String::new()))
    }
}

fn recorded() -> Recorded {
    Recorded {
        answers: vec![
            ("/release?query=", "synthetic-mb-search-night-drive.json"),
            ("/release/11111111", "synthetic-mb-release-11111111.json"),
            ("/release/22222222", "synthetic-mb-release-22222222.json"),
        ],
        asked: RefCell::new(Vec::new()),
    }
}

fn track(id: i64, file: &str, ms: u64, tags: &[(&str, &str)]) -> Track {
    Track {
        id,
        file_name: file.to_owned(),
        duration_ms: ms,
        art: None,
        fields: tags
            .iter()
            .map(|(k, v)| ((*k).to_owned(), vec![(*v).to_owned()]))
            .collect(),
    }
}

/// Night Drive with sloppy tags: no album artist, a misspelt title, no ids.
fn night_drive() -> Album {
    Album {
        id: 7,
        folder: "Gamma - Night Drive".into(),
        tracks: vec![
            track(
                1,
                "01 Night Drive.flac",
                200_400,
                &[
                    ("title", "Night Drive"),
                    ("artist", "Gamma"),
                    ("album", "Night Drive"),
                    ("tracknumber", "1"),
                ],
            ),
            track(
                2,
                "02 Neon.flac",
                186_000,
                &[
                    ("title", "Neon"),
                    ("artist", "Gamma ft Delta"),
                    ("album", "Night Drive"),
                    ("tracknumber", "2"),
                ],
            ),
            track(
                3,
                "03 Taillights.flac",
                239_000,
                &[
                    ("title", "Tail Lights"),
                    ("artist", "Gamma"),
                    ("album", "Night Drive"),
                    ("tracknumber", "3"),
                ],
            ),
        ],
    }
}

#[test]
fn a_clear_match_proposes_sourced_values() {
    let album = night_drive();
    let fetch = recorded();
    let verdict = musicbrainz::identify(&album, &fetch, 5).unwrap();
    let Verdict::Match { release, score } = verdict else {
        panic!("{verdict:?}");
    };
    assert_eq!(release.id, "11111111-1111-4111-8111-111111111111");
    assert!(score >= 0.9, "{score}");

    // What went out: the album title, its artist and its track count; nothing else. The
    // low-scoring search result wasn't looked up.
    let asked = fetch.asked.borrow();
    assert_eq!(asked.len(), 3, "{asked:?}");
    assert!(
        asked[0].contains("Night%20Drive")
            && asked[0].contains("Gamma")
            && asked[0].contains("tracks%3A3")
    );
    assert!(!asked.iter().any(|u| u.contains("33333333")));

    let f = musicbrainz::propose(&album, &release, Confidence::High).unwrap();
    assert_eq!(
        f.source,
        Source::MusicBrainz {
            release: release.id.clone()
        }
    );
    let get = |t: i64, field: &str| {
        f.changes
            .iter()
            .find(|c| c.track_id == t && c.field == field)
            .map(|c| c.after[0].clone())
    };
    assert_eq!(get(1, "albumartist").as_deref(), Some("Gamma"));
    // The composer from the performed work (not the lyricist or producer); one song only has
    // one in the fixture, so the others get none.
    let all = |t: i64, field: &str| {
        f.changes
            .iter()
            .find(|c| c.track_id == t && c.field == field)
            .map(|c| c.after.clone())
    };
    assert_eq!(all(1, "composer"), Some(vec!["Dana Example".to_owned()]));
    assert_eq!(
        all(1, "composersort"),
        Some(vec!["Example, Dana".to_owned()])
    );
    assert_eq!(
        all(1, "musicbrainz_workid"),
        Some(vec!["w1111111-0000-4000-8000-000000000001".to_owned()])
    );
    assert_eq!(all(2, "composer"), None);
    assert_eq!(get(2, "artist").as_deref(), Some("Gamma feat. Delta"));
    assert_eq!(get(1, "date").as_deref(), Some("2010-03-01"));
    assert_eq!(get(1, "label").as_deref(), Some("Fixture Records"));
    assert_eq!(get(3, "tracktotal").as_deref(), Some("3"));
    assert_eq!(
        get(1, "musicbrainz_albumid").as_deref(),
        Some(release.id.as_str())
    );
    assert_eq!(
        get(2, "musicbrainz_trackid").as_deref(),
        Some("r1111111-0000-4000-8000-000000000002")
    );
    // Values already right aren't "changed".
    assert_eq!(get(1, "title"), None);
    assert_eq!(get(3, "title"), None);
    // Every value is in the release: grounding.
    let release_text =
        std::fs::read_to_string("tests/fixtures/synthetic-mb-release-11111111.json").unwrap();
    for c in &f.changes {
        assert!(
            release_text.contains(&c.after[0])
                || c.after[0] == "Gamma feat. Delta"
                || c.after[0].chars().all(|ch| ch.is_ascii_digit()),
            "{c:?}"
        );
    }
}

#[test]
fn a_release_id_already_tagged_settles_it() {
    let mut album = night_drive();
    for t in &mut album.tracks {
        t.fields.insert(
            "musicbrainz_albumid".into(),
            vec!["22222222-2222-4222-8222-222222222222".into()],
        );
    }
    let r2 = musicbrainz::parse_release(
        &std::fs::read_to_string("tests/fixtures/synthetic-mb-release-22222222.json").unwrap(),
    )
    .unwrap();
    assert_eq!(musicbrainz::score(&album, &r2), 1.0);
}

#[test]
fn two_pressings_alike_are_close_not_a_match() {
    let album = night_drive();
    let r1 = musicbrainz::parse_release(
        &std::fs::read_to_string("tests/fixtures/synthetic-mb-release-11111111.json").unwrap(),
    )
    .unwrap();
    let mut other = r1.clone();
    other.id = "44444444-4444-4444-8444-444444444444".into();
    other.country = Some("US".into());
    match musicbrainz::decide(&album, vec![r1, other]) {
        Verdict::Close { candidates } => assert_eq!(candidates.len(), 2),
        v => panic!("{v:?}"),
    }
}

#[test]
fn nothing_alike_is_no_match() {
    let mut album = night_drive();
    for t in &mut album.tracks {
        t.duration_ms = 60_000;
        t.fields
            .insert("title".into(), vec!["Something Else".into()]);
        t.fields.insert("album".into(), vec!["Other".into()]);
    }
    let r2 = musicbrainz::parse_release(
        &std::fs::read_to_string("tests/fixtures/synthetic-mb-release-22222222.json").unwrap(),
    )
    .unwrap();
    assert_eq!(musicbrainz::decide(&album, vec![r2]), Verdict::None);
}

#[test]
fn a_reissue_gets_the_original_year_when_the_style_guide_says() {
    let album = night_drive();
    let mut reissue = musicbrainz::parse_release(
        &std::fs::read_to_string("tests/fixtures/synthetic-mb-release-11111111.json").unwrap(),
    )
    .unwrap();
    reissue.date = Some("2015-05-05".into());
    let date = |original: bool| {
        musicbrainz::propose_styled(&album, &reissue, Confidence::High, original)
            .unwrap()
            .changes
            .iter()
            .find(|c| c.track_id == 1 && c.field == "date")
            .map(|c| c.after[0].clone())
    };
    assert_eq!(date(false).as_deref(), Some("2015-05-05"));
    assert_eq!(date(true).as_deref(), Some("2010-03-01"));
}
