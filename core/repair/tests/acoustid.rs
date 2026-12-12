//! AcoustID answers (synthetic) and how they feed MusicBrainz matching.
#![allow(clippy::unwrap_used)]

use cadenza_repair::acoustid;
use cadenza_repair::musicbrainz::{self, Fetch, Verdict};
use cadenza_repair::{Album, Track};

fn read(name: &str) -> String {
    std::fs::read_to_string(format!("tests/fixtures/{name}")).unwrap()
}

#[test]
fn answers_are_read_and_releases_voted() {
    let one = acoustid::parse(&read("synthetic-acoustid-track1.json"))
        .unwrap()
        .unwrap();
    assert_eq!(one.score, 0.97);
    assert_eq!(one.releases.len(), 2);
    let three = acoustid::parse(&read("synthetic-acoustid-track3.json"))
        .unwrap()
        .unwrap();
    // The release both songs are on comes first; one song's other release isn't enough.
    assert_eq!(
        acoustid::releases(&[one, three], 3),
        vec!["11111111-1111-4111-8111-111111111111".to_owned()]
    );
    assert_eq!(
        acoustid::parse(&read("synthetic-acoustid-error.json")).unwrap_err(),
        "AcoustID: invalid API key"
    );
    assert_eq!(
        acoustid::parse(r#"{"status":"ok","results":[]}"#).unwrap(),
        None
    );
}

#[test]
fn the_request_carries_only_the_fingerprint_and_duration() {
    let url = acoustid::lookup_url("KEY", 200, "AQAAT0mUaEkSRZE");
    assert!(url.starts_with("https://api.acoustid.org/v2/lookup?"));
    assert!(url.contains("duration=200") && url.contains("fingerprint=AQAAT0mUaEkSRZE"));
    assert!(url.contains("meta=recordings+releaseids"));
}

struct Mb;

impl Fetch for Mb {
    fn get(&self, url: &str) -> Result<(u16, String), String> {
        if url.contains("/release/11111111") {
            return Ok((200, read("synthetic-mb-release-11111111.json")));
        }
        panic!("unexpected request {url}");
    }
}

/// An album with no album title or artist: nothing to search for, but fingerprints found it.
#[test]
fn fingerprints_match_an_album_with_poor_tags() {
    let t = |id: i64, ms: u64| Track {
        id,
        file_name: format!("track{id}.flac"),
        duration_ms: ms,
        fields: [("title".to_owned(), vec![format!("Track {id}")])].into(),
        art: None,
    };
    let album = Album {
        id: 3,
        folder: "Unknown".into(),
        tracks: vec![t(1, 200_400), t(2, 186_000), t(3, 239_000)],
    };
    assert_eq!(
        musicbrainz::identify(&album, &Mb, 3).unwrap(),
        Verdict::None
    );
    let ids = vec!["11111111-1111-4111-8111-111111111111".to_owned()];
    match musicbrainz::identify_with(&album, &Mb, 3, &ids).unwrap() {
        Verdict::Match { release, score } => {
            assert_eq!(release.id, ids[0]);
            assert!(score >= 0.9, "{score}");
        }
        v => panic!("{v:?}"),
    }
}
