//! Every number the AI layer uses, in one place. Each is a starting default; settings can
//! override any of them with a JSON object of the same shape (see [`AiConfig::with_overrides`]).

use serde::{Deserialize, Serialize};

use crate::provider::ProviderKind;

/// What one million tokens cost on a model, in US dollars. Editable in settings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Price {
    pub provider: ProviderKind,
    pub model: String,
    pub input_per_mtok: f64,
    pub output_per_mtok: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AiConfig {
    /// How long one request may take, connect to last byte.
    pub timeout_secs: u64,
    /// Output cap for a voice interpretation.
    pub voice_max_tokens: u32,
    /// Output cap for one album of Repair.
    pub repair_max_tokens: u32,
    /// Effort hint for providers that take one (Anthropic). Voice wants speed.
    pub voice_effort: String,
    pub repair_effort: String,
    /// How many candidate names from the library go with a voice request.
    pub voice_candidates: usize,
    /// Monthly spending cap across both features, US dollars. 0 means no cloud spending.
    pub monthly_budget_usd: f64,
    /// A Repair run over more albums than this shows a cost estimate first.
    pub estimate_above_albums: usize,
    /// Rough tokens one album of Repair sends and receives, for the estimate.
    pub repair_tokens_in_per_album: u32,
    pub repair_tokens_out_per_album: u32,
    /// How many entries the request log keeps.
    pub log_keep: usize,
    /// Per-model prices. Models missing here have an unknown cost, which the budget treats
    /// as `unknown_price_per_mtok` so a cap still means something.
    pub prices: Vec<Price>,
    pub unknown_price_per_mtok: f64,
    /// Model suggested when a provider is first chosen; always editable.
    pub suggested_models: Vec<(ProviderKind, String)>,
    /// Ask Anthropic to retry a declined request on its fallback model.
    pub anthropic_refusal_fallback: bool,
}

impl Default for AiConfig {
    fn default() -> Self {
        let price = |provider, model: &str, input, output| Price {
            provider,
            model: model.to_owned(),
            input_per_mtok: input,
            output_per_mtok: output,
        };
        AiConfig {
            timeout_secs: 60,
            voice_max_tokens: 4_000,
            repair_max_tokens: 16_000,
            voice_effort: "low".to_owned(),
            repair_effort: "medium".to_owned(),
            voice_candidates: 8,
            monthly_budget_usd: 5.0,
            estimate_above_albums: 20,
            repair_tokens_in_per_album: 3_000,
            repair_tokens_out_per_album: 1_500,
            log_keep: 2_000,
            prices: vec![
                price(ProviderKind::Anthropic, "claude-opus-5-5", 4.0, 20.0),
                price(ProviderKind::Anthropic, "claude-sonnet-5-5", 2.0, 10.0),
                price(ProviderKind::Anthropic, "claude-haiku-5-5", 0.10, 0.50),
            ],
            unknown_price_per_mtok: 10.0,
            suggested_models: vec![(ProviderKind::Anthropic, "claude-opus-5-5".to_owned())],
            anthropic_refusal_fallback: true,
        }
    }
}

impl AiConfig {
    /// The defaults with the fields present in `json` replaced.
    pub fn with_overrides(json: &serde_json::Value) -> Self {
        let mut base = serde_json::to_value(AiConfig::default()).unwrap_or_default();
        if let (Some(base), Some(over)) = (base.as_object_mut(), json.as_object()) {
            for (k, v) in over {
                base.insert(k.clone(), v.clone());
            }
        }
        serde_json::from_value(base).unwrap_or_default()
    }

    pub fn price(&self, provider: ProviderKind, model: &str) -> Option<&Price> {
        self.prices
            .iter()
            .find(|p| p.provider == provider && p.model == model)
    }

    /// The cost of a request in dollars. Local providers cost nothing.
    pub fn cost(
        &self,
        provider: ProviderKind,
        local: bool,
        model: &str,
        input: u64,
        output: u64,
    ) -> f64 {
        if local {
            return 0.0;
        }
        let (i, o) = match self.price(provider, model) {
            Some(p) => (p.input_per_mtok, p.output_per_mtok),
            None => (self.unknown_price_per_mtok, self.unknown_price_per_mtok),
        };
        (input as f64 * i + output as f64 * o) / 1_000_000.0
    }

    pub fn suggested_model(&self, provider: ProviderKind) -> Option<&str> {
        self.suggested_models
            .iter()
            .find(|(p, _)| *p == provider)
            .map(|(_, m)| m.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_replace_only_named_fields() {
        let c = AiConfig::with_overrides(&serde_json::json!({"monthly_budget_usd": 1.5}));
        assert_eq!(c.monthly_budget_usd, 1.5);
        assert_eq!(c.voice_candidates, AiConfig::default().voice_candidates);
    }

    #[test]
    fn cost_uses_prices_and_local_is_free() {
        let c = AiConfig::default();
        let opus = c.cost(
            ProviderKind::Anthropic,
            false,
            "claude-opus-5-5",
            1_000_000,
            100_000,
        );
        assert!((opus - 6.0).abs() < 1e-9);
        assert_eq!(
            c.cost(ProviderKind::Ollama, true, "llama", 10_000, 10_000),
            0.0
        );
        let unknown = c.cost(ProviderKind::OpenAi, false, "some-model", 1_000_000, 0);
        assert!((unknown - 10.0).abs() < 1e-9);
    }
}
