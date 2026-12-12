//! Repair with AI: choosing between close MusicBrainz releases, from synthetic answers in
//! three providers' formats.
#![allow(clippy::unwrap_used)]

use cadenza_ai::secrets::MemoryStore;
use cadenza_ai::{
    Ai, AiSettings, Feature, FeatureAi, Mode, ProviderKind, ProviderSettings, Replay, SecretStore,
};
use cadenza_repair::musicbrainz::{self, Release};
use cadenza_repair::{Album, Confidence, Source, Track, ai};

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

/// Night Drive, tagged with the US pressing's barcode.
fn album() -> Album {
    let tags = |title| {
        vec![
            ("title", title),
            ("artist", "Gamma"),
            ("album", "Night Drive"),
            ("barcode", "0700000000022"),
            ("comment", "ripped at home, private note"),
        ]
    };
    Album {
        id: 7,
        folder: "Gamma - Night Drive".into(),
        tracks: vec![
            track(1, "01 Night Drive.flac", 200_400, &tags("Night Drive")),
            track(2, "02 Neon.flac", 186_000, &tags("Neon")),
            track(3, "03 Taillights.flac", 239_000, &tags("Tail Lights")),
        ],
    }
}

/// Two pressings with the same tracks: GB (the fixture) and US.
fn pressings() -> Vec<Release> {
    let gb = musicbrainz::parse_release(
        &std::fs::read_to_string("tests/fixtures/synthetic-mb-release-11111111.json").unwrap(),
    )
    .unwrap();
    let mut us = gb.clone();
    us.id = "44444444-4444-4444-8444-444444444444".into();
    us.country = Some("US".into());
    us.barcode = Some("0700000000022".into());
    vec![gb, us]
}

fn service(kind: ProviderKind, replay: &Replay, name: &str) -> (Ai, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("cadenza-repair-ai-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let secrets = MemoryStore::default();
    secrets.set(kind.key_name(), "test-key").unwrap();
    let settings = AiSettings {
        repair: FeatureAi {
            mode: Mode::Cloud,
            cloud: Some(ProviderSettings {
                kind,
                model: "model-under-test".to_owned(),
                base_url: None,
            }),
            local: None,
        },
        ..AiSettings::default()
    };
    (
        Ai::new(&dir, settings, Box::new(secrets), Box::new(replay.clone())),
        dir,
    )
}

/// Asks with a fixture answer; returns the choice and the request body that went out.
fn ask(
    kind: ProviderKind,
    fixture: &str,
    scores: &[f64],
) -> (Option<(usize, Confidence, String)>, String) {
    let replay = Replay::new();
    replay.push(
        200,
        std::fs::read_to_string(format!("tests/fixtures/{fixture}")).unwrap(),
    );
    let (svc, dir) = service(kind, &replay, fixture);
    let album = album();
    let releases = pressings();
    let request = ai::request(&album, &releases, &svc.config());
    let answer = svc
        .ask(
            Feature::Repair,
            &request,
            &ai::summary(&album, releases.len()),
            false,
        )
        .unwrap();
    let sent = replay.sent()[0].body.to_string();
    let _ = std::fs::remove_dir_all(dir);
    (ai::choice(&answer.value, scores), sent)
}

#[test]
fn anthropic_picks_the_pressing_the_barcode_names() {
    let (choice, sent) = ask(
        ProviderKind::Anthropic,
        "synthetic-anthropic-release-choice.json",
        &[0.93, 0.93],
    );
    let (i, confidence, reason) = choice.unwrap();
    assert_eq!(i, 1);
    assert_eq!(confidence, Confidence::High);
    assert!(reason.contains("barcode"));

    // What went out: file names, tags that tell releases apart, candidates. Not paths, not the
    // private comment.
    assert!(sent.contains("01 Night Drive.flac"));
    assert!(sent.contains("0700000000022"));
    assert!(sent.contains("44444444-4444-4444-8444-444444444444") || sent.contains("US"));
    assert!(sent.contains("release_choice"));
    assert!(!sent.contains("private note"));
    assert!(!sent.contains("/home/"));

    // The values come from the chosen release, not the model.
    let releases = pressings();
    let f = musicbrainz::propose(&album(), &releases[i], confidence).unwrap();
    assert_eq!(
        f.source,
        Source::MusicBrainz {
            release: "44444444-4444-4444-8444-444444444444".into()
        }
    );
}

#[test]
fn a_high_pick_the_scores_disagree_with_is_only_medium() {
    let (choice, _) = ask(
        ProviderKind::Anthropic,
        "synthetic-anthropic-release-choice.json",
        &[0.95, 0.88],
    );
    assert_eq!(choice.unwrap().1, Confidence::Medium);
}

#[test]
fn gemini_abstains_when_nothing_tells_them_apart() {
    let (choice, _) = ask(
        ProviderKind::Gemini,
        "synthetic-gemini-release-abstain.json",
        &[0.93, 0.93],
    );
    assert_eq!(choice, None);
}

#[test]
fn a_pick_outside_the_candidates_is_ignored() {
    let (choice, _) = ask(
        ProviderKind::OpenAi,
        "synthetic-openai-release-out-of-range.json",
        &[0.93, 0.93],
    );
    assert_eq!(choice, None);
}

#[test]
fn probes_expect_a_pick_and_an_abstention() {
    let cfg = cadenza_ai::AiConfig::default();
    let probes = ai::probes(&cfg);
    assert_eq!(probes.len(), 3);
    assert!(
        (probes[2].expect)(&serde_json::json!({"edits": [{"i": 0, "value": "Song of the Year"}]}))
            .is_ok()
    );
    assert!((probes[2].expect)(&serde_json::json!({"edits": []})).is_err());
    assert!((probes[0].expect)(&serde_json::json!({"choice": 1})).is_ok());
    assert!((probes[0].expect)(&serde_json::json!({"choice": 0})).is_err());
    assert!((probes[1].expect)(&serde_json::json!({"choice": null})).is_ok());
    assert!((probes[1].expect)(&serde_json::json!({"choice": 0})).is_err());
}

/// Untidy text: an all-capitals title, "ft" in a title, a lower-case album name.
fn untidy() -> Album {
    let t = |id, file: &str, title: &str, artist: &str| {
        track(
            id,
            file,
            200_000,
            &[
                ("title", title),
                ("artist", artist),
                ("album", "night drive"),
            ],
        )
    };
    Album {
        id: 9,
        folder: "Gamma - Night Drive".into(),
        tracks: vec![
            t(1, "01.flac", "SONG OF THE YEAR", "Gamma"),
            t(2, "02.flac", "Neon ft Delta", "Gamma"),
            t(3, "03.flac", "Tail Lights", "Gamma"),
        ],
    }
}

fn tidy(kind: ProviderKind, fixture: &str) -> (Option<cadenza_repair::Finding>, String) {
    let replay = Replay::new();
    replay.push(
        200,
        std::fs::read_to_string(format!("tests/fixtures/{fixture}")).unwrap(),
    );
    let (svc, dir) = service(kind, &replay, fixture);
    let album = untidy();
    assert!(ai::wants_tidy(&album, &cadenza_repair::Style::default()));
    let items = ai::tidy_items(&album);
    let answer = svc
        .ask(
            Feature::Repair,
            &ai::tidy_request(&items, &cadenza_repair::Style::default(), &svc.config()),
            &ai::tidy_summary(items.len()),
            false,
        )
        .unwrap();
    let sent = replay.sent()[0].body.to_string();
    let _ = std::fs::remove_dir_all(dir);
    (
        ai::tidy_finding(&album, &items, &answer.value, "model-under-test"),
        sent,
    )
}

#[test]
fn anthropic_tidies_and_added_words_are_dropped() {
    let (f, sent) = tidy(ProviderKind::Anthropic, "synthetic-anthropic-tidy.json");
    let f = f.unwrap();
    assert_eq!(f.confidence, Confidence::Medium);
    assert_eq!(
        f.source,
        Source::Reformatted {
            field: "title".into(),
            model: "model-under-test".into()
        }
    );
    let get = |t: i64, field: &str| {
        f.changes
            .iter()
            .find(|c| c.track_id == t && c.field == field)
            .map(|c| c.after[0].clone())
    };
    assert_eq!(get(1, "title").as_deref(), Some("Song of the Year"));
    // The featured credit moved from the title to the artist: same words, kept.
    assert_eq!(get(2, "title").as_deref(), Some("Neon"));
    assert_eq!(get(2, "artist").as_deref(), Some("Gamma feat. Delta"));
    // "(Remastered)" is a new word: dropped.
    assert_eq!(get(3, "title"), None);
    assert!(sent.contains("SONG OF THE YEAR") && !sent.contains("01.flac"));
}

#[test]
fn gemini_tidies_the_album_name_and_ignores_unknown_items() {
    let (f, _) = tidy(ProviderKind::Gemini, "synthetic-gemini-tidy.json");
    let f = f.unwrap();
    assert_eq!(f.changes.len(), 3);
    assert!(
        f.changes
            .iter()
            .all(|c| c.field == "album" && c.after == vec!["Night Drive".to_owned()])
    );
}

#[test]
fn tidy_text_is_left_alone() {
    let mut album = untidy();
    for t in &mut album.tracks {
        t.fields.insert("title".into(), vec!["Night Drive".into()]);
        t.fields.insert("album".into(), vec!["Night Drive".into()]);
    }
    assert!(!ai::wants_tidy(&album, &cadenza_repair::Style::default()));
}
