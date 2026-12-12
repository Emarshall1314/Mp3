//! Checking answers against their schema, and the capability check run when a model is
//! picked: a few real requests that a feature depends on, each validated.

use serde::Serialize;
use serde_json::Value;

use crate::{Ai, AiError, Ask, Feature, ProviderSettings};

/// Validates `value` against the subset of JSON Schema the app's schemas use: `type`
/// (single or list, including "null"), `properties`, `required`, `additionalProperties:
/// false`, `enum`, `items`, `minimum`/`maximum`, `minItems`/`maxItems`.
pub fn validate(schema: &Value, value: &Value) -> Result<(), String> {
    check(schema, value, "$")
}

fn type_ok(t: &str, v: &Value) -> bool {
    match t {
        "null" => v.is_null(),
        "string" => v.is_string(),
        "boolean" => v.is_boolean(),
        "integer" => v.as_i64().is_some() || v.as_u64().is_some(),
        "number" => v.is_number(),
        "array" => v.is_array(),
        "object" => v.is_object(),
        _ => true,
    }
}

fn check(schema: &Value, v: &Value, at: &str) -> Result<(), String> {
    if let Some(t) = schema.get("type") {
        let ok = match t {
            Value::String(t) => type_ok(t, v),
            Value::Array(ts) => ts.iter().filter_map(Value::as_str).any(|t| type_ok(t, v)),
            _ => true,
        };
        if !ok {
            return Err(format!("{at}: expected {t}, got {v}"));
        }
    }
    if let Some(options) = schema.get("enum").and_then(Value::as_array)
        && !options.contains(v)
    {
        return Err(format!(
            "{at}: {v} isn't one of {}",
            Value::Array(options.clone())
        ));
    }
    if let Some(n) = v.as_f64() {
        if let Some(min) = schema.get("minimum").and_then(Value::as_f64)
            && n < min
        {
            return Err(format!("{at}: {n} is below {min}"));
        }
        if let Some(max) = schema.get("maximum").and_then(Value::as_f64)
            && n > max
        {
            return Err(format!("{at}: {n} is above {max}"));
        }
    }
    if let Value::Object(map) = v {
        let props = schema.get("properties").and_then(Value::as_object);
        if let Some(req) = schema.get("required").and_then(Value::as_array) {
            for r in req.iter().filter_map(Value::as_str) {
                if !map.contains_key(r) {
                    return Err(format!("{at}: missing {r}"));
                }
            }
        }
        if schema.get("additionalProperties") == Some(&Value::Bool(false)) {
            for k in map.keys() {
                if !props.is_some_and(|p| p.contains_key(k)) {
                    return Err(format!("{at}: unexpected {k}"));
                }
            }
        }
        if let Some(props) = props {
            for (k, sub) in props {
                if let Some(child) = map.get(k) {
                    check(sub, child, &format!("{at}.{k}"))?;
                }
            }
        }
    }
    if let Value::Array(items) = v {
        if let Some(min) = schema.get("minItems").and_then(Value::as_u64)
            && (items.len() as u64) < min
        {
            return Err(format!("{at}: fewer than {min} items"));
        }
        if let Some(max) = schema.get("maxItems").and_then(Value::as_u64)
            && (items.len() as u64) > max
        {
            return Err(format!("{at}: more than {max} items"));
        }
        if let Some(item) = schema.get("items") {
            for (i, child) in items.iter().enumerate() {
                check(item, child, &format!("{at}[{i}]"))?;
            }
        }
    }
    Ok(())
}

/// One test request and what a correct answer looks like.
#[derive(Debug, Clone)]
pub struct Probe {
    pub name: String,
    /// What it shows the model can do, in plain words.
    pub needed_for: String,
    pub ask: Ask,
    /// Extra checks beyond the schema (for example, the right action was chosen).
    pub expect: fn(&Value) -> Result<(), String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeResult {
    pub name: String,
    pub needed_for: String,
    pub ok: bool,
    pub detail: String,
    pub millis: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CapabilityReport {
    pub provider: String,
    pub model: String,
    pub results: Vec<ProbeResult>,
    /// Everything passed.
    pub ok: bool,
    /// A sentence for settings: what works and what doesn't.
    pub summary: String,
}

/// Runs each probe on `settings` (bypassing the cache, logged like any request).
pub fn check_model(
    ai: &Ai,
    feature: Feature,
    settings: &ProviderSettings,
    probes: &[Probe],
) -> CapabilityReport {
    let local = settings.is_local();
    let mut results = Vec::new();
    for p in probes {
        let started = std::time::Instant::now();
        let outcome = ai
            .ask_with(
                feature,
                settings,
                local,
                &p.ask,
                &format!("Capability check: {}", p.name),
                false,
            )
            .and_then(|a| (p.expect)(&a.value).map_err(AiError::Invalid));
        results.push(ProbeResult {
            name: p.name.clone(),
            needed_for: p.needed_for.clone(),
            ok: outcome.is_ok(),
            detail: match outcome {
                Ok(()) => "Passed".to_owned(),
                Err(e) => e.to_string(),
            },
            millis: started.elapsed().as_millis() as u64,
        });
    }
    let ok = results.iter().all(|r| r.ok);
    let failed: Vec<&str> = results
        .iter()
        .filter(|r| !r.ok)
        .map(|r| r.needed_for.as_str())
        .collect();
    let summary = if ok {
        format!(
            "{} handles everything {} needs.",
            settings.model,
            feature.name()
        )
    } else {
        format!(
            "{} can't reliably do: {}.",
            settings.model,
            failed.join("; ")
        )
    };
    CapabilityReport {
        provider: settings.kind.name().to_owned(),
        model: settings.model.clone(),
        results,
        ok,
        summary,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn validates_the_subset() {
        let schema = json!({
            "type": "object",
            "properties": {
                "action": {"type": "string", "enum": ["play", "pause"]},
                "volume": {"type": ["integer", "null"], "minimum": 0, "maximum": 100},
                "names": {"type": "array", "items": {"type": "string"}, "maxItems": 2},
            },
            "required": ["action", "volume", "names"],
            "additionalProperties": false,
        });
        assert!(
            validate(
                &schema,
                &json!({"action": "play", "volume": null, "names": []})
            )
            .is_ok()
        );
        assert!(
            validate(
                &schema,
                &json!({"action": "jump", "volume": null, "names": []})
            )
            .is_err()
        );
        assert!(
            validate(
                &schema,
                &json!({"action": "play", "volume": 101, "names": []})
            )
            .is_err()
        );
        assert!(validate(&schema, &json!({"action": "play", "names": []})).is_err());
        assert!(
            validate(
                &schema,
                &json!({"action": "play", "volume": 1, "names": [], "x": 1})
            )
            .is_err()
        );
        assert!(
            validate(
                &schema,
                &json!({"action": "play", "volume": 1, "names": ["a", "b", "c"]})
            )
            .is_err()
        );
    }
}
