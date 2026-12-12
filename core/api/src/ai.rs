//! The AI layer's settings, keys, log and capability check, as the UI sees them.

use std::sync::{Arc, PoisonError};

use cadenza_ai::capability::{CapabilityReport, check_model};
use cadenza_ai::{
    Ai, AiSettings, Estimate, Feature, LogEntry, ProviderKind, ProviderSettings, Route,
};
use serde::Serialize;

use crate::{Cadenza, Error, Result};

/// Everything the Settings → AI page shows.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AiOverview {
    pub settings: AiSettings,
    pub voice_route: Route,
    pub repair_route: Route,
    /// Providers with a key stored.
    pub keys: Vec<ProviderKind>,
    /// Where keys are kept ("the system keychain", "a private file…").
    pub key_storage: String,
    pub spent_this_month: f64,
    pub budget: f64,
    pub config: cadenza_ai::AiConfig,
    /// A model suggested for each provider, when one is known.
    pub suggested: Vec<(ProviderKind, String)>,
    /// Plain sentences: what each feature sends, and where.
    pub what_is_sent: Vec<String>,
}

pub(crate) fn open(data_dir: &std::path::Path, settings: AiSettings) -> Arc<Ai> {
    Arc::new(Ai::new(
        data_dir,
        settings,
        cadenza_ai::secrets::default_store(data_dir),
        Box::new(cadenza_ai::Https),
    ))
}

fn describe(route: &Route, feature: Feature) -> String {
    let what = match feature {
        Feature::Voice => {
            "the words you said and up to 8 matching names from your library (never audio or history)"
        }
        Feature::Repair => {
            "one album at a time: its tags, file names, durations and folder name (never audio)"
        }
    };
    match route {
        Route::None { reason } => format!("{}: nothing is sent ({reason}).", feature.name()),
        Route::Provider {
            settings,
            local: true,
        } => format!(
            "{}: {what} goes to {} on {}, which is on this device or network.",
            feature.name(),
            settings.model,
            settings.host()
        ),
        Route::Provider {
            settings,
            local: false,
        } => format!(
            "{}: {what} goes to {} ({}) at {}.",
            feature.name(),
            settings.kind.name(),
            settings.model,
            settings.host()
        ),
    }
}

impl Cadenza {
    pub(crate) fn ai(&self) -> Arc<Ai> {
        Arc::clone(&self.ai.read().unwrap_or_else(PoisonError::into_inner))
    }

    /// Replaces the AI layer (tests use one with recorded responses).
    pub fn replace_ai(&self, ai: Ai) {
        ai.set_settings(self.settings().ai);
        *self.ai.write().unwrap_or_else(PoisonError::into_inner) = Arc::new(ai);
    }

    pub fn ai_overview(&self) -> AiOverview {
        let ai = self.ai();
        let config = ai.config();
        let voice_route = ai.route(Feature::Voice);
        let repair_route = ai.route(Feature::Repair);
        AiOverview {
            settings: ai.settings(),
            what_is_sent: vec![
                describe(&voice_route, Feature::Voice),
                describe(&repair_route, Feature::Repair),
            ],
            voice_route,
            repair_route,
            keys: ProviderKind::ALL
                .into_iter()
                .filter(|k| ai.has_key(*k))
                .collect(),
            key_storage: ai.secrets().describe().to_owned(),
            spent_this_month: ai.spent_this_month(),
            budget: config.monthly_budget_usd,
            suggested: config.suggested_models.clone(),
            config,
        }
    }

    pub fn set_ai_settings(&self, ai_settings: AiSettings) -> Result<AiOverview> {
        let mut settings = self.settings();
        settings.ai = ai_settings.clone();
        self.settings.save(&settings)?;
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        self.ai().set_settings(ai_settings);
        Ok(self.ai_overview())
    }

    /// Stores (or with `None` removes) a provider's API key. The key never comes back out.
    pub fn set_ai_key(&self, provider: ProviderKind, key: Option<&str>) -> Result<AiOverview> {
        let ai = self.ai();
        match key.map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) => ai.secrets().set(provider.key_name(), k),
            None => ai.secrets().delete(provider.key_name()),
        }
        .map_err(Error::Other)?;
        Ok(self.ai_overview())
    }

    pub fn ai_log(&self) -> Vec<LogEntry> {
        let mut log = self.ai().log();
        log.reverse();
        log
    }

    pub fn clear_ai_log(&self) {
        self.ai().clear_log();
    }

    pub fn clear_ai_cache(&self) {
        self.ai().clear_cache();
    }

    pub fn ai_estimate(&self, feature: Feature, requests: u64) -> Estimate {
        let ai = self.ai();
        let cfg = ai.config();
        let (tin, tout) = match feature {
            Feature::Voice => (1_500, 300),
            Feature::Repair => (
                u64::from(cfg.repair_tokens_in_per_album),
                u64::from(cfg.repair_tokens_out_per_album),
            ),
        };
        ai.estimate(feature, requests, tin, tout)
    }

    /// Runs the capability check for a feature on a provider and model (blocking: seconds).
    pub fn ai_check(&self, feature: Feature, provider: ProviderSettings) -> CapabilityReport {
        let ai = self.ai();
        let cfg = ai.config();
        let probes = match feature {
            Feature::Voice => cadenza_voice::ai::probes(&cfg),
            Feature::Repair => {
                return CapabilityReport {
                    provider: provider.kind.name().to_owned(),
                    model: provider.model,
                    results: Vec::new(),
                    ok: false,
                    summary: "Repair's checks arrive with Repair".to_owned(),
                };
            }
        };
        check_model(&ai, feature, &provider, &probes)
    }
}
