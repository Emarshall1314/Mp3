//! Artist pictures and Album of the Day end to end, with Deezer answered from the recordings in
//! core/repair/tests/fixtures (2026-12-13).

#![allow(clippy::unwrap_used)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cadenza_api::{ApiEvent, Cadenza, RepairFetch, TrackEdit};
use cadenza_engine::Capture;
use cadenza_testkit::fixtures_dir;

fn recordings() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../repair/tests/fixtures")
}

/// Deezer from the recordings; every picture is the fixture cover.
struct Recorded {
    asked: Mutex<Vec<String>>,
}

impl RepairFetch for Recorded {
    fn get(&self, url: &str) -> Result<(u16, String), String> {
        self.asked.lock().unwrap().push(url.to_owned());
        let file = if url.contains("/search/artist?q=Rammstein") {
            "recorded-deezer-search-rammstein.json".to_owned()
        } else if url.contains("/search/artist?q=50%20Cent") {
            "recorded-deezer-search-50-cent.json".to_owned()
        } else if url.contains("/search/artist?q=Rammstien") {
            "recorded-deezer-search-rammstien.json".to_owned()
        } else if let Some(rest) = url.strip_prefix("https://api.deezer.com/artist/") {
            let (id, what) = rest.split_once('/').unwrap();
            format!(
                "recorded-deezer-{}-{id}.json",
                what.split('?').next().unwrap()
            )
        } else {
            return Ok((404, String::new()));
        };
        match std::fs::read_to_string(recordings().join(file)) {
            Ok(body) => Ok((200, body)),
            Err(_) => Ok((404, String::new())),
        }
    }
    fn get_bytes(&self, url: &str) -> Result<(u16, Vec<u8>), String> {
        self.asked.lock().unwrap().push(url.to_owned());
        if url.starts_with("https://cdn-images.dzcdn.net/") {
            Ok((
                200,
                std::fs::read(fixtures_dir().join("artwork/folder_art_album/cover.jpg")).unwrap(),
            ))
        } else {
            Ok((404, Vec::new()))
        }
    }
}

fn copy_dir(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap() {
        let e = e.unwrap();
        let dst = to.join(e.file_name());
        if e.file_type().unwrap().is_dir() {
            copy_dir(&e.path(), &dst);
        } else {
            std::fs::copy(e.path(), &dst).unwrap();
        }
    }
}

fn wait(what: &str, cond: impl Fn() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(
            start.elapsed() < Duration::from_secs(30),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// A library of one album, retagged as Rammstein's "Mutter".
fn rammstein_library(tmp: &Path) -> (Cadenza, Arc<Mutex<Vec<ApiEvent>>>) {
    // SAFETY: set before any library opens in this test binary.
    unsafe { std::env::set_var("CADENZA_NO_DISCOVERY", "1") };
    let music = tmp.join("music");
    copy_dir(
        &fixtures_dir().join("library/Alpha Band"),
        &music.join("Alpha Band"),
    );
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let app = Cadenza::open(
        &tmp.join("data"),
        Some(Box::new(Capture::new())),
        move |e| sink.lock().unwrap().push(e),
    )
    .unwrap();
    let count =
        |f: &dyn Fn(&ApiEvent) -> bool| events.lock().unwrap().iter().filter(|e| f(e)).count();
    app.add_root(&music).unwrap();
    wait("first scan", || {
        count(&|e| matches!(e, ApiEvent::ScanFinished { .. })) >= 1
    });
    let album = app.albums(cadenza_api::AlbumSort::Title, 0, 10).unwrap()[0].id;
    let ids: Vec<i64> = app
        .album(album)
        .unwrap()
        .tracks
        .iter()
        .map(|t| t.id)
        .collect();
    let edits = ids
        .iter()
        .map(|&id| TrackEdit {
            track_id: id,
            fields: BTreeMap::from([
                ("artist".to_owned(), vec!["Rammstein".to_owned()]),
                ("albumartist".to_owned(), vec!["Rammstein".to_owned()]),
                ("album".to_owned(), vec!["Mutter".to_owned()]),
            ]),
            pictures: None,
        })
        .collect();
    app.edit_tracks(edits, "Make it Rammstein").unwrap();
    wait("retag and rescan", || {
        app.artists().unwrap().iter().any(|a| a.name == "Rammstein")
    });
    (app, events)
}

#[test]
fn artist_pictures_found_chosen_and_reset() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, _) = rammstein_library(tmp.path());
    let fetch = Arc::new(Recorded {
        asked: Mutex::new(Vec::new()),
    });
    app.replace_discover_fetch(fetch.clone());
    let automatic = app.artist_page("Rammstein").unwrap();
    assert_eq!(automatic.art_source, None);

    // Search: Rammstein first, with a picture to show.
    let found = app.artist_photo_search("Rammstein").unwrap();
    assert_eq!(found[0].name, "Rammstein");
    assert!(found[0].exact);
    assert!(
        found[0].preview.starts_with("data:image/jpeg;base64,/9j/"),
        "{}",
        &found[0].preview[..40]
    );
    assert!(found[0].url.contains("1000x1000"));
    // Deezer also answers Apocalyptica, Till Lindemann…: only Rammstein is offered.
    assert_eq!(
        found.len(),
        1,
        "{:?}",
        found.iter().map(|p| &p.name).collect::<Vec<_>>()
    );
    // "50 Cent" brings 2Pac, DMX, The Game… from Deezer; only 50 Cent is offered.
    let fifty = app.artist_photo_search("50 Cent").unwrap();
    let names: Vec<_> = fifty.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["50 Cent"]);
    assert!(fifty[0].exact);
    // Misspelt: nobody has the name, so the closest three, marked as other names.
    let close = app.artist_photo_search("Rammstien").unwrap();
    let names: Vec<_> = close.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["Rammstein", "Ramslien", "Rammsie Hartman"]);
    assert!(close.iter().all(|p| !p.exact));

    // Choosing it downloads the full picture and uses it.
    let hash = app
        .set_artist_photo(&["Rammstein".into()], &found[0].url)
        .unwrap();
    let page = app.artist_page("Rammstein").unwrap();
    assert_eq!(page.art_hash.as_deref(), Some(hash.as_str()));
    assert_eq!(page.art_source.as_deref(), Some("online"));
    let row = app
        .artists()
        .unwrap()
        .into_iter()
        .find(|a| a.name == "Rammstein")
        .unwrap();
    assert_eq!(row.art_hash.as_deref(), Some(hash.as_str()));
    assert!(
        fetch
            .asked
            .lock()
            .unwrap()
            .iter()
            .any(|u| u == &found[0].url)
    );

    // Back to the latest cover.
    app.reset_artist_art(&["rammstein".into()]).unwrap();
    assert_eq!(app.artist_page("Rammstein").unwrap(), automatic);

    // Without asking: the same-named artist's picture.
    assert!(app.find_artist_photo("Rammstein").unwrap());
    assert_eq!(
        app.artist_page("Rammstein").unwrap().art_source.as_deref(),
        Some("online")
    );
    // A name Deezer doesn't know (a 404 here) is an error, not a silent "no picture".
    assert!(app.find_artist_photo("Nobody At All").is_err());

    // A cover from the library, for several artists at once.
    let cover = automatic.art_hash.clone().unwrap();
    app.set_artist_art(
        &["Rammstein".into(), "Someone Else".into()],
        &cover,
        "cover",
    )
    .unwrap();
    assert_eq!(
        app.artist_page("Rammstein").unwrap().art_source.as_deref(),
        Some("cover")
    );
    assert!(
        app.set_artist_art(&["Rammstein".into()], "not-a-hash", "cover")
            .is_err()
    );
}

#[test]
fn album_of_the_day() {
    let tmp = tempfile::tempdir().unwrap();
    let (app, _) = rammstein_library(tmp.path());
    let fetch = Arc::new(Recorded {
        asked: Mutex::new(Vec::new()),
    });
    app.replace_discover_fetch(fetch.clone());

    // Off until turned on: nothing is sent.
    assert_eq!(app.album_of_the_day("2026-12-13").unwrap(), None);
    assert!(fetch.asked.lock().unwrap().is_empty());
    app.set_discover(true).unwrap();

    let today = app
        .album_of_the_day("2026-12-13")
        .unwrap()
        .expect("an album");
    assert_eq!(today.day, "2026-12-13");
    assert_ne!(today.pick.artist, "Rammstein");
    assert_eq!(today.pick.because, ["Rammstein"]);
    assert!(today.reason.contains("Rammstein"), "{}", today.reason);
    assert!(today.cover_hash.is_some());
    // Asked again the same day: the same album, nothing fetched.
    let asked = fetch.asked.lock().unwrap().len();
    assert_eq!(
        app.album_of_the_day("2026-12-13").unwrap(),
        Some(today.clone())
    );
    assert_eq!(fetch.asked.lock().unwrap().len(), asked);

    // "Not for me": a different artist, and that one isn't suggested again.
    let other = app.another_album("2026-12-13", true).unwrap().unwrap();
    assert_ne!(other.pick.artist, today.pick.artist);
    assert_eq!(other.attempt, 1);
    for day in 14..=20 {
        let d = app
            .album_of_the_day(&format!("2026-12-{day}"))
            .unwrap()
            .unwrap();
        assert_ne!(d.pick.artist, today.pick.artist);
    }
    // History: newest first, no album twice.
    let history = app.discover_history();
    assert_eq!(history.len(), 8);
    assert_eq!(history[0].day, "2026-12-20");
    let mut ids: Vec<u64> = history.iter().map(|d| d.pick.album_id).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 8);
    assert!(app.album_of_the_day("not a day").is_err());
}
