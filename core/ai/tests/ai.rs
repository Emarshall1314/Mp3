//! The AI layer end to end with replayed responses: routing, the log, the budget, the cache
//! and schema checks.

#![allow(clippy::unwrap_used)]

use cadenza_ai::secrets::MemoryStore;
use cadenza_ai::{
    Ai, AiError, AiSettings, Ask, Feature, FeatureAi, Mode, ProviderKind, ProviderSettings, Replay,
    SecretStore, ToolSpec,
};
use serde_json::json;

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("cadenza-ai-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    d
}

fn ask(user: &str) -> Ask {
    Ask {
        system: "Answer with the tool.".to_owned(),
        user: user.to_owned(),
        tool: ToolSpec {
            name: "command".to_owned(),
            description: "One command".to_owned(),
            schema: json!({
                "type": "object",
                "properties": {"action": {"type": "string", "enum": ["play", "pause"]}},
                "required": ["action"],
                "additionalProperties": false,
            }),
        },
        max_tokens: 200,
        effort: None,
        refusal_fallback: false,
    }
}

fn anthropic_reply(action: &str) -> String {
    json!({
        "content": [{"type": "tool_use", "id": "t", "name": "command", "input": {"action": action}}],
        "stop_reason": "tool_use",
        "usage": {"input_tokens": 100_000, "output_tokens": 10_000},
    })
    .to_string()
}

fn settings(budget: f64) -> AiSettings {
    AiSettings {
        voice: FeatureAi {
            mode: Mode::Cloud,
            cloud: Some(ProviderSettings {
                kind: ProviderKind::Anthropic,
                model: "claude-opus-5-5".to_owned(),
                base_url: None,
            }),
            local: Some(ProviderSettings {
                kind: ProviderKind::Ollama,
                model: "small".to_owned(),
                base_url: None,
            }),
        },
        config: json!({"monthly_budget_usd": budget}),
        ..AiSettings::default()
    }
}

#[test]
fn routes_logs_costs_and_caches() {
    let d = dir("route");
    let replay = Replay::new();
    let secrets = Box::new(MemoryStore::default());
    let ai = Ai::new(&d, settings(5.0), secrets, Box::new(replay.clone()));

    // No key yet: the local server answers, and it costs nothing.
    replay.push(
        200,
        json!({"choices": [{"message": {"tool_calls": [{"function": {"name": "command", "arguments": "{\"action\":\"pause\"}"}}]}, "finish_reason": "stop"}], "usage": {"prompt_tokens": 50, "completion_tokens": 5}}).to_string(),
    );
    let a = ai
        .ask(Feature::Voice, &ask("pause"), "The transcript", false)
        .unwrap();
    assert_eq!(a.provider, ProviderKind::Ollama);
    assert_eq!(a.cost_usd, 0.0);
    assert!(replay.sent()[0].url.starts_with("http://localhost:11434"));

    // With a key the cloud model is used; the key never reaches the log or the recording.
    ai.secrets().set("anthropic", "sk-secret").unwrap();
    replay.push(200, anthropic_reply("play"));
    let a = ai
        .ask(Feature::Voice, &ask("play it"), "The transcript", true)
        .unwrap();
    assert_eq!(a.provider, ProviderKind::Anthropic);
    assert!((a.cost_usd - 0.6).abs() < 1e-9, "{}", a.cost_usd);
    let sent = &replay.sent()[1];
    assert!(
        sent.headers
            .iter()
            .any(|(k, v)| k == "x-api-key" && v == "<secret>")
    );
    let log = ai.log();
    assert_eq!(log.len(), 2);
    assert!(
        !std::fs::read_to_string(d.join("ai-log.jsonl"))
            .unwrap()
            .contains("sk-secret")
    );
    assert_eq!(log[1].host, "api.anthropic.com");
    assert_eq!(log[1].sent, "play it");
    assert!((ai.spent_this_month() - 0.6).abs() < 1e-9);

    // The same request again comes from the cache: nothing sent, nothing spent.
    let again = ai
        .ask(Feature::Voice, &ask("play it"), "The transcript", true)
        .unwrap();
    assert!(again.cached);
    assert_eq!(replay.sent().len(), 2);
    assert_eq!(ai.log().len(), 2);

    // Repair has no settings: unavailable, and the reason says why.
    assert!(matches!(
        ai.ask(Feature::Repair, &ask("x"), "x", false),
        Err(AiError::Unavailable(_))
    ));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn budget_cap_and_bad_answers() {
    let d = dir("budget");
    let replay = Replay::new();
    let secrets = MemoryStore::default();
    secrets.set("anthropic", "k").unwrap();
    let ai = Ai::new(
        &d,
        settings(0.5),
        Box::new(secrets),
        Box::new(replay.clone()),
    );

    // An answer outside the schema is rejected (and logged as a failure).
    replay.push(200, anthropic_reply("dance"));
    assert!(matches!(
        ai.ask(Feature::Voice, &ask("dance"), "t", false),
        Err(AiError::Invalid(_))
    ));
    // The first real answer costs $0.60, over the $0.50 cap; after it nothing more is sent.
    replay.push(200, anthropic_reply("play"));
    ai.ask(Feature::Voice, &ask("play"), "t", false).unwrap();
    let before = replay.sent().len();
    assert!(matches!(
        ai.ask(Feature::Voice, &ask("play"), "t", false),
        Err(AiError::Budget { .. })
    ));
    assert_eq!(replay.sent().len(), before);
    let est = ai.estimate(Feature::Voice, 10, 3_000, 1_500);
    assert!(!est.within_budget);
    assert!(est.price_known);

    // Network failures and provider errors come back as messages.
    let mut s = ai.settings();
    s.config = json!({"monthly_budget_usd": 100.0});
    ai.set_settings(s);
    replay.push_network_error("The server couldn't be found (offline?)");
    assert!(matches!(
        ai.ask(Feature::Voice, &ask("a"), "t", false),
        Err(AiError::Network(_))
    ));
    replay.push(
        401,
        r#"{"type":"error","error":{"type":"authentication_error","message":"invalid x-api-key"}}"#,
    );
    let err = ai
        .ask(Feature::Voice, &ask("b"), "t", false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("API key was refused"), "{err}");
    assert_eq!(ai.log().iter().filter(|e| !e.ok).count(), 3);
    let _ = std::fs::remove_dir_all(&d);
}

/// An OpenAI-compatible service like DeepSeek: needs its address in the cloud, and when it
/// refuses a forced tool call the request is sent again letting the model choose.
#[test]
fn openai_compatible_service_without_forced_tool_choice() {
    let d = dir("compatible");
    let replay = Replay::new();
    let secrets = MemoryStore::default();
    secrets.set("openai-compatible", "k").unwrap();
    let service = |base_url: Option<&str>| AiSettings {
        voice: FeatureAi {
            mode: Mode::Cloud,
            cloud: Some(ProviderSettings {
                kind: ProviderKind::OpenAiCompatible,
                model: "deepseek-flash".to_owned(),
                base_url: base_url.map(str::to_owned),
            }),
            local: None,
        },
        config: json!({"monthly_budget_usd": 100.0}),
        ..AiSettings::default()
    };
    let ai = Ai::new(
        &d,
        service(None),
        Box::new(secrets),
        Box::new(replay.clone()),
    );
    let err = ai
        .ask(Feature::Voice, &ask("play"), "t", false)
        .unwrap_err()
        .to_string();
    assert!(err.contains("address"), "{err}");
    assert!(replay.sent().is_empty());

    ai.set_settings(service(Some("https://api.deepseek.com")));
    replay.push(
        400,
        r#"{"error":{"message":"deepseek-flash does not support this tool_choice","type":"invalid_request_error"}}"#,
    );
    // Not forced, the model writes the JSON as text.
    replay.push(
        200,
        json!({
            "choices": [{"message": {"content": "```json\n{\"action\": \"play\"}\n```"}, "finish_reason": "stop"}],
            "usage": {"prompt_tokens": 10, "completion_tokens": 5},
        })
        .to_string(),
    );
    let answer = ai.ask(Feature::Voice, &ask("play"), "t", false).unwrap();
    assert_eq!(answer.value, json!({"action": "play"}));
    let sent = replay.sent();
    assert_eq!(sent.len(), 2);
    assert_eq!(sent[0].url, "https://api.deepseek.com/chat/completions");
    assert_eq!(sent[0].body["tool_choice"]["function"]["name"], "command");
    assert_eq!(sent[1].body["tool_choice"], "auto");
    let _ = std::fs::remove_dir_all(&d);
}
