//! Album of the Day and artist pictures, from Deezer answers recorded on 2026-12-13.
#![allow(clippy::unwrap_used)]

use std::cell::RefCell;
use std::collections::BTreeSet;

use cadenza_repair::deezer;
use cadenza_repair::discover::{self, Owned, Seed};
use cadenza_repair::musicbrainz::Fetch;
use cadenza_repair::text::artist_key;

/// Answers from the recordings by URL; anything not recorded is a 404.
struct Recorded {
    asked: RefCell<Vec<String>>,
}

impl Fetch for Recorded {
    fn get(&self, url: &str) -> Result<(u16, String), String> {
        self.asked.borrow_mut().push(url.to_owned());
        let file = if url.contains("/search/artist?q=Rammstein") {
            "recorded-deezer-search-rammstein.json".to_owned()
        } else if let Some(rest) = url.strip_prefix("https://api.deezer.com/artist/") {
            let (id, what) = rest.split_once('/').unwrap();
            let what = what.split('?').next().unwrap();
            format!("recorded-deezer-{what}-{id}.json")
        } else {
            return Ok((404, String::new()));
        };
        match std::fs::read_to_string(format!("tests/fixtures/{file}")) {
            Ok(body) => Ok((200, body)),
            Err(_) => Ok((404, String::new())),
        }
    }
}

fn recorded() -> Recorded {
    Recorded {
        asked: RefCell::new(Vec::new()),
    }
}

fn rammstein_fan() -> (Vec<Seed>, Owned) {
    let seeds = vec![Seed {
        name: "Rammstein".into(),
        weight: 2.0,
        recent: true,
    }];
    let mut owned = Owned::default();
    for a in ["Rammstein", "Metallica"] {
        owned.artists.insert(artist_key(a));
    }
    (seeds, owned)
}

#[test]
fn artist_search_finds_the_artist_and_their_picture() {
    let body =
        std::fs::read_to_string("tests/fixtures/recorded-deezer-search-rammstein.json").unwrap();
    let found = deezer::named(deezer::parse_artists(&body).unwrap(), "rammstein");
    let top = &found[0];
    assert_eq!(top.name, "Rammstein");
    assert_eq!(top.id, 464);
    assert!(top.has_picture());
    assert!(top.picture_xl.contains("1000x1000"), "{}", top.picture_xl);
    // Other results ("Apocalyptica"…) aren't Rammstein.
    assert!(
        found
            .iter()
            .all(|a| deezer::same_name(&a.name, "Rammstein"))
    );
}

#[test]
fn deezer_errors_are_reported() {
    let err = deezer::parse_artists(
        r#"{"error":{"type":"DataException","message":"no data","code":800}}"#,
    )
    .unwrap_err();
    assert!(err.contains("no data"), "{err}");
}

#[test]
fn studio_albums_only() {
    let body = std::fs::read_to_string("tests/fixtures/recorded-deezer-albums-464.json").unwrap();
    let studio: Vec<String> = deezer::parse_albums(&body)
        .unwrap()
        .into_iter()
        .filter(discover::is_studio)
        .map(|a| a.title)
        .collect();
    assert!(studio.contains(&"Mutter".to_owned()), "{studio:?}");
    for not in ["Live in Mexico City", "Remixes", "Paris (Live)", "Engel"] {
        assert!(!studio.contains(&not.to_owned()), "{not} in {studio:?}");
    }
    assert_eq!(
        discover::title_key("Sehnsucht (Remastered 2023)"),
        discover::title_key("Sehnsucht")
    );
}

#[test]
fn a_rammstein_fan_gets_something_close_they_dont_have() {
    let (seeds, owned) = rammstein_fan();
    let mut picks = BTreeSet::new();
    let mut further = 0;
    for day in 1..=20 {
        let fetch = recorded();
        let pick = discover::pick(
            &seeds,
            &owned,
            discover::day_seed(&format!("2026-12-{day:02}"), 0),
            &fetch,
        )
        .unwrap()
        .expect("a pick");
        // Never an artist the library has, never a live record or single.
        let key = artist_key(&pick.artist);
        assert!(
            !owned.artists.contains(&key) && key != "rammstein",
            "{pick:?}"
        );
        assert_eq!(pick.because, ["Rammstein"]);
        assert!(pick.recent);
        assert!(pick.cover_url.starts_with("https://"), "{pick:?}");
        let reason = pick.reason();
        match &pick.via {
            None => assert_eq!(reason, "Because you've been playing Rammstein."),
            Some(via) => {
                further += 1;
                assert!(
                    reason.contains(via.as_str()) && reason.contains("Rammstein"),
                    "{reason}"
                );
            }
        }
        picks.insert(pick.artist.clone());
    }
    // The same day gives the same album; different days vary.
    let a = discover::pick(
        &seeds,
        &owned,
        discover::day_seed("2026-12-13", 0),
        &recorded(),
    )
    .unwrap();
    let b = discover::pick(
        &seeds,
        &owned,
        discover::day_seed("2026-12-13", 0),
        &recorded(),
    )
    .unwrap();
    assert_eq!(a, b);
    assert!(picks.len() >= 4, "only {picks:?}");
    assert!(
        (1..15).contains(&further),
        "{further} of 20 days went further out"
    );
}

#[test]
fn past_picks_and_turned_down_artists_are_left_out() {
    let (seeds, mut owned) = rammstein_fan();
    let seed = discover::day_seed("2026-12-13", 0);
    let first = discover::pick(&seeds, &owned, seed, &recorded())
        .unwrap()
        .unwrap();
    owned.past_albums.insert(first.album_id);
    owned.skipped_artists.insert(artist_key(&first.artist));
    let second = discover::pick(&seeds, &owned, seed, &recorded())
        .unwrap()
        .unwrap();
    assert_ne!(second.artist, first.artist);
}

#[test]
fn offline_is_an_error_not_an_empty_day() {
    struct Down;
    impl Fetch for Down {
        fn get(&self, _: &str) -> Result<(u16, String), String> {
            Err("no connection".into())
        }
    }
    let (seeds, owned) = rammstein_fan();
    let err = discover::pick(&seeds, &owned, 1, &Down).unwrap_err();
    assert!(err.contains("no connection"));
}
