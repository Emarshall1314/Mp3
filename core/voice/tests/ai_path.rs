//! The AI path with responses in each provider's format: what is sent, and how answers
//! resolve. See fixtures/README.md for which responses are recorded.

#![allow(clippy::unwrap_used)]

use cadenza_ai::secrets::MemoryStore;
use cadenza_ai::{
    Ai, AiSettings, Feature, FeatureAi, Mode, ProviderKind, ProviderSettings, Replay, SecretStore,
};
use cadenza_voice::{Kind, Outcome, ai, from_ai, local, wants_ai};

#[path = "phrases.rs"]
#[allow(dead_code)]
mod phrases;

fn ai_with(kind: ProviderKind, replay: &Replay, name: &str) -> (Ai, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("cadenza-voice-ai-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let secrets = MemoryStore::default();
    secrets.set(kind.key_name(), "test-key").unwrap();
    let settings = AiSettings {
        voice: FeatureAi {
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

fn run(kind: ProviderKind, fixture: &str, transcript: &str) -> (Outcome, String) {
    let ctx = phrases::library();
    let replay = Replay::new();
    replay.push(
        200,
        std::fs::read_to_string(format!("tests/fixtures/{fixture}")).unwrap(),
    );
    let (service, dir) = ai_with(kind, &replay, fixture);
    let first = local(transcript, &ctx);
    assert!(wants_ai(&first), "{transcript} should need the AI path");
    let (ask, cands) = ai::request(transcript, &ctx, &service.config());
    let answer = service
        .ask(Feature::Voice, &ask, &ai::summary(cands.len()), false)
        .unwrap();
    let sent = replay.sent()[0].body.to_string();
    let _ = std::fs::remove_dir_all(dir);
    (
        from_ai(transcript, &answer.value, &cands, &ctx).outcome,
        sent,
    )
}

#[test]
fn loose_history_request_from_two_providers() {
    let t = "play the album with the blue cover I had on last week";
    for (kind, fixture) in [
        (ProviderKind::Anthropic, "synthetic-anthropic-history.json"),
        (ProviderKind::Gemini, "synthetic-gemini-history.json"),
    ] {
        let (outcome, sent) = run(kind, fixture, t);
        match outcome {
            Outcome::Run(r) => {
                assert_eq!(r.intent.kind, Some(Kind::History));
                assert_eq!(r.intent.colour.as_deref(), Some("blue"));
                assert_eq!(
                    (r.intent.since_days, r.intent.until_days),
                    (Some(14.0), Some(7.0))
                );
            }
            o => panic!("{kind:?}: {o:?}"),
        }
        // Only the transcript and a few names go out: no play history, no file paths.
        assert!(sent.contains("blue cover"));
        assert!(!sent.contains("play_events") && !sent.contains("/music/"));
    }
}

#[test]
fn candidate_choice_and_clarifying_question() {
    let (outcome, sent) = run(
        ProviderKind::Anthropic,
        "synthetic-anthropic-candidate.json",
        "put on that radiohead record ok computer the original one",
    );
    match outcome {
        Outcome::Run(r) => assert_eq!(r.target.unwrap().id, "1"),
        o => panic!("{o:?}"),
    }
    assert!(sent.contains("OK Computer"), "candidates are sent: {sent}");
    let (outcome, _) = run(
        ProviderKind::OpenAi,
        "synthetic-openai-clarify.json",
        "something mellow for a rainy afternoon",
    );
    assert!(matches!(outcome, Outcome::Ask { question } if question.contains("playlist or a mix")));
}
