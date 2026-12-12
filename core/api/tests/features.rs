//! The data auto mixes need (docs/AUTO_MIXES.md §2), end to end: scanning fills the feature
//! table from tags and analysis, listens record their detail, and another player's history imports.

#![allow(clippy::unwrap_used)]

use std::time::{Duration, Instant};

use cadenza_api::{Cadenza, PlaySource, SongSort};
use cadenza_engine::Capture;
use cadenza_testkit::fixtures_dir;

fn copy_dir(from: &std::path::Path, to: &std::path::Path) {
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
            start.elapsed() < Duration::from_secs(60),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn scanning_fills_features_and_listens_keep_their_detail() {
    let tmp = tempfile::tempdir().unwrap();
    let music = tmp.path().join("music");
    copy_dir(
        &fixtures_dir().join("library/Alpha Band"),
        &music.join("Alpha Band"),
    );
    std::fs::create_dir_all(music.join("Tagged")).unwrap();
    std::fs::copy(
        fixtures_dir().join("tags/flac_vorbis.flac"),
        music.join("Tagged/rich.flac"),
    )
    .unwrap();
    let app = Cadenza::open(
        &tmp.path().join("data"),
        Some(Box::new(Capture::new())),
        |_| {},
    )
    .unwrap();
    app.add_root(&music).unwrap();
    wait("the scan", || {
        app.scan_status().last_report.is_some() && !app.scan_status().running
    });
    app.analyse_features_blocking();

    let songs = app.songs(SongSort::Title, false, 0, 100).unwrap();
    assert!(songs.len() >= 4);
    for s in &songs {
        let f = app
            .track_features(s.id)
            .unwrap()
            .unwrap_or_else(|| panic!("no features for {}", s.title));
        assert!(!f.broken, "{}", s.title);
        assert!(f.loudness_lufs.is_some(), "{}: loudness measured", s.title);
        assert!(f.lra.is_some(), "{}: loudness range measured", s.title);
        let e = f.energy.expect("energy");
        assert!((0.0..=1.0).contains(&e));
        assert!(f.original_year.is_some() || s.year.is_none(), "{}", s.title);
    }
    // Tags win over analysis, with full confidence, and the original date is kept apart.
    let rich = songs
        .iter()
        .find(|s| {
            app.track_tags(&[s.id]).unwrap()[0]
                .path
                .ends_with("rich.flac")
        })
        .unwrap();
    let f = app.track_features(rich.id).unwrap().unwrap();
    assert_eq!(f.bpm, Some(128.0));
    assert_eq!(f.bpm_source.as_deref(), Some("tag"));
    assert_eq!(f.bpm_conf, Some(1.0));
    assert_eq!(f.original_year, Some(1999));
    assert_eq!(f.original_date.as_deref(), Some("1999-12-31"));

    // A listen records the offset, device, source and skip.
    app.set_utc_offset(-300);
    let first = songs[0].id;
    app.play_tracks_from(
        &[first],
        0,
        false,
        PlaySource {
            kind: "playlist".into(),
            id: Some("7".into()),
        },
    )
    .unwrap();
    wait("the listen", || {
        app.tracks(&[first]).unwrap()[0].play_count == 1
    });
    let history = app.listens(first).unwrap();
    let last = history.last().unwrap();
    assert_eq!(last.detail.utc_offset_min, Some(-300));
    assert_eq!(last.detail.source.as_deref(), Some("playlist"));
    assert_eq!(last.detail.source_id.as_deref(), Some("7"));
    assert_eq!(last.detail.skipped, Some(false));
    assert!(last.detail.device.as_deref().is_some_and(|d| !d.is_empty()));

    // Another player's history: matched by artist and title, counted once however often imported.
    let title = &songs[1].title;
    let artist = &songs[1].artist;
    let csv = format!(
        "artist,title,timestamp,ms_played\n\
         \"{artist}\",\"{title}\",2023-12-11T08:15:30+01:00,200000\n\
         \"{artist}\",\"{title}\",2024-12-11T08:15:30+01:00,0\n\
         Nobody,Nothing,2024-01-01T00:00:00Z,1000\n"
    );
    // (Some fixtures carry a play count in their tags.)
    let before = app.tracks(&[songs[1].id]).unwrap()[0].play_count;
    let report = app.import_history(&csv).unwrap();
    assert_eq!((report.read, report.matched, report.added), (3, 2, 2));
    assert_eq!(report.unmatched, ["Nobody – Nothing"]);
    let again = app.import_history(&csv).unwrap();
    assert_eq!(again.added, 0);
    let imported = app.listens(songs[1].id).unwrap();
    assert_eq!(imported.len(), 2);
    assert_eq!(imported[0].detail.source.as_deref(), Some("import"));
    assert_eq!(imported[0].detail.utc_offset_min, Some(60));
    assert_eq!(
        app.tracks(&[songs[1].id]).unwrap()[0].play_count,
        before + 1,
        "a play that stopped at once is a skip"
    );
}
