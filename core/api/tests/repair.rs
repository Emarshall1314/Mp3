//! Library Repair end to end: break tags, scan, apply the fixes as one batch, revert it.

#![allow(clippy::unwrap_used)]

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use cadenza_ai::secrets::MemoryStore;
use cadenza_ai::{
    Ai, AiSettings, FeatureAi, Mode, ProviderKind, ProviderSettings, Replay, SecretStore,
};
use cadenza_api::{
    ApiEvent, Cadenza, RepairCheck, RepairConfidence, RepairOutcomeState, RepairSource, TrackEdit,
};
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

/// Leaves every fix for the test to apply (sure fixes are otherwise written at once).
fn manual(app: &Cadenza) {
    let mut settings = app.repair_settings();
    settings.apply_sure = false;
    app.set_repair_settings(settings).unwrap();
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
    manual(&app);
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

    // Something else puts the old artist back on the last song before Repair checks.
    let last = *ids.last().unwrap();
    app.edit_tracks(
        vec![TrackEdit {
            track_id: last,
            fields: [("artist".to_owned(), vec![broken_artist.clone()])].into(),
            pictures: None,
        }],
        "Put back",
    )
    .unwrap();
    wait("put back", || edits() == 3);

    // Each applied finding is checked against the files. The number strip took; the encoding
    // fix took on all songs but the last, and says what that file holds instead.
    let checked = app.repair_verify(report.made_at).unwrap();
    for i in &pick {
        let o = &checked.outcomes[i];
        assert_eq!(o.batch, batch);
        if report.findings[*i].check == RepairCheck::TitleTrackNumber {
            assert_eq!(o.state, RepairOutcomeState::Applied, "{o:?}");
            assert_eq!(o.done, o.total);
        } else {
            assert_eq!(o.state, RepairOutcomeState::Partly, "{o:?}");
            assert_eq!(o.done, o.total - 1);
            let note = o.note.as_deref().unwrap();
            assert!(note.contains("artist") && note.contains("BjÃ¶rk"), "{note}");
        }
    }
    // A fully applied finding isn't written twice (a partly applied one may be tried again).
    let done: Vec<usize> = pick
        .iter()
        .copied()
        .filter(|i| checked.outcomes[i].state == RepairOutcomeState::Applied)
        .collect();
    assert!(app.repair_apply(report.made_at, &done).is_err());

    // Undo through Repair: the batch is undone and its findings can be applied again.
    let before = scans();
    app.repair_undo(report.made_at).unwrap();
    assert!(app.repair_report().unwrap().outcomes.is_empty());
    assert!(app.repair_report().unwrap().applied.is_empty());
    wait("revert", || edits() == 4);
    wait("rescan", || scans() > before);
    let back = app.track_tags(&ids).unwrap();
    assert!(
        back.iter()
            .all(|t| t.fields["artist"] == vec![broken_artist.clone()])
    );

    // A stale report can't be applied.
    assert!(app.repair_apply(report.made_at + 1, &pick).is_err());
}

/// MusicBrainz stand-in: a search finding one release, and that release with the fixture
/// album's own songs and lengths, a label and a date the files don't have.
struct FakeMb {
    /// (release id, release JSON); the search finds them all.
    releases: Vec<(String, String)>,
    asked: Mutex<Vec<String>>,
}

/// MusicBrainz plus a Cover Art Archive holding one front cover for every release.
struct FakeMbArt {
    mb: FakeMb,
    cover: Vec<u8>,
}

impl cadenza_api::RepairFetch for FakeMbArt {
    fn get(&self, url: &str) -> Result<(u16, String), String> {
        if url.starts_with("https://coverartarchive.org/release/") {
            return Ok((
                200,
                r#"{"images":[{"front":true,"image":"http://ia.example/front.jpg",
                    "thumbnails":{"1200":"http://ia.example/front-1200.png"}}]}"#
                    .to_owned(),
            ));
        }
        self.mb.get(url)
    }

    fn get_bytes(&self, url: &str) -> Result<(u16, Vec<u8>), String> {
        assert_eq!(url, "https://ia.example/front-1200.png");
        Ok((200, self.cover.clone()))
    }
}

/// A test picture: a diagonal gradient, or the same turned around.
fn picture(size: u32, turned: bool) -> Vec<u8> {
    let img = image::RgbImage::from_fn(size, size, |x, y| {
        let v = ((x * 200 / size) + (y * 55 / size)) as u8;
        let v = if turned { 255 - v } else { v };
        image::Rgb([v, v / 2, 255 - v])
    });
    let mut out = std::io::Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).unwrap();
    out.into_inner()
}

impl cadenza_api::RepairFetch for FakeMb {
    fn get(&self, url: &str) -> Result<(u16, String), String> {
        self.asked.lock().unwrap().push(url.to_owned());
        if url.contains("/release?query=") {
            let found: Vec<String> = self
                .releases
                .iter()
                .map(|(id, _)| format!(r#"{{"id":"{id}","score":100,"title":"x"}}"#))
                .collect();
            return Ok((200, format!(r#"{{"releases":[{}]}}"#, found.join(","))));
        }
        for (id, body) in &self.releases {
            if url.contains(&format!("/release/{id}")) {
                return Ok((200, body.clone()));
            }
        }
        Ok((404, String::new()))
    }
}

/// A release matching the album's tracks exactly.
fn release_for(detail: &cadenza_api::AlbumDetail, id: &str, country: &str) -> String {
    let tracks: Vec<String> = detail
        .tracks
        .iter()
        .enumerate()
        .map(|(i, t)| {
            format!(
                r#"{{"id":"t{i}","position":{},"title":{},"length":{},"recording":{{"id":"r{i}"}}}}"#,
                i + 1,
                serde_json::to_string(&t.title).unwrap(),
                t.duration_ms
            )
        })
        .collect();
    format!(
        r#"{{"id":"{id}","title":{},"date":"2001-04-01","country":"{country}",
            "artist-credit":[{{"name":{},"joinphrase":""}}],
            "label-info":[{{"catalog-number":"FIX-9","label":{{"name":"Fixture Records"}}}}],
            "media":[{{"position":1,"tracks":[{}]}}]}}"#,
        serde_json::to_string(&detail.album.title).unwrap(),
        serde_json::to_string(&detail.album.albumartist).unwrap(),
        tracks.join(",")
    )
}

#[test]
fn identify_online_then_apply() {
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
    manual(&app);
    let count =
        |f: &dyn Fn(&ApiEvent) -> bool| events.lock().unwrap().iter().filter(|e| f(e)).count();
    app.add_root(&music).unwrap();
    wait("first scan", || {
        count(&|e| matches!(e, ApiEvent::ScanFinished { .. })) >= 1
    });

    let report = app.repair_scan(None).unwrap();
    assert!(
        app.repair_identify(report.made_at).is_err(),
        "off until turned on"
    );
    let mut settings = app.repair_settings();
    settings.online = true;
    app.set_repair_settings(settings).unwrap();

    let album_id = *report.album_titles.keys().next().unwrap();
    let detail = app.album(album_id).unwrap();
    let mb = Arc::new(FakeMb {
        releases: vec![(
            "55555555-5555-4555-8555-555555555555".into(),
            release_for(&detail, "55555555-5555-4555-8555-555555555555", "GB"),
        )],
        asked: Mutex::new(Vec::new()),
    });
    app.replace_repair_fetch(mb.clone());

    let report = app.repair_identify(report.made_at).unwrap();
    assert_eq!(report.identified, vec![album_id]);
    let (i, found) = report
        .findings
        .iter()
        .enumerate()
        .find(|(_, f)| f.check == RepairCheck::Identified)
        .unwrap();
    assert_eq!(found.confidence, RepairConfidence::High, "{found:#?}");
    assert!(
        found
            .changes
            .iter()
            .any(|c| c.field == "label" && c.after == vec!["Fixture Records".to_owned()])
    );
    let status = app.repair_status();
    assert_eq!((status.done, status.matched, status.running), (1, 1, false));
    assert!(count(&|e| matches!(e, ApiEvent::RepairProgress { .. })) >= 2);

    // A second run resumes: nothing left to look up.
    let asked = mb.asked.lock().unwrap().len();
    app.repair_identify(report.made_at).unwrap();
    assert_eq!(mb.asked.lock().unwrap().len(), asked);

    let edits = || count(&|e| matches!(e, ApiEvent::EditFinished { .. }));
    app.repair_apply(report.made_at, &[i]).unwrap();
    wait("apply", || edits() == 1);
    let failed: Vec<_> = events
        .lock()
        .unwrap()
        .iter()
        .filter_map(|e| match e {
            ApiEvent::EditFinished { report } => Some(report.failed.clone()),
            _ => None,
        })
        .flatten()
        .collect();
    assert!(
        failed.is_empty(),
        "every proposed field is writable: {failed:?}"
    );
    let ids: Vec<i64> = detail.tracks.iter().map(|t| t.id).collect();
    wait("label written", || {
        app.track_tags(&ids)
            .unwrap()
            .iter()
            .all(|t| t.fields.get("label") == Some(&vec!["Fixture Records".to_owned()]))
    });
    // Read back, every field of the match is in every file.
    let checked = app.repair_verify(report.made_at).unwrap();
    let o = &checked.outcomes[&i];
    assert_eq!(o.state, RepairOutcomeState::Applied, "{o:?}");
}

#[test]
fn close_releases_go_to_the_repair_ai() {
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
    manual(&app);
    app.add_root(&music).unwrap();
    wait("first scan", || {
        events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, ApiEvent::ScanFinished { .. }))
    });
    let report = app.repair_scan(None).unwrap();
    let mut settings = app.repair_settings();
    settings.online = true;
    app.set_repair_settings(settings).unwrap();
    let album_id = *report.album_titles.keys().next().unwrap();
    let detail = app.album(album_id).unwrap();
    let (gb, us) = (
        "55555555-5555-4555-8555-555555555555",
        "66666666-6666-4666-8666-666666666666",
    );
    let mb = Arc::new(FakeMb {
        releases: vec![
            (gb.into(), release_for(&detail, gb, "GB")),
            (us.into(), release_for(&detail, us, "US")),
        ],
        asked: Mutex::new(Vec::new()),
    });
    app.replace_repair_fetch(mb);

    // Without an AI the pressings stay a flag for the owner.
    let flagged = app.repair_identify(report.made_at).unwrap();
    let f = flagged
        .findings
        .iter()
        .find(|f| f.check == RepairCheck::Identified)
        .unwrap();
    assert_eq!(f.confidence, RepairConfidence::Low);
    assert!(f.changes.is_empty());

    // With one, it picks a candidate and the values come from that release.
    let replay = Replay::new();
    replay.push(
        200,
        std::fs::read_to_string("../repair/tests/fixtures/synthetic-anthropic-release-choice.json")
            .unwrap(),
    );
    let secrets = MemoryStore::default();
    secrets.set("anthropic", "k").unwrap();
    app.set_ai_settings(AiSettings {
        repair: FeatureAi {
            mode: Mode::Cloud,
            cloud: Some(ProviderSettings {
                kind: ProviderKind::Anthropic,
                model: "claude-opus-5-5".into(),
                base_url: None,
            }),
            local: None,
        },
        ..AiSettings::default()
    })
    .unwrap();
    app.replace_ai(Ai::new(
        &tmp.path().join("ai"),
        AiSettings::default(),
        Box::new(secrets),
        Box::new(replay.clone()),
    ));
    let report = app.repair_scan(None).unwrap();
    let report = app.repair_identify(report.made_at).unwrap();
    let f = report
        .findings
        .iter()
        .find(|f| f.check == RepairCheck::Identified)
        .unwrap();
    assert_eq!(f.confidence, RepairConfidence::High, "{f:#?}");
    assert!(f.reason.starts_with("AI chose"), "{}", f.reason);
    assert!(
        f.changes
            .iter()
            .any(|c| c.field == "musicbrainz_albumid" && c.after == vec![us.to_owned()]),
        "{f:#?}"
    );
    assert_eq!(app.repair_status().ai_chose, 1);
    let sent = replay.sent();
    assert_eq!(sent.len(), 1);
    assert!(sent[0].body.to_string().contains("Fixture Records"));
}

#[test]
fn tidy_text_with_the_repair_ai() {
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
    manual(&app);
    let count =
        |f: &dyn Fn(&ApiEvent) -> bool| events.lock().unwrap().iter().filter(|e| f(e)).count();
    app.add_root(&music).unwrap();
    wait("first scan", || {
        count(&|e| matches!(e, ApiEvent::ScanFinished { .. })) >= 1
    });
    let clean = app.repair_scan(None).unwrap();
    assert!(app.repair_tidy(clean.made_at).is_err(), "needs an AI");

    // An untidy first title: lower case with a doubled space.
    let album_id = *clean.album_titles.keys().next().unwrap();
    let first = app.album(album_id).unwrap().tracks[0].id;
    let scans = count(&|e| matches!(e, ApiEvent::ScanFinished { .. }));
    app.edit_tracks(
        vec![TrackEdit {
            track_id: first,
            fields: [("title".to_owned(), vec!["the  first song here".to_owned()])].into(),
            pictures: None,
        }],
        "Break",
    )
    .unwrap();
    wait("rescan", || {
        count(&|e| matches!(e, ApiEvent::ScanFinished { .. })) > scans
    });

    let report = app.repair_scan(None).unwrap();
    let spaces = report
        .findings
        .iter()
        .find(|f| f.check == RepairCheck::TextCleanup)
        .unwrap();
    assert_eq!(spaces.confidence, RepairConfidence::High);
    assert_eq!(
        spaces.changes[0].after,
        vec!["the first song here".to_owned()]
    );

    let replay = Replay::new();
    replay.push(
        200,
        serde_json::json!({
            "id": "msg_synthetic", "type": "message", "role": "assistant",
            "model": "claude-opus-5-5",
            "content": [{ "type": "tool_use", "id": "toolu_synthetic", "name": "tidy_text",
                "input": { "edits": [{ "i": 0, "value": "The First Song Here" }] } }],
            "stop_reason": "tool_use",
            "usage": { "input_tokens": 500, "output_tokens": 40 }
        })
        .to_string(),
    );
    let secrets = MemoryStore::default();
    secrets.set("anthropic", "k").unwrap();
    app.set_ai_settings(AiSettings {
        repair: FeatureAi {
            mode: Mode::Cloud,
            cloud: Some(ProviderSettings {
                kind: ProviderKind::Anthropic,
                model: "claude-opus-5-5".into(),
                base_url: None,
            }),
            local: None,
        },
        ..AiSettings::default()
    })
    .unwrap();
    app.replace_ai(Ai::new(
        &tmp.path().join("ai"),
        AiSettings::default(),
        Box::new(secrets),
        Box::new(replay.clone()),
    ));
    let report = app.repair_tidy(report.made_at).unwrap();
    let tidy = report
        .findings
        .iter()
        .find(|f| f.check == RepairCheck::TextCleanup && f.confidence == RepairConfidence::Medium)
        .unwrap();
    assert_eq!(tidy.changes.len(), 1);
    assert_eq!(tidy.changes[0].track_id, first);
    assert_eq!(
        tidy.changes[0].after,
        vec!["The First Song Here".to_owned()]
    );
    assert_eq!(report.tidied, vec![album_id]);
    // Done albums aren't asked again.
    app.repair_tidy(report.made_at).unwrap();
    assert_eq!(replay.sent().len(), 1);
}

#[test]
fn genres_from_the_repair_ai() {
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
    manual(&app);
    app.add_root(&music).unwrap();
    wait("first scan", || {
        events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, ApiEvent::ScanFinished { .. }))
    });
    let report = app.repair_scan(None).unwrap();
    assert!(app.repair_genres(report.made_at).is_err(), "needs an AI");
    let album_id = *report.album_titles.keys().next().unwrap();

    let replay = Replay::new();
    replay.push(
        200,
        serde_json::json!({
            "id": "msg_synthetic", "type": "message", "role": "assistant",
            "model": "claude-opus-5-5",
            "content": [{ "type": "tool_use", "id": "toolu_synthetic", "name": "album_genres",
                "input": { "albums": [{ "i": 0, "genre": "Metal" }] } }],
            "stop_reason": "tool_use",
            "usage": { "input_tokens": 300, "output_tokens": 20 }
        })
        .to_string(),
    );
    let secrets = MemoryStore::default();
    secrets.set("anthropic", "k").unwrap();
    app.set_ai_settings(AiSettings {
        repair: FeatureAi {
            mode: Mode::Cloud,
            cloud: Some(ProviderSettings {
                kind: ProviderKind::Anthropic,
                model: "claude-opus-5-5".into(),
                base_url: None,
            }),
            local: None,
        },
        ..AiSettings::default()
    })
    .unwrap();
    app.replace_ai(Ai::new(
        &tmp.path().join("ai"),
        AiSettings::default(),
        Box::new(secrets),
        Box::new(replay.clone()),
    ));
    let report = app.repair_genres(report.made_at).unwrap();
    let f = report
        .findings
        .iter()
        .find(|f| f.check == RepairCheck::Genre)
        .unwrap();
    assert_eq!(f.confidence, RepairConfidence::Medium);
    assert_eq!(f.album_id, album_id);
    assert_eq!(f.changes.len(), 3);
    assert!(
        f.changes
            .iter()
            .all(|c| c.after == vec!["Metal".to_owned()])
    );
    assert!(matches!(&f.source, RepairSource::AiGenre { .. }), "{f:?}");
    assert_eq!(report.genres_checked, vec![album_id]);
    // Only titles, artists and genres are sent.
    let sent = replay.sent();
    assert_eq!(sent.len(), 1);
    let body = sent[0].body.to_string();
    assert!(body.contains("Greatest Hits") && body.contains("Alpha Band"));
    assert!(!body.contains("First Hit") && !body.contains(".flac"));
    // Albums already asked about aren't asked again.
    app.repair_genres(report.made_at).unwrap();
    assert_eq!(replay.sent().len(), 1);
}

#[test]
fn covers_from_the_cover_art_archive() {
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
    manual(&app);
    let count =
        |f: &dyn Fn(&ApiEvent) -> bool| events.lock().unwrap().iter().filter(|e| f(e)).count();
    let scans = || count(&|e| matches!(e, ApiEvent::ScanFinished { .. }));
    let edits = || count(&|e| matches!(e, ApiEvent::EditFinished { .. }));
    app.add_root(&music).unwrap();
    wait("first scan", || scans() >= 1);
    let mut settings = app.repair_settings();
    settings.online = true;
    app.set_repair_settings(settings).unwrap();
    let report = app.repair_scan(None).unwrap();
    let album_id = *report.album_titles.keys().next().unwrap();
    let detail = app.album(album_id).unwrap();
    let ids: Vec<i64> = detail.tracks.iter().map(|t| t.id).collect();
    let id = "55555555-5555-4555-8555-555555555555";
    app.replace_repair_fetch(Arc::new(FakeMbArt {
        mb: FakeMb {
            releases: vec![(id.into(), release_for(&detail, id, "GB"))],
            asked: Mutex::new(Vec::new()),
        },
        cover: picture(1200, false),
    }));

    // Sets the front cover on every song (`None`: no pictures), then looks the album up.
    let with_cover = |cover: Option<Vec<u8>>| {
        let pictures = match cover {
            None => cadenza_api::PictureEdit::RemoveAll,
            Some(bytes) => {
                let file = tmp.path().join("cover.png");
                std::fs::write(&file, bytes).unwrap();
                cadenza_api::PictureEdit::SetFront {
                    hash: app.import_artwork(&file).unwrap().hash,
                }
            }
        };
        let (before, done) = (scans(), edits());
        app.edit_tracks(
            ids.iter()
                .map(|&track_id| TrackEdit {
                    track_id,
                    fields: Default::default(),
                    pictures: Some(pictures.clone()),
                })
                .collect(),
            "Cover",
        )
        .unwrap();
        wait("cover edit", || edits() > done);
        wait("rescan", || scans() > before);
        let report = app.repair_scan(None).unwrap();
        let report = app.repair_identify(report.made_at).unwrap();
        let art: Vec<(usize, RepairCheck, RepairConfidence, usize)> = report
            .findings
            .iter()
            .enumerate()
            .filter(|(_, f)| matches!(f.source, cadenza_api::RepairSource::CoverArtArchive { .. }))
            .map(|(i, f)| (i, f.check, f.confidence, f.changes.len()))
            .collect();
        (report, art)
    };

    // No artwork: the archive's cover is proposed as likely.
    let (_, art) = with_cover(None);
    assert_eq!(art.len(), 1, "{art:?}");
    assert_eq!(
        (art[0].1, art[0].2, art[0].3),
        (
            RepairCheck::MissingArtwork,
            RepairConfidence::Medium,
            ids.len()
        )
    );

    // A different picture: flagged, nothing changes.
    let (_, art) = with_cover(Some(picture(800, true)));
    assert_eq!(art.len(), 1, "{art:?}");
    assert_eq!(
        (art[0].1, art[0].2, art[0].3),
        (RepairCheck::DifferentArtwork, RepairConfidence::Low, 0)
    );

    // The same picture, too small: replaced at high confidence, and applying it writes it.
    let (report, art) = with_cover(Some(picture(200, false)));
    assert_eq!(art.len(), 1, "{art:?}");
    assert_eq!(
        (art[0].1, art[0].2),
        (RepairCheck::SmallArtwork, RepairConfidence::High)
    );
    let done = edits();
    app.repair_apply(report.made_at, &[art[0].0]).unwrap();
    wait("apply", || edits() > done);
    wait("cover written", || {
        app.track_tags(&ids)
            .unwrap()
            .iter()
            .all(|t| t.pictures.iter().any(|p| p.width == 1200))
    });
}

#[test]
fn new_albums_land_in_the_inbox() {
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
    manual(&app);
    let count =
        |f: &dyn Fn(&ApiEvent) -> bool| events.lock().unwrap().iter().filter(|e| f(e)).count();
    let scans = || count(&|e| matches!(e, ApiEvent::ScanFinished { .. }));
    let edits = || count(&|e| matches!(e, ApiEvent::EditFinished { .. }));
    app.add_root(&music).unwrap();
    wait("first scan", || scans() >= 1);
    let old: Vec<i64> = app
        .repair_scan(None)
        .unwrap()
        .album_titles
        .into_keys()
        .collect();

    // Off: nothing is checked.
    assert!(app.repair_inbox().unwrap().albums.is_empty());
    let mut settings = app.repair_settings();
    settings.check_imports = true;
    app.set_repair_settings(settings).unwrap();
    // Turning it on doesn't put the existing library in the inbox.
    std::thread::sleep(Duration::from_millis(1100));
    assert!(app.repair_inbox().unwrap().albums.is_empty());

    // A new album arrives, with a broken artist.
    std::thread::sleep(Duration::from_millis(1100));
    copy_dir(&fixtures_dir().join("library/Gamma"), &music.join("Gamma"));
    let before = scans();
    app.rescan();
    wait("rescan", || scans() > before);
    let report = app.repair_scan(None).unwrap();
    let new: Vec<i64> = report
        .album_titles
        .keys()
        .copied()
        .filter(|id| !old.contains(id))
        .collect();
    assert!(!new.is_empty());
    let ids: Vec<i64> = new
        .iter()
        .flat_map(|&a| app.album(a).unwrap().tracks)
        .map(|t| t.id)
        .collect();
    let (before, done) = (scans(), edits());
    app.edit_tracks(
        ids.iter()
            .map(|&track_id| TrackEdit {
                track_id,
                fields: [("artist".to_owned(), vec!["BjÃ¶rk".to_owned()])].into(),
                pictures: None,
            })
            .collect(),
        "Break",
    )
    .unwrap();
    wait("break", || edits() > done);
    wait("rescan", || scans() > before);

    let inbox = app.repair_inbox().unwrap();
    let in_box: Vec<i64> = inbox.albums.iter().map(|a| a.id).collect();
    assert!(!in_box.is_empty(), "{inbox:?}");
    assert!(in_box.iter().all(|id| new.contains(id)), "{inbox:?}");
    assert!(inbox.albums.iter().all(|a| a.fixes > 0));
    // Asking again doesn't add them twice.
    assert_eq!(app.repair_inbox().unwrap().albums.len(), in_box.len());

    let report = app.repair_review_inbox().unwrap();
    assert_eq!(report.albums, in_box.len());
    assert!(
        report
            .findings
            .iter()
            .any(|f| f.check == RepairCheck::Mojibake)
    );
    assert!(app.repair_inbox().unwrap().albums.is_empty());
    assert!(app.repair_review_inbox().is_err());
}

/// MusicBrainz that finds nothing by search, and AcoustID that knows the release.
struct SoundOnly {
    mb: FakeMb,
    asked: Mutex<Vec<String>>,
}

impl cadenza_api::RepairFetch for SoundOnly {
    fn get(&self, url: &str) -> Result<(u16, String), String> {
        self.asked.lock().unwrap().push(url.to_owned());
        if url.starts_with("https://api.acoustid.org/v2/lookup?") {
            return Ok((
                200,
                r#"{"status":"ok","results":[{"id":"aaaaaaaa-0000-4000-8000-000000000001","score":0.95,
                    "recordings":[{"id":"r0","releases":[{"id":"55555555-5555-4555-8555-555555555555"}]}]}]}"#
                    .to_owned(),
            ));
        }
        if url.contains("/release?query=") {
            return Ok((200, r#"{"releases":[]}"#.to_owned()));
        }
        self.mb.get(url)
    }
}

/// A generated song: 15 s of 16-bit mono WAV, a melody of sine tones unique to `seed`.
fn song_wav(path: &std::path::Path, seed: u32) {
    let rate = 22_050u32;
    let n = rate * 15;
    let mut data = Vec::with_capacity(n as usize * 2);
    for i in 0..n {
        let t = f64::from(i) / f64::from(rate);
        let note = (t * 2.0) as u32; // a new note every half second
        let f = 220.0 * 2f64.powf(f64::from((note * (seed + 3) + seed * 5) % 24) / 12.0);
        let env = 1.0 - (t * 2.0).fract() * 0.6;
        let v = (t * f * std::f64::consts::TAU).sin() * 0.4 * env
            + (t * f * 1.5 * std::f64::consts::TAU).sin() * 0.2 * env;
        data.extend_from_slice(&((v * 32767.0) as i16).to_le_bytes());
    }
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
    wav.extend_from_slice(&data);
    std::fs::write(path, wav).unwrap();
}

#[test]
fn fingerprints_identify_through_acoustid() {
    // SAFETY: set before any library opens in this test binary.
    unsafe { std::env::set_var("CADENZA_NO_DISCOVERY", "1") };
    let tmp = tempfile::tempdir().unwrap();
    // Three untagged songs in a folder: nothing to search MusicBrainz with.
    let music = tmp.path().join("music");
    std::fs::create_dir_all(music.join("Unknown")).unwrap();
    for i in 1..=3 {
        song_wav(&music.join(format!("Unknown/track{i}.wav")), i);
    }
    let events = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&events);
    let app = Cadenza::open(
        &tmp.path().join("data"),
        Some(Box::new(Capture::new())),
        move |e| sink.lock().unwrap().push(e),
    )
    .unwrap();
    manual(&app);
    app.add_root(&music).unwrap();
    wait("first scan", || {
        events
            .lock()
            .unwrap()
            .iter()
            .any(|e| matches!(e, ApiEvent::ScanFinished { .. }))
    });
    let report = app.repair_scan(None).unwrap();
    assert_eq!(report.albums, 1, "{report:#?}");
    let album_id = *report.album_titles.keys().next().unwrap();
    let detail = app.album(album_id).unwrap();
    assert_eq!(detail.tracks.len(), 3);
    let id = "55555555-5555-4555-8555-555555555555";
    let fetch = Arc::new(SoundOnly {
        mb: FakeMb {
            releases: vec![(id.into(), release_for(&detail, id, "GB"))],
            asked: Mutex::new(Vec::new()),
        },
        asked: Mutex::new(Vec::new()),
    });
    app.replace_repair_fetch(fetch.clone());
    app.replace_ai(Ai::new(
        &tmp.path().join("ai"),
        AiSettings::default(),
        Box::new(MemoryStore::default()),
        Box::new(Replay::new()),
    ));
    let mut settings = app.repair_settings();
    settings.online = true;
    settings.fingerprints = true;
    app.set_repair_settings(settings).unwrap();

    // No key: no fingerprints are sent, and the empty search finds nothing.
    assert!(!app.has_acoustid_key());
    let r = app.repair_identify(report.made_at).unwrap();
    assert!(
        !r.findings
            .iter()
            .any(|f| f.check == RepairCheck::Identified)
    );
    assert!(
        !fetch
            .asked
            .lock()
            .unwrap()
            .iter()
            .any(|u| u.contains("acoustid"))
    );

    app.set_acoustid_key(Some("test-client")).unwrap();
    assert!(app.has_acoustid_key());
    let report = app.repair_scan(None).unwrap();
    let r = app.repair_identify(report.made_at).unwrap();
    let found = r
        .findings
        .iter()
        .find(|f| f.check == RepairCheck::Identified)
        .unwrap_or_else(|| {
            panic!(
                "{:?} {:?}",
                app.repair_status(),
                fetch.asked.lock().unwrap()
            )
        });
    assert_eq!(found.confidence, RepairConfidence::High, "{found:#?}");
    let asked = fetch.asked.lock().unwrap().clone();
    let lookups: Vec<&String> = asked.iter().filter(|u| u.contains("acoustid")).collect();
    assert!(!lookups.is_empty() && lookups.len() <= 3, "{lookups:?}");
    for u in &lookups {
        // Only the key, the duration and the fingerprint: no names.
        assert!(
            u.contains("client=test-client")
                && u.contains("duration=")
                && u.contains("fingerprint=AQ")
        );
        assert!(!u.contains("track1") && !u.contains("Unknown"), "{u}");
    }
    // The same song gives the same fingerprint.
    let first = lookups[0].clone();
    let report = app.repair_scan(None).unwrap();
    app.repair_identify(report.made_at).unwrap();
    assert!(
        fetch
            .asked
            .lock()
            .unwrap()
            .iter()
            .filter(|u| **u == first)
            .count()
            >= 2
    );
}

/// Approve and Disapprove, one fix at a time: a turned-down fix is never written (and can be
/// taken back); one approved while another is still being written waits its turn.
#[test]
fn approve_and_disapprove_one_by_one() {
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
    manual(&app);
    let count =
        |f: &dyn Fn(&ApiEvent) -> bool| events.lock().unwrap().iter().filter(|e| f(e)).count();
    let scans = || count(&|e| matches!(e, ApiEvent::ScanFinished { .. }));
    let edits = || count(&|e| matches!(e, ApiEvent::EditFinished { .. }));
    app.add_root(&music).unwrap();
    wait("first scan", || scans() >= 1);

    // Break three things: a mis-encoded artist, a number in a title, a mis-encoded album.
    let album_id = app
        .repair_scan(None)
        .unwrap()
        .album_titles
        .keys()
        .next()
        .copied()
        .unwrap();
    let ids: Vec<i64> = app
        .album(album_id)
        .unwrap()
        .tracks
        .iter()
        .map(|t| t.id)
        .collect();
    let tags = app.track_tags(&ids).unwrap();
    let first = &tags[0];
    let number = first.fields["tracknumber"][0]
        .split('/')
        .next()
        .unwrap()
        .to_owned();
    let title = first.fields["title"][0].clone();
    let artist = first.fields["artist"][0].clone();
    let album = first.fields["album"][0].clone();
    let mut breaks: Vec<TrackEdit> = tags
        .iter()
        .map(|t| TrackEdit {
            track_id: t.track_id,
            fields: [
                ("artist".to_owned(), vec![format!("{artist} BjÃ¶rk")]),
                ("album".to_owned(), vec![format!("{album} CafÃ©")]),
            ]
            .into(),
            pictures: None,
        })
        .collect();
    breaks[0]
        .fields
        .insert("title".into(), vec![format!("{number:0>2} - {title}")]);
    let before = scans();
    app.edit_tracks(breaks, "Break").unwrap();
    wait("break", || edits() == 1);
    wait("rescan", || scans() > before);

    let report = app.repair_scan(None).unwrap();
    let fixes: Vec<usize> = report
        .findings
        .iter()
        .enumerate()
        .filter(|(_, f)| !f.changes.is_empty())
        .map(|(i, _)| i)
        .collect();
    assert_eq!(fixes.len(), 2, "{:#?}", report.findings);
    let (yes, later) = (fixes[0], fixes[1]);

    // Disapprove: set aside and nothing written; Undo puts it back to review.
    let r = app.repair_decide(report.made_at, later, false).unwrap();
    assert_eq!(r.outcomes[&later].state, RepairOutcomeState::Dismissed);
    let r = app.repair_verify(report.made_at).unwrap();
    assert_eq!(r.outcomes[&later].state, RepairOutcomeState::Dismissed);
    assert_eq!(edits(), 1);
    let c = &report.findings[later].changes[0];
    let t = app.track_tags(&[c.track_id]).unwrap().remove(0);
    assert_eq!(
        t.fields.get(&c.field).cloned().unwrap_or_default(),
        c.before
    );
    let r = app.repair_undecide(report.made_at, later).unwrap();
    assert!(!r.outcomes.contains_key(&later));

    // Approve: written straight away. Approving another at once waits for that write.
    let r = app.repair_decide(report.made_at, yes, true).unwrap();
    assert_eq!(r.outcomes[&yes].state, RepairOutcomeState::Writing);
    let r = app.repair_decide(report.made_at, later, true).unwrap();
    let waiting = r.outcomes[&later].state;
    assert!(
        matches!(
            waiting,
            RepairOutcomeState::Approved | RepairOutcomeState::Writing
        ),
        "{waiting:?}"
    );
    wait("first write", || edits() >= 2);
    // The check after a write sends whatever was approved meanwhile.
    let r = app.repair_verify(report.made_at).unwrap();
    assert_eq!(
        r.outcomes[&yes].state,
        RepairOutcomeState::Applied,
        "{:?}",
        r.outcomes[&yes]
    );
    wait("all written", || edits() >= 3 && !app.edit_status().running);
    let r = app.repair_verify(report.made_at).unwrap();
    assert_eq!(
        r.outcomes[&later].state,
        RepairOutcomeState::Applied,
        "{:?}",
        r.outcomes[&later]
    );
    assert_eq!(r.applied.len(), 2);
    // Decided fixes can't be decided again as if new.
    assert!(app.repair_decide(report.made_at, yes, false).is_err());
}

#[test]
fn sure_fixes_apply_on_their_own() {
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
    // On by default.
    assert!(app.repair_settings().apply_sure);
    let count =
        |f: &dyn Fn(&ApiEvent) -> bool| events.lock().unwrap().iter().filter(|e| f(e)).count();
    let scans = || count(&|e| matches!(e, ApiEvent::ScanFinished { .. }));
    let edits = || count(&|e| matches!(e, ApiEvent::EditFinished { .. }));
    app.add_root(&music).unwrap();
    wait("first scan", || scans() >= 1);

    let ids: Vec<i64> = {
        let clean = app.repair_scan(None).unwrap();
        assert!(clean.outcomes.is_empty(), "{:#?}", clean.outcomes);
        let album_id = clean.album_titles.keys().next().copied().unwrap();
        app.album(album_id)
            .unwrap()
            .tracks
            .iter()
            .map(|t| t.id)
            .collect()
    };
    let tags = app.track_tags(&ids).unwrap();
    let artist = tags[0].fields["artist"][0].clone();
    let breaks: Vec<TrackEdit> = tags
        .iter()
        .map(|t| TrackEdit {
            track_id: t.track_id,
            fields: [("artist".to_owned(), vec![format!("{artist} BjÃ¶rk")])].into(),
            pictures: None,
        })
        .collect();
    let before = scans();
    app.edit_tracks(breaks, "Break").unwrap();
    wait("break", || edits() == 1);
    wait("rescan", || scans() > before);

    // The scan itself starts writing the sure fix; nobody ticks or approves it.
    let report = app.repair_scan(None).unwrap();
    let (i, _) = report
        .findings
        .iter()
        .enumerate()
        .find(|(_, f)| f.check == RepairCheck::Mojibake && !f.changes.is_empty())
        .unwrap();
    assert_eq!(report.findings[i].confidence, RepairConfidence::High);
    assert_eq!(report.outcomes[&i].state, RepairOutcomeState::Writing);
    // Anything less than sure still waits for a decision.
    for (j, f) in report.findings.iter().enumerate() {
        if f.confidence != RepairConfidence::High {
            assert!(!report.outcomes.contains_key(&j), "{f:#?}");
        }
    }
    wait("written", || edits() >= 2 && !app.edit_status().running);
    let r = app.repair_verify(report.made_at).unwrap();
    assert_eq!(r.outcomes[&i].state, RepairOutcomeState::Applied);
    let now = app.track_tags(&ids).unwrap();
    assert!(
        now.iter()
            .all(|t| t.fields["artist"][0] == format!("{artist} Björk"))
    );
}
