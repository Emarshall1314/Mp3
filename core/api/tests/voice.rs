//! Voice control end to end on the fixture library: the grammar and matcher against real
//! library names, pickers, answers from tags, timers, and the AI path with a replayed answer.

#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::time::{Duration, Instant};

use cadenza_ai::secrets::MemoryStore;
use cadenza_ai::{
    Ai, AiSettings, FeatureAi, Mode, ProviderKind, ProviderSettings, Replay, SecretStore,
};
use cadenza_api::Cadenza;
use cadenza_engine::Capture;
use cadenza_testkit::fixtures_dir;
use cadenza_voice::{Action, Kind, Outcome};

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

fn open(base: &Path) -> Cadenza {
    // SAFETY: set before any library opens in this test binary.
    unsafe { std::env::set_var("CADENZA_NO_DISCOVERY", "1") };
    let music = base.join("music");
    copy_dir(&fixtures_dir().join("library"), &music);
    let app = Cadenza::open(&base.join("data"), Some(Box::new(Capture::new())), |_| {}).unwrap();
    app.add_root(&music).unwrap();
    wait("the scan", || {
        app.scan_status().last_report.is_some() && !app.scan_status().running
    });
    app
}

fn run(app: &Cadenza, said: &str) -> cadenza_voice::Resolved {
    match app.voice_interpret(said).unwrap().interpretation.outcome {
        Outcome::Run(r) => r,
        o => panic!("{said}: {o:?}"),
    }
}

#[test]
fn names_pickers_answers_and_timers() {
    let tmp = tempfile::tempdir().unwrap();
    let app = open(tmp.path());

    let r = run(&app, "play the album greatest hits by beta collective");
    let t = r.target.unwrap();
    assert_eq!(t.kind, Kind::Album);
    assert!(t.detail.unwrap().starts_with("Beta Collective"));
    assert_eq!(r.say, "Playing Greatest Hits by Beta Collective");
    let res = app
        .voice_interpret("play the album greatest hits by beta collective")
        .unwrap();
    let album: i64 = match &res.interpretation.outcome {
        Outcome::Run(r) => r.target.as_ref().unwrap().id.parse().unwrap(),
        other => panic!("{other:?}"),
    };
    assert_eq!(
        res.track_ids,
        app.album(album)
            .unwrap()
            .tracks
            .iter()
            .map(|t| t.id)
            .collect::<Vec<_>>()
    );
    let r = run(&app, "play alpha band");
    assert_eq!(r.target.unwrap().kind, Kind::Artist);
    let res = app.voice_interpret("play alpha band").unwrap();
    assert!(!res.track_ids.is_empty(), "an artist plays their songs");

    // Night Drive is two albums (and two songs): a picker, then the pick runs.
    let res = app.voice_interpret("play night drive").unwrap();
    let Outcome::Choose {
        intent,
        field,
        options,
        ..
    } = res.interpretation.outcome
    else {
        panic!("{:?}", res.interpretation.outcome)
    };
    let albums: Vec<_> = options.iter().filter(|o| o.kind == Kind::Album).collect();
    assert_eq!(albums.len(), 2, "{options:?}");
    let original = albums
        .iter()
        .find(|o| o.detail.as_deref().unwrap_or("").contains("2010"))
        .unwrap();
    let t = match app
        .voice_pick("play night drive", intent, field, (*original).clone())
        .unwrap()
        .interpretation
        .outcome
    {
        Outcome::Run(r) => r.target.unwrap(),
        o => panic!("{o:?}"),
    };
    assert_eq!(t.id, original.id);

    // Nothing playing: "this" can't mean anything.
    let res = app.voice_interpret("what year is this from").unwrap();
    assert!(matches!(
        res.interpretation.outcome,
        Outcome::NotFound { .. }
    ));

    // Play the album, then ask about it and set timers.
    let album: i64 = t.id.parse().unwrap();
    app.play_album(album, 0, false).unwrap();
    wait("playback", || app.player().track_id.is_some());
    let res = app.voice_interpret("what year is this from").unwrap();
    assert_eq!(res.answer.as_deref(), Some("It's from 2010"));
    let res = app.voice_interpret("what format is this").unwrap();
    assert!(res.answer.unwrap().starts_with("FLAC"));

    app.set_sleep_timer(Some(30.0));
    let at = app.timers().sleep_at_ms.unwrap();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64;
    assert!((at - now).abs_diff(30 * 60_000) < 5_000);
    app.set_sleep_timer(None);
    assert!(app.timers().sleep_at_ms.is_none());
    let last = app.stop_after(true).unwrap().unwrap();
    let ids = app.queue_window(0, 10).unwrap();
    assert_eq!(
        last,
        ids.last().unwrap().id,
        "stops after the album's last song"
    );
    app.cancel_stop_after();

    // "Play some 2010s" plays songs from the decade, listed by the backend.
    let res = app.voice_interpret("play music from the 2010s").unwrap();
    assert!(!res.track_ids.is_empty());
    let mut unique = res.track_ids.clone();
    unique.sort_unstable();
    unique.dedup();
    assert_eq!(unique.len(), res.track_ids.len(), "no song twice");

    // A feeling needs the analysis: before it, an honest answer rather than random songs.
    let res = app.voice_interpret("play me some chill music").unwrap();
    match &res.interpretation.outcome {
        Outcome::NotFound { message } => assert!(message.contains("still listening"), "{message}"),
        o => panic!("{o:?}"),
    }
    assert!(res.track_ids.is_empty());
    // After it, each feeling plays only songs measured to fit (the fixture's tones are spread
    // across energies, so at least one of the two ends finds songs).
    app.analyse_features_blocking();
    let chill = app
        .voice_interpret("play me some chill music")
        .unwrap()
        .track_ids;
    let lively = app
        .voice_interpret("play something energetic")
        .unwrap()
        .track_ids;
    assert!(!chill.is_empty() || !lively.is_empty());
    assert!(
        chill.iter().all(|id| !lively.contains(id)),
        "a song can't be both"
    );
}

#[test]
fn loose_request_through_the_ai_layer() {
    let tmp = tempfile::tempdir().unwrap();
    let app = open(tmp.path());
    // Some history: the Night Drive album played (now) and its cover colour unknown.
    let album = app
        .albums(cadenza_api::AlbumSort::Title, 0, 50)
        .unwrap()
        .into_iter()
        .find(|a| a.title == "Night Drive")
        .unwrap();
    let ten_days_ago = cadenza_ai::now() - 10 * 86_400;
    let csv = format!(
        "artist,title,album,timestamp,ms_played\n\
         Gamma,Night Drive,Night Drive,{ten_days_ago},200000\n\
         Gamma,Neon,Night Drive,{ten_days_ago},200000\n"
    );
    assert!(app.import_history(&csv).unwrap().added >= 1);

    let replay = Replay::new();
    replay.push(200, {
        let text =
            std::fs::read_to_string("../voice/tests/fixtures/synthetic-anthropic-history.json")
                .unwrap();
        let mut v: serde_json::Value = serde_json::from_str(&text).unwrap();
        v["content"][0]["input"]["colour"] = serde_json::Value::Null;
        v.to_string()
    });
    let secrets = MemoryStore::default();
    secrets.set("anthropic", "k").unwrap();
    app.set_ai_settings(AiSettings {
        voice: FeatureAi {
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

    let res = app
        .voice_interpret("play the album I had on last week")
        .unwrap();
    assert_eq!(res.interpretation.via, "ai");
    match res.interpretation.outcome {
        Outcome::Run(r) => {
            assert_eq!(r.intent.action, Some(Action::Play));
            assert_eq!(r.target.unwrap().id, album.id.to_string());
        }
        o => panic!("{o:?}"),
    }
    // What went out: the transcript and names, never history.
    let sent = replay.sent()[0].body.to_string();
    assert!(sent.contains("had on last week"));
    assert!(!sent.contains("play_count") && !sent.contains("\"at\""));
    assert_eq!(app.ai_log().len(), 1);
}
