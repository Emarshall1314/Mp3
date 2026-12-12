//! Auto mixes end to end (docs/AUTO_MIXES.md): editions made from a real library in the
//! background engine, the owner's actions on them, and editions syncing between two devices with
//! the first-made one kept.

#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::{Duration, Instant};

use cadenza_api::{Cadenza, Exclusion, MixInfo};
use cadenza_engine::Capture;
use cadenza_testkit::fixtures_dir;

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
            start.elapsed() < Duration::from_secs(60),
            "timed out waiting for {what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn no_discovery() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    // SAFETY: set once, before any test opens a library; nothing else sets the environment.
    ONCE.call_once(|| unsafe { std::env::set_var("CADENZA_NO_DISCOVERY", "1") });
}

fn open(base: &Path, name: &str) -> Cadenza {
    no_discovery();
    let music = base.join(name).join("music");
    copy_dir(&fixtures_dir().join("library"), &music);
    let app = Cadenza::open(
        &base.join(name).join("data"),
        Some(Box::new(Capture::new())),
        |_| {},
    )
    .unwrap();
    app.add_root(&music).unwrap();
    wait("the scan", || {
        app.scan_status().last_report.is_some() && !app.scan_status().running
    });
    app.analyse_features_blocking();
    app
}

fn mix<'a>(list: &'a [MixInfo], id: &str) -> &'a MixInfo {
    list.iter().find(|m| m.id == id).unwrap()
}

#[test]
fn editions_are_made_kept_and_acted_on() {
    let tmp = tempfile::tempdir().unwrap();
    let app = open(tmp.path(), "laptop");
    app.make_due_mixes().unwrap();
    let list = app.mixes().unwrap();
    // A new library has no history: The Backlog (everything is unplayed) is made; history mixes
    // say why they're hidden.
    let backlog = mix(&list, "backlog");
    assert_eq!(backlog.editions.len(), 1, "{list:#?}");
    for id in ["on-this-day", "rising", "comfort-rotation"] {
        let m = mix(&list, id);
        assert!(m.editions.is_empty());
        assert!(
            m.hidden.as_deref().is_some_and(|h| h.contains("history")),
            "{id}: {:?}",
            m.hidden
        );
    }
    assert!(
        list.iter().any(|m| m.id == "common-thread-3"),
        "three Common Thread instances"
    );
    // Making again does nothing: the period has its edition.
    assert_eq!(app.make_due_mixes().unwrap(), 0);

    let id = backlog.editions[0].id;
    let detail = app.mix_edition(id).unwrap();
    assert!(detail.tracks.len() >= 12);
    assert!(
        detail
            .tracks
            .iter()
            .all(|t| t.reason.contains("never played") && t.track.is_some())
    );

    // Remove one track from this edition; say "never in this mix" for another.
    let removed = detail.tracks[0].pos;
    app.remove_from_edition(id, removed).unwrap();
    assert_eq!(
        app.mix_edition(id).unwrap().tracks.len(),
        detail.tracks.len() - 1
    );
    let never = detail.tracks[1].track.as_ref().unwrap().id;
    app.never_in_mix("backlog", never, true).unwrap();
    // Pin it, then refresh: the pinned edition stays alongside the new one, which leaves the
    // "never" song out.
    app.pin_edition(id, true).unwrap();
    let fresh = app.make_mix("backlog", None).unwrap();
    let list = app.mixes().unwrap();
    let backlog = mix(&list, "backlog");
    assert!(backlog.editions.iter().any(|e| e.id == id && e.pinned) || fresh == id);
    let fresh_tracks = app.mix_edition(fresh).unwrap().tracks;
    assert!(
        fresh_tracks
            .iter()
            .all(|t| t.track.as_ref().map(|r| r.id) != Some(never))
    );

    // Save a copy as a normal playlist.
    let playlist = app.save_edition_copy(fresh, "Backlog copy").unwrap();
    assert_eq!(playlist.track_count as usize, fresh_tracks.len());

    // Exclusions: an artist kept out of mixes is gone from the next edition.
    let artist = fresh_tracks[0].track.as_ref().unwrap().artist.clone();
    app.set_exclusion(
        Exclusion {
            kind: "artist".into(),
            value: artist.clone(),
            scope: "mixes".into(),
            label: String::new(),
        },
        true,
    )
    .unwrap();
    assert_eq!(app.exclusions().unwrap().len(), 1);
    let excluded = app.make_mix("backlog", None).unwrap();
    assert!(
        app.mix_edition(excluded).unwrap().tracks.iter().all(|t| t
            .track
            .as_ref()
            .map(|r| r.artist.as_str())
            != Some(artist.as_str()))
    );

    // Playing an edition records the mix as the listens' source.
    app.play_edition(excluded, 0, false).unwrap();
    let first = app.mix_edition(excluded).unwrap().tracks[0]
        .track
        .as_ref()
        .unwrap()
        .id;
    wait("the listen", || !app.listens(first).unwrap().is_empty());
    assert_eq!(
        app.listens(first).unwrap()[0].detail.source.as_deref(),
        Some("mix")
    );
}

#[test]
fn editions_sync_and_the_first_made_wins() {
    let tmp = tempfile::tempdir().unwrap();
    let a = open(tmp.path(), "laptop");
    let b = open(tmp.path(), "desktop");
    // Both make this week's Backlog offline; A first.
    a.make_due_mixes().unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    b.make_due_mixes().unwrap();
    let first = mix(&a.mixes().unwrap(), "backlog").editions[0].created_at;
    let later = mix(&b.mixes().unwrap(), "backlog").editions[0].created_at;
    assert!(first < later);
    // Pair and sync both ways.
    let code = a.sync_start().unwrap().pairing_code.unwrap();
    b.sync_join(&format!("127.0.0.1:{}", a.sync_status().port), &code)
        .unwrap();
    for _ in 0..2 {
        assert_eq!(b.sync_blocking().error, None);
        assert_eq!(a.sync_blocking().error, None);
    }
    let on_a = mix(&a.mixes().unwrap(), "backlog").editions[0].clone();
    let on_b = mix(&b.mixes().unwrap(), "backlog").editions[0].clone();
    assert_eq!(on_a.created_at, first);
    assert_eq!(on_b.created_at, first, "B now has A's edition, made first");
    assert_eq!(on_a.period, on_b.period);
    // A pin on A reaches B.
    a.pin_edition(on_a.id, true).unwrap();
    a.sync_blocking();
    b.sync_blocking();
    assert!(
        mix(&b.mixes().unwrap(), "backlog")
            .editions
            .iter()
            .any(|e| e.pinned)
    );
}
