//! Library Repair end to end: break tags, scan, apply the fixes as one batch, revert it.

#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cadenza_api::{ApiEvent, Cadenza, RepairCheck, RepairConfidence, TrackEdit};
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
            start.elapsed() < Duration::from_secs(30),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn scan_apply_and_revert() {
    // SAFETY: set before any library opens in this test binary.
    unsafe { std::env::set_var("CADENZA_NO_DISCOVERY", "1") };
    let tmp = tempfile::tempdir().unwrap();
    let music = tmp.path().join("music");
    copy_dir(
        &fixtures_dir().join("library/Alpha Band"),
        &music.join("Alpha Band"),
    );
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let app = Cadenza::open(
        &tmp.path().join("data"),
        Some(Box::new(Capture::new())),
        move |e| sink.lock().unwrap().push(e),
    )
    .unwrap();
    let count =
        |f: &dyn Fn(&ApiEvent) -> bool| events.lock().unwrap().iter().filter(|e| f(e)).count();
    let scans = || count(&|e| matches!(e, ApiEvent::ScanFinished { .. }));
    let edits = || count(&|e| matches!(e, ApiEvent::EditFinished { .. }));
    app.add_root(&music).unwrap();
    wait("first scan", || scans() >= 1);

    // The untouched fixture album: nothing to change at high confidence.
    let clean = app.repair_scan(None).unwrap();
    assert_eq!(clean.albums, 1);
    let high: Vec<_> = clean
        .findings
        .iter()
        .filter(|f| f.confidence == RepairConfidence::High && !f.changes.is_empty())
        .collect();
    assert!(high.is_empty(), "{high:#?}");

    // Break it: a mis-encoded artist on every song, a track number in the first title.
    let album_id = clean.album_titles.keys().next().copied().unwrap();
    let ids = app
        .album(album_id)
        .unwrap()
        .tracks
        .iter()
        .map(|t| t.id)
        .collect::<Vec<_>>();
    let tags = app.track_tags(&ids).unwrap();
    let first = &tags[0];
    let number = first.fields["tracknumber"][0]
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    let title = first.fields["title"][0].clone();
    let artist = first.fields["artist"][0].clone();
    let broken_artist = format!("{artist} BjÃ¶rk");
    let mut breaks: Vec<TrackEdit> = tags
        .iter()
        .map(|t| TrackEdit {
            track_id: t.track_id,
            fields: [("artist".to_owned(), vec![broken_artist.clone()])].into(),
            pictures: None,
        })
        .collect();
    breaks[0]
        .fields
        .insert("title".into(), vec![format!("{:0>2} - {title}", number)]);
    let before = scans();
    app.edit_tracks(breaks, "Break").unwrap();
    wait("break", || edits() == 1);
    wait("rescan", || scans() > before);

    let report = app.repair_scan(None).unwrap();
    let pick: Vec<usize> = report
        .findings
        .iter()
        .enumerate()
        .filter(|(_, f)| {
            f.confidence == RepairConfidence::High
                && matches!(
                    f.check,
                    RepairCheck::Mojibake | RepairCheck::TitleTrackNumber
                )
        })
        .map(|(i, _)| i)
        .collect();
    assert_eq!(pick.len(), 2, "{:#?}", report.findings);
    for i in &pick {
        let f = &report.findings[*i];
        assert!(!f.reason.is_empty());
        assert!(f.changes.iter().all(|c| !c.before.is_empty()));
    }
    // The report survives a restart of the report store (it's on disk too).
    assert_eq!(app.repair_report().unwrap().made_at, report.made_at);

    let before = scans();
    let batch = app.repair_apply(report.made_at, &pick).unwrap();
    wait("repair", || edits() == 2);
    wait("rescan", || scans() > before);
    let now = app.track_tags(&ids).unwrap();
    assert_eq!(now[0].fields["title"], vec![title.clone()]);
    assert!(
        now.iter()
            .all(|t| t.fields["artist"] == vec![format!("{artist} Björk")])
    );
    let history = app.edit_history(5).unwrap();
    assert!(history[0].description.starts_with("Library Repair:"));
    assert_eq!(app.repair_report().unwrap().applied, vec![batch]);

    // Revert this run: the edit history's undo.
    let before = scans();
    app.undo_edit(batch).unwrap();
    wait("revert", || edits() == 3);
    wait("rescan", || scans() > before);
    let back = app.track_tags(&ids).unwrap();
    assert!(
        back.iter()
            .all(|t| t.fields["artist"] == vec![broken_artist.clone()])
    );

    // A stale report can't be applied.
    assert!(app.repair_apply(report.made_at + 1, &pick).is_err());
}
