//! One adapter interface over every provider: build an HTTP request that forces a single
//! structured answer (tool calling), and read that answer back. No provider SDK exists for
//! Rust, so these speak each provider's documented REST API directly.

use serde_json::{Value, json};

use crate::provider::{ProviderKind, ProviderSettings};

/// A request ready to send. Header values may hold the API key; never log them.
#[derive(Debug, Clone, PartialEq)]
pub struct HttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub body: Value,
}

/// The one structured answer a request asks for, as a JSON Schema object.
#[derive(Debug, Clone, PartialEq)]
pub struct ToolSpec {
    pub name: String,
    pub description: String,
    /// Strict-compatible: every object lists all its properties as required and sets
    /// `additionalProperties: false`; optional values are nullable.
    pub schema: Value,
}

/// What to ask.
#[derive(Debug, Clone)]
pub struct Ask {
    pub system: String,
    pub user: String,
    pub tool: ToolSpec,
    pub max_tokens: u32,
    /// Effort hint; only Anthropic reads it.
    pub effort: Option<String>,
    /// Whether to ask Anthropic to retry a declined request on its fallback model.
    pub refusal_fallback: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Usage {
    pub input: u64,
    pub output: u64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ParseError {
    /// The provider declined to answer (a safety refusal).
    Refused(String),
    /// The model answered in prose instead of calling the tool.
    NoStructuredAnswer(String),
    /// The answer was cut off by the output cap.
    Truncated,
    /// An error body, or a body this adapter can't read.
    Provider(String),
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ParseError::Refused(why) => write!(f, "The model declined: {why}"),
            ParseError::NoStructuredAnswer(text) => {
                write!(
                    f,
                    "The model didn't return a structured answer: {}",
                    short(text)
                )
            }
            ParseError::Truncated => write!(f, "The answer was cut off"),
            ParseError::Provider(msg) => write!(f, "{msg}"),
        }
    }
}

fn short(s: &str) -> String {
    let s = s.trim();
    if s.chars().count() > 160 {
        format!("{}…", s.chars().take(160).collect::<String>())
    } else {
        s.to_owned()
    }
}

/// The Messages API version this adapter speaks.
pub const ANTHROPIC_VERSION: &str = "2026-10-21";
const ANTHROPIC_FALLBACK_BETA: &str = "server-side-fallback-2026-07-01";

pub fn build(p: &ProviderSettings, key: Option<&str>, ask: &Ask) -> HttpRequest {
    match p.kind {
        ProviderKind::Anthropic => anthropic(p, key, ask),
        ProviderKind::Gemini => gemini(p, key, ask),
        ProviderKind::OpenAi | ProviderKind::OpenAiCompatible | ProviderKind::Ollama => {
            openai(p, key, ask)
        }
    }
}

pub fn parse(
    kind: ProviderKind,
    status: u16,
    body: &str,
    tool: &str,
) -> Result<(Value, Usage), ParseError> {
    let v: Value = serde_json::from_str(body)
        .map_err(|_| ParseError::Provider(format!("HTTP {status}: {}", short(body))))?;
    if !(200..300).contains(&status) {
        return Err(ParseError::Provider(error_message(status, &v)));
    }
    match kind {
        ProviderKind::Anthropic => parse_anthropic(&v, tool),
        ProviderKind::Gemini => parse_gemini(&v, tool),
        _ => parse_openai(&v, tool),
    }
}

fn error_message(status: u16, v: &Value) -> String {
    let msg = v
        .pointer("/error/message")
        .or_else(|| v.get("message"))
        .or_else(|| v.get("error"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let what = match status {
        401 | 403 => "The API key was refused",
        404 => "Not found (check the model name and address)",
        429 => "Rate limited or out of credit",
        500..=599 => "The provider had an error",
        _ => "The request failed",
    };
    if msg.is_empty() {
        format!("{what} (HTTP {status})")
    } else {
        format!("{what} (HTTP {status}): {}", short(msg))
    }
}

fn anthropic(p: &ProviderSettings, key: Option<&str>, ask: &Ask) -> HttpRequest {
    let mut headers = vec![
        ("content-type".to_owned(), "application/json".to_owned()),
        ("anthropic-version".to_owned(), ANTHROPIC_VERSION.to_owned()),
    ];
    if let Some(k) = key {
        headers.push(("x-api-key".to_owned(), k.to_owned()));
    }
    let mut body = json!({
        "model": p.model,
        "max_tokens": ask.max_tokens,
        "system": ask.system,
        "messages": [{"role": "user", "content": ask.user}],
        "tools": [{
            "name": ask.tool.name,
            "description": ask.tool.description,
            "input_schema": ask.tool.schema,
            "strict": true,
        }],
        // Forcing a tool isn't accepted by current models; the system prompt requires it and
        // a prose reply is treated as no answer.
        "tool_choice": {"type": "auto"},
    });
    if let Some(effort) = &ask.effort {
        body["output_config"] = json!({"effort": effort});
    }
    if ask.refusal_fallback {
        headers.push((
            "anthropic-beta".to_owned(),
            ANTHROPIC_FALLBACK_BETA.to_owned(),
        ));
        body["fallbacks"] = json!("default");
    }
    HttpRequest {
        url: format!("{}/v1/messages", p.base()),
        headers,
        body,
    }
}

fn parse_anthropic(v: &Value, tool: &str) -> Result<(Value, Usage), ParseError> {
    let usage = Usage {
        input: v
            .pointer("/usage/input_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            + v.pointer("/usage/cache_read_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0)
            + v.pointer("/usage/cache_creation_input_tokens")
                .and_then(Value::as_u64)
                .unwrap_or(0),
        output: v
            .pointer("/usage/output_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    };
    let stop = v.get("stop_reason").and_then(Value::as_str).unwrap_or("");
    if stop == "refusal" {
        let why = v
            .pointer("/stop_details/explanation")
            .and_then(Value::as_str)
            .unwrap_or("no reason given");
        return Err(ParseError::Refused(why.to_owned()));
    }
    let blocks = v
        .get("content")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(input) = blocks.iter().find_map(|b| {
        (b.get("type").and_then(Value::as_str) == Some("tool_use")
            && b.get("name").and_then(Value::as_str) == Some(tool))
        .then(|| b.get("input").cloned())
        .flatten()
    }) {
        return Ok((input, usage));
    }
    if stop == "max_tokens" {
        return Err(ParseError::Truncated);
    }
    let text: String = blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
        .filter_map(|b| b.get("text").and_then(Value::as_str))
        .collect();
    Err(ParseError::NoStructuredAnswer(text))
}

fn openai(p: &ProviderSettings, key: Option<&str>, ask: &Ask) -> HttpRequest {
    let mut headers = vec![("content-type".to_owned(), "application/json".to_owned())];
    if let Some(k) = key.filter(|k| !k.is_empty()) {
        headers.push(("authorization".to_owned(), format!("Bearer {k}")));
    }
    let strict = p.kind == ProviderKind::OpenAi;
    let mut function = json!({
        "name": ask.tool.name,
        "description": ask.tool.description,
        "parameters": ask.tool.schema,
    });
    if strict {
        function["strict"] = json!(true);
    }
    let mut body = json!({
        "model": p.model,
        "messages": [
            {"role": "system", "content": ask.system},
            {"role": "user", "content": ask.user},
        ],
        "tools": [{"type": "function", "function": function}],
        "tool_choice": {"type": "function", "function": {"name": ask.tool.name}},
    });
    // OpenAI's current models take max_completion_tokens; other servers mostly max_tokens.
    if strict {
        body["max_completion_tokens"] = json!(ask.max_tokens);
    } else {
        body["max_tokens"] = json!(ask.max_tokens);
    }
    HttpRequest {
        url: format!("{}/chat/completions", p.base()),
        headers,
        body,
    }
}

/// Whether an OpenAI-style server refused to be told which tool to call. Some do (DeepSeek in
/// its thinking mode takes only "auto" or "none").
pub fn tool_choice_refused(status: u16, body: &str) -> bool {
    (400..500).contains(&status) && status != 401 && status != 403 && status != 429 && {
        let b = body.to_ascii_lowercase();
        b.contains("tool_choice") || b.contains("tool choice")
    }
}

/// The same request, letting the model choose to call the tool (the system prompt still asks it
/// to).
pub fn with_auto_tool_choice(req: &HttpRequest) -> HttpRequest {
    let mut r = req.clone();
    r.body["tool_choice"] = json!("auto");
    r
}

/// A JSON object in a text answer, bare or in a ``` fence: what a model that wasn't forced to
/// call the tool sometimes writes instead.
fn json_in_text(text: &str) -> Option<Value> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    let v: Value = serde_json::from_str(text.get(start..=end)?).ok()?;
    v.is_object().then_some(v)
}

fn parse_openai(v: &Value, tool: &str) -> Result<(Value, Usage), ParseError> {
    let usage = Usage {
        input: v
            .pointer("/usage/prompt_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output: v
            .pointer("/usage/completion_tokens")
            .and_then(Value::as_u64)
            .unwrap_or(0),
    };
    let message = v
        .pointer("/choices/0/message")
        .cloned()
        .unwrap_or(Value::Null);
    if let Some(refusal) = message.get("refusal").and_then(Value::as_str) {
        return Err(ParseError::Refused(refusal.to_owned()));
    }
    let calls = message
        .get("tool_calls")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(args) = calls.iter().find_map(|c| {
        (c.pointer("/function/name").and_then(Value::as_str) == Some(tool))
            .then(|| c.pointer("/function/arguments").cloned())
            .flatten()
    }) {
        // Arguments arrive as a JSON string; some servers send an object.
        let parsed = match args {
            Value::String(s) => serde_json::from_str(&s).map_err(|_| {
                if v.pointer("/choices/0/finish_reason")
                    .and_then(Value::as_str)
                    == Some("length")
                {
                    ParseError::Truncated
                } else {
                    ParseError::NoStructuredAnswer(s.clone())
                }
            })?,
            other => other,
        };
        return Ok((parsed, usage));
    }
    if v.pointer("/choices/0/finish_reason")
        .and_then(Value::as_str)
        == Some("length")
    {
        return Err(ParseError::Truncated);
    }
    let text = message.get("content").and_then(Value::as_str).unwrap_or("");
    match json_in_text(text) {
        Some(value) => Ok((value, usage)),
        None => Err(ParseError::NoStructuredAnswer(text.to_owned())),
    }
}

fn gemini(p: &ProviderSettings, key: Option<&str>, ask: &Ask) -> HttpRequest {
    let mut headers = vec![("content-type".to_owned(), "application/json".to_owned())];
    if let Some(k) = key {
        headers.push(("x-goog-api-key".to_owned(), k.to_owned()));
    }
    let body = json!({
        "systemInstruction": {"parts": [{"text": ask.system}]},
        "contents": [{"role": "user", "parts": [{"text": ask.user}]}],
        "tools": [{"functionDeclarations": [{
            "name": ask.tool.name,
            "description": ask.tool.description,
            "parameters": to_openapi(&ask.tool.schema),
        }]}],
        "toolConfig": {"functionCallingConfig": {
            "mode": "ANY",
            "allowedFunctionNames": [ask.tool.name],
        }},
        "generationConfig": {"maxOutputTokens": ask.max_tokens},
    });
    HttpRequest {
        url: format!("{}/v1beta/models/{}:generateContent", p.base(), p.model),
        headers,
        body,
    }
}

/// Gemini's function parameters use the OpenAPI subset: `nullable` instead of type lists,
/// and no `additionalProperties`.
pub fn to_openapi(schema: &Value) -> Value {
    match schema {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                match k.as_str() {
                    "additionalProperties" => {}
                    "type" => match v {
                        Value::Array(types) => {
                            let non_null: Vec<&Value> = types
                                .iter()
                                .filter(|t| t.as_str() != Some("null"))
                                .collect();
                            if non_null.len() < types.len() {
                                out.insert("nullable".to_owned(), json!(true));
                            }
                            if let Some(t) = non_null.first() {
                                out.insert("type".to_owned(), (*t).clone());
                            }
                        }
                        other => {
                            out.insert("type".to_owned(), other.clone());
                        }
                    },
                    "enum" => {
                        let vals: Vec<Value> = v
                            .as_array()
                            .into_iter()
                            .flatten()
                            .filter(|x| !x.is_null())
                            .cloned()
                            .collect();
                        out.insert("enum".to_owned(), Value::Array(vals));
                    }
                    _ => {
                        out.insert(k.clone(), to_openapi(v));
                    }
                }
            }
            Value::Object(out)
        }
        Value::Array(items) => Value::Array(items.iter().map(to_openapi).collect()),
        other => other.clone(),
    }
}

fn parse_gemini(v: &Value, tool: &str) -> Result<(Value, Usage), ParseError> {
    let usage = Usage {
        input: v
            .pointer("/usageMetadata/promptTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0),
        output: v
            .pointer("/usageMetadata/candidatesTokenCount")
            .and_then(Value::as_u64)
            .unwrap_or(0)
            + v.pointer("/usageMetadata/thoughtsTokenCount")
                .and_then(Value::as_u64)
                .unwrap_or(0),
    };
    if let Some(reason) = v
        .pointer("/promptFeedback/blockReason")
        .and_then(Value::as_str)
    {
        return Err(ParseError::Refused(reason.to_owned()));
    }
    let candidate = v.pointer("/candidates/0").cloned().unwrap_or(Value::Null);
    let finish = candidate
        .get("finishReason")
        .and_then(Value::as_str)
        .unwrap_or("");
    let parts = candidate
        .pointer("/content/parts")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(args) = parts.iter().find_map(|part| {
        (part.pointer("/functionCall/name").and_then(Value::as_str) == Some(tool))
            .then(|| part.pointer("/functionCall/args").cloned())
            .flatten()
    }) {
        return Ok((args, usage));
    }
    match finish {
        "SAFETY" | "PROHIBITED_CONTENT" | "BLOCKLIST" | "SPII" => {
            Err(ParseError::Refused(finish.to_owned()))
        }
        "MAX_TOKENS" => Err(ParseError::Truncated),
        _ => {
            let text: String = parts
                .iter()
                .filter_map(|p| p.get("text").and_then(Value::as_str))
                .collect();
            Err(ParseError::NoStructuredAnswer(text))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask() -> Ask {
        Ask {
            system: "sys".to_owned(),
            user: "play ok computer".to_owned(),
            tool: ToolSpec {
                name: "command".to_owned(),
                description: "d".to_owned(),
                schema: json!({
                    "type": "object",
                    "properties": {"query": {"type": ["string", "null"]}},
                    "required": ["query"],
                    "additionalProperties": false,
                }),
            },
            max_tokens: 100,
            effort: Some("low".to_owned()),
            refusal_fallback: true,
        }
    }

    fn settings(kind: ProviderKind) -> ProviderSettings {
        ProviderSettings {
            kind,
            model: "m1".to_owned(),
            base_url: None,
        }
    }

    #[test]
    fn anthropic_request_shape() {
        let r = build(&settings(ProviderKind::Anthropic), Some("k"), &ask());
        assert_eq!(r.url, "https://api.anthropic.com/v1/messages");
        assert!(
            r.headers
                .contains(&("x-api-key".to_owned(), "k".to_owned()))
        );
        assert_eq!(r.body["tools"][0]["strict"], json!(true));
        assert_eq!(r.body["output_config"]["effort"], json!("low"));
        assert_eq!(r.body["fallbacks"], json!("default"));
        assert!(r.body.get("temperature").is_none());
    }

    #[test]
    fn openai_and_gemini_request_shapes() {
        let o = build(&settings(ProviderKind::OpenAi), Some("k"), &ask());
        assert_eq!(o.url, "https://api.openai.com/v1/chat/completions");
        assert_eq!(o.body["tool_choice"]["function"]["name"], json!("command"));
        assert_eq!(o.body["max_completion_tokens"], json!(100));
        let l = build(&settings(ProviderKind::Ollama), None, &ask());
        assert_eq!(l.url, "http://localhost:11434/v1/chat/completions");
        assert!(l.headers.iter().all(|(h, _)| h != "authorization"));
        let g = build(&settings(ProviderKind::Gemini), Some("k"), &ask());
        assert!(g.url.ends_with("/v1beta/models/m1:generateContent"));
        let params = &g.body["tools"][0]["functionDeclarations"][0]["parameters"];
        assert_eq!(
            params["properties"]["query"],
            json!({"type": "string", "nullable": true})
        );
        assert!(params.get("additionalProperties").is_none());
    }

    #[test]
    fn parses_each_provider() {
        let a = r#"{"content":[{"type":"text","text":"ok"},{"type":"tool_use","name":"command","input":{"query":"x"}}],"stop_reason":"tool_use","usage":{"input_tokens":10,"output_tokens":5}}"#;
        assert_eq!(
            parse(ProviderKind::Anthropic, 200, a, "command").unwrap(),
            (
                json!({"query": "x"}),
                Usage {
                    input: 10,
                    output: 5
                }
            )
        );
        let refused = r#"{"content":[],"stop_reason":"refusal","stop_details":{"explanation":"no"},"usage":{}}"#;
        assert!(matches!(
            parse(ProviderKind::Anthropic, 200, refused, "command"),
            Err(ParseError::Refused(_))
        ));
        let o = r#"{"choices":[{"message":{"tool_calls":[{"function":{"name":"command","arguments":"{\"query\":\"y\"}"}}]},"finish_reason":"stop"}],"usage":{"prompt_tokens":3,"completion_tokens":2}}"#;
        assert_eq!(
            parse(ProviderKind::OpenAi, 200, o, "command").unwrap().0,
            json!({"query": "y"})
        );
        let g = r#"{"candidates":[{"content":{"parts":[{"functionCall":{"name":"command","args":{"query":"z"}}}]},"finishReason":"STOP"}],"usageMetadata":{"promptTokenCount":4,"candidatesTokenCount":1}}"#;
        assert_eq!(
            parse(ProviderKind::Gemini, 200, g, "command").unwrap().0,
            json!({"query": "z"})
        );
        let err = parse(
            ProviderKind::OpenAi,
            401,
            r#"{"error":{"message":"bad key"}}"#,
            "command",
        );
        assert!(matches!(err, Err(ParseError::Provider(m)) if m.contains("refused")));
    }
}
