//! Genre fixes from recorded MusicBrainz answers (Rammstein's Mutter, Danny Elfman's
//! Spider-Man score) and from album titles.
#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;

use cadenza_repair::genre;
use cadenza_repair::musicbrainz::parse_release;
use cadenza_repair::{Album, Check, Confidence, Source, Style, Track};

fn release(id: &str) -> cadenza_repair::musicbrainz::Release {
    let body =
        std::fs::read_to_string(format!("tests/fixtures/recorded-mb-release-{id}.json")).unwrap();
    parse_release(&body).unwrap()
}

const MUTTER: &str = "9da5a7f9-bb2b-3421-bf82-29b4f124c6b3";
const SPIDER_MAN: &str = "4bf576e4-a439-4dcc-b679-51acc884b362";

fn album(id: i64, title: &str, artist: &str, genres: &[&str]) -> Album {
    Album {
        id,
        folder: title.into(),
        tracks: genres
            .iter()
            .enumerate()
            .map(|(i, g)| Track {
                id: id * 100 + i as i64,
                file_name: format!("{i:02}.flac"),
                fields: [
                    ("album".to_owned(), vec![title.to_owned()]),
                    ("albumartist".to_owned(), vec![artist.to_owned()]),
                    ("genre".to_owned(), vec![(*g).to_owned()]),
                ]
                .into(),
                ..Default::default()
            })
            .collect(),
    }
}

#[test]
fn rammstein_is_metal_not_rock() {
    let r = release(MUTTER);
    let v = genre::from_release(&r).unwrap();
    assert_eq!(v.family, "Metal");
    assert_eq!(v.specific.as_deref(), Some("industrial metal"));
    assert_eq!(v.confidence, Confidence::High);

    let a = album(1, "Mutter", "Rammstein", &["Rock", "Rock", "Rock"]);
    let f = genre::from_musicbrainz(&a, &r, &Style::default(), &BTreeMap::new()).unwrap();
    assert_eq!(f.check, Check::Genre);
    assert_eq!(
        f.source,
        Source::MusicBrainz {
            release: MUTTER.into()
        }
    );
    assert_eq!(f.changes.len(), 3);
    assert!(f.changes.iter().all(|c| c.after == ["Metal"]));
    assert!(f.reason.starts_with("Metal, not “Rock”"), "{}", f.reason);
    assert!(f.reason.contains("industrial metal"), "{}", f.reason);

    // Spelled the library's way; the owner can ask for the specific genre.
    let lib: BTreeMap<String, usize> =
        [("Heavy Metal".to_owned(), 2), ("metal".to_owned(), 50)].into();
    let f = genre::from_musicbrainz(&a, &r, &Style::default(), &lib).unwrap();
    assert_eq!(f.changes[0].after, ["metal"]);
    let specific = Style {
        specific_genres: true,
        ..Style::default()
    };
    let f = genre::from_musicbrainz(&a, &r, &specific, &BTreeMap::new()).unwrap();
    assert_eq!(f.changes[0].after, ["Industrial Metal"]);
}

#[test]
fn a_genre_already_in_the_family_is_left_alone() {
    let r = release(MUTTER);
    for kept in [
        &["Industrial Metal", "Industrial Metal"][..],
        &["Neue Deutsche Härte", "Metal"],
        &["Metal", "Metal", "Rock"],
    ] {
        let a = album(2, "Mutter", "Rammstein", kept);
        assert_eq!(
            genre::from_musicbrainz(&a, &r, &Style::default(), &BTreeMap::new()),
            None,
            "{kept:?}"
        );
    }
    // Only the songs that don't fit change.
    let a = album(3, "Mutter", "Rammstein", &["Metal", "Rock", "Pop"]);
    let f = genre::from_musicbrainz(&a, &r, &Style::default(), &BTreeMap::new()).unwrap();
    assert_eq!(f.changes.len(), 2);
    assert!(f.reason.contains("mixed genres"));
}

#[test]
fn a_film_score_is_a_soundtrack_not_pop() {
    let r = release(SPIDER_MAN);
    let v = genre::from_release(&r).unwrap();
    assert_eq!(v.family, "Soundtrack");
    assert_eq!(v.confidence, Confidence::High);
    let a = album(
        4,
        "Spider-Man (Original Motion Picture Score)",
        "Danny Elfman",
        &["Pop", "Pop"],
    );
    let f = genre::from_musicbrainz(&a, &r, &Style::default(), &BTreeMap::new()).unwrap();
    assert!(f.changes.iter().all(|c| c.after == ["Soundtrack"]));
}

#[test]
fn offline_the_title_says_soundtrack() {
    let score = album(
        5,
        "Spider-Man (Original Motion Picture Score)",
        "Danny Elfman",
        &["Pop", "Pop"],
    );
    let other = album(6, "Mutter", "Rammstein", &["Rock"]);
    let found = cadenza_repair::scan(&[score, other], &Style::default());
    let genres: Vec<_> = found.iter().filter(|f| f.check == Check::Genre).collect();
    assert_eq!(genres.len(), 1, "{found:?}");
    assert_eq!(genres[0].album_id, 5);
    assert_eq!(genres[0].confidence, Confidence::Medium);
    assert!(
        genres[0]
            .changes
            .iter()
            .all(|c| c.after == ["Soundtrack"] && c.before == ["Pop"])
    );
}

#[test]
fn a_genre_list_without_the_family_proposes_nothing() {
    let style = Style {
        genres: vec!["Rock".into(), "Pop".into()],
        ..Style::default()
    };
    let a = album(7, "Mutter", "Rammstein", &["Rock"]);
    assert_eq!(
        genre::from_musicbrainz(&a, &release(MUTTER), &style, &BTreeMap::new()),
        None
    );
}

#[test]
fn ai_genres_keep_only_known_families() {
    use cadenza_repair::ai::{genre_findings, genre_items};
    let albums = vec![
        album(10, "Mutter", "Rammstein", &["Rock", "Rock"]),
        album(11, "Obscure Demo", "Nobody", &["Pop"]),
        album(12, "Kind of Blue", "Miles Davis", &["Jazz"]),
        album(13, "Thriller", "Michael Jackson", &["Pop"]),
    ];
    let items = genre_items(&albums);
    assert_eq!(items.len(), 4);
    assert_eq!(items[0].current, ["Rock"]);
    let answer = serde_json::json!({ "albums": [
        { "i": 0, "genre": "Metal" },
        { "i": 1, "genre": "Unknown" },
        { "i": 2, "genre": "Jazz" },
        { "i": 3, "genre": "Moonbeam" },
        { "i": 9, "genre": "Rock" },
    ]});
    let found = genre_findings(
        &albums,
        &items,
        &answer,
        "a-model",
        &Style::default(),
        &BTreeMap::new(),
    );
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0].album_id, 10);
    assert_eq!(found[0].confidence, Confidence::Medium);
    assert_eq!(
        found[0].source,
        Source::AiGenre {
            model: "a-model".into()
        }
    );
    assert!(found[0].changes.iter().all(|c| c.after == ["Metal"]));
}
