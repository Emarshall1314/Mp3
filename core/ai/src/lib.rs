//! The shared AI layer behind voice and Repair.
//!
//! - Per-feature modes (Off, Local only, Cloud allowed) and the provider each feature uses.
//! - One adapter interface over Anthropic, OpenAI, Gemini, OpenAI-compatible servers and
//!   Ollama, always asking for one structured answer through tool calling.
//! - A local log of every request, a monthly budget cap, cost estimates and cached answers.
//! - API keys in the OS keychain, or a private file where there is none.
//!
//! Nothing here knows about music; callers describe what they send in a plain sentence that
//! goes in the log.

pub mod adapters;
pub mod capability;
pub mod config;
pub mod provider;
pub mod secrets;
pub mod transport;

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError, RwLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::Value;

pub use adapters::{Ask, ParseError, ToolSpec, Usage};
pub use config::{AiConfig, Price};
pub use provider::{Feature, FeatureAi, Mode, ProviderKind, ProviderSettings, Route};
pub use secrets::SecretStore;
pub use transport::{Https, Replay, Transport};

/// Both features' settings, stored by the app's settings.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AiSettings {
    pub voice: FeatureAi,
    pub repair: FeatureAi,
    /// Overrides for [`AiConfig`] (budget, prices, caps…).
    pub config: Value,
    /// Whether API keys travel to this user's other devices with sync.
    pub sync_keys: bool,
}

impl AiSettings {
    pub fn feature(&self, f: Feature) -> &FeatureAi {
        match f {
            Feature::Voice => &self.voice,
            Feature::Repair => &self.repair,
        }
    }
}

/// One request, as the log keeps it. Never holds a key.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LogEntry {
    /// Unix seconds.
    pub at: u64,
    pub feature: Feature,
    pub provider: ProviderKind,
    pub model: String,
    pub host: String,
    pub local: bool,
    /// Plain words: what was sent.
    pub summary: String,
    /// The text sent, exactly (the instructions are the same every time and left out).
    pub sent: String,
    pub input_tokens: u64,
    pub output_tokens: u64,
    pub cost_usd: f64,
    pub ok: bool,
    #[serde(default)]
    pub error: Option<String>,
    #[serde(default)]
    pub cached: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    pub value: Value,
    pub usage: Usage,
    pub provider: ProviderKind,
    pub model: String,
    pub cost_usd: f64,
    pub cached: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum AiError {
    /// No AI for this feature right now; the reason is for the user.
    Unavailable(String),
    /// The month's budget is spent.
    Budget {
        spent: f64,
        cap: f64,
    },
    Network(String),
    Answer(ParseError),
    /// The answer didn't fit the schema.
    Invalid(String),
}

impl std::fmt::Display for AiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AiError::Unavailable(why) => write!(f, "{why}"),
            AiError::Budget { spent, cap } => write!(
                f,
                "This month's AI budget is used up (${spent:.2} of ${cap:.2}); raise it in settings"
            ),
            AiError::Network(e) => write!(f, "{e}"),
            AiError::Answer(e) => write!(f, "{e}"),
            AiError::Invalid(e) => write!(f, "The answer didn't fit: {e}"),
        }
    }
}

impl std::error::Error for AiError {}

/// What a request would cost and whether the budget allows it.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Estimate {
    pub cost_usd: f64,
    pub spent_usd: f64,
    pub budget_usd: f64,
    pub within_budget: bool,
    /// False when the model has no price set, so the figure uses the fallback price.
    pub price_known: bool,
    pub local: bool,
}

pub struct Ai {
    dir: PathBuf,
    settings: RwLock<AiSettings>,
    secrets: Box<dyn SecretStore>,
    transport: Box<dyn Transport>,
    log_lock: Mutex<()>,
}

impl std::fmt::Debug for Ai {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Ai")
            .field("dir", &self.dir)
            .finish_non_exhaustive()
    }
}

impl Ai {
    /// The log and cache live in `dir`.
    pub fn new(
        dir: &Path,
        settings: AiSettings,
        secrets: Box<dyn SecretStore>,
        transport: Box<dyn Transport>,
    ) -> Self {
        Ai {
            dir: dir.to_owned(),
            settings: RwLock::new(settings),
            secrets,
            transport,
            log_lock: Mutex::new(()),
        }
    }

    pub fn settings(&self) -> AiSettings {
        self.settings
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    pub fn set_settings(&self, s: AiSettings) {
        *self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner) = s;
    }

    pub fn config(&self) -> AiConfig {
        AiConfig::with_overrides(&self.settings().config)
    }

    pub fn secrets(&self) -> &dyn SecretStore {
        self.secrets.as_ref()
    }

    pub fn has_key(&self, kind: ProviderKind) -> bool {
        self.secrets.has(kind.key_name())
    }

    pub fn route(&self, feature: Feature) -> Route {
        self.settings().feature(feature).route(|k| self.has_key(k))
    }

    /// Whether this feature can use AI right now.
    pub fn available(&self, feature: Feature) -> bool {
        matches!(self.route(feature), Route::Provider { .. })
    }

    /// Spending so far this calendar month (UTC), from the log.
    pub fn spent_this_month(&self) -> f64 {
        let month = year_month(now());
        self.log()
            .iter()
            .filter(|e| year_month(e.at) == month)
            .map(|e| e.cost_usd)
            .sum()
    }

    /// The cost of `requests` requests of the given size on the feature's current provider.
    pub fn estimate(
        &self,
        feature: Feature,
        requests: u64,
        tokens_in: u64,
        tokens_out: u64,
    ) -> Estimate {
        let cfg = self.config();
        let spent = self.spent_this_month();
        let (cost, known, local) = match self.route(feature) {
            Route::Provider { settings, local } => (
                cfg.cost(
                    settings.kind,
                    local,
                    &settings.model,
                    tokens_in * requests,
                    tokens_out * requests,
                ),
                local || cfg.price(settings.kind, &settings.model).is_some(),
                local,
            ),
            Route::None { .. } => (0.0, true, true),
        };
        Estimate {
            cost_usd: cost,
            spent_usd: spent,
            budget_usd: cfg.monthly_budget_usd,
            within_budget: local || spent + cost <= cfg.monthly_budget_usd,
            price_known: known,
            local,
        }
    }

    /// Sends one request on the feature's provider and returns its structured answer.
    /// With `cache`, an identical earlier request is answered from disk without sending.
    pub fn ask(
        &self,
        feature: Feature,
        ask: &Ask,
        summary: &str,
        cache: bool,
    ) -> Result<Answer, AiError> {
        let (settings, local) = match self.route(feature) {
            Route::Provider { settings, local } => (settings, local),
            Route::None { reason } => return Err(AiError::Unavailable(reason)),
        };
        self.ask_with(feature, &settings, local, ask, summary, cache)
    }

    /// As [`Ai::ask`], on a given provider (the capability check uses this).
    pub fn ask_with(
        &self,
        feature: Feature,
        settings: &ProviderSettings,
        local: bool,
        ask: &Ask,
        summary: &str,
        cache: bool,
    ) -> Result<Answer, AiError> {
        let cfg = self.config();
        let key_hash = cache_key(feature, settings, ask);
        if cache && let Some(hit) = self.cached(&key_hash) {
            return Ok(Answer {
                cached: true,
                ..hit
            });
        }
        if !local {
            let spent = self.spent_this_month();
            let input_guess = ((ask.system.len() + ask.user.len()) / 4) as u64;
            let guess = cfg.cost(settings.kind, false, &settings.model, input_guess, 0);
            if spent + guess > cfg.monthly_budget_usd {
                return Err(AiError::Budget {
                    spent,
                    cap: cfg.monthly_budget_usd,
                });
            }
        }
        let key = if settings.needs_key() || self.has_key(settings.kind) {
            self.secrets.get(settings.kind.key_name())
        } else {
            None
        };
        if settings.needs_key() && key.is_none() {
            return Err(AiError::Unavailable(format!(
                "No API key for {}",
                settings.kind.name()
            )));
        }
        let req = adapters::build(settings, key.as_deref(), ask);
        let mut entry = LogEntry {
            at: now(),
            feature,
            provider: settings.kind,
            model: settings.model.clone(),
            host: settings.host(),
            local,
            summary: summary.to_owned(),
            sent: ask.user.clone(),
            input_tokens: 0,
            output_tokens: 0,
            cost_usd: 0.0,
            ok: false,
            error: None,
            cached: false,
        };
        let timeout = Duration::from_secs(cfg.timeout_secs);
        let openai_style = !matches!(
            settings.kind,
            ProviderKind::Anthropic | ProviderKind::Gemini
        );
        let result = self
            .transport
            .post(&req, timeout)
            .and_then(|(status, body)| {
                if openai_style && adapters::tool_choice_refused(status, &body) {
                    self.transport
                        .post(&adapters::with_auto_tool_choice(&req), timeout)
                } else {
                    Ok((status, body))
                }
            })
            .map_err(AiError::Network)
            .and_then(|(status, body)| {
                adapters::parse(settings.kind, status, &body, &ask.tool.name)
                    .map_err(AiError::Answer)
            })
            .and_then(|(value, usage)| {
                capability::validate(&ask.tool.schema, &value)
                    .map(|()| (value, usage))
                    .map_err(AiError::Invalid)
            });
        match result {
            Ok((value, usage)) => {
                let cost = cfg.cost(
                    settings.kind,
                    local,
                    &settings.model,
                    usage.input,
                    usage.output,
                );
                entry.input_tokens = usage.input;
                entry.output_tokens = usage.output;
                entry.cost_usd = cost;
                entry.ok = true;
                self.append_log(&entry, cfg.log_keep);
                let answer = Answer {
                    value,
                    usage,
                    provider: settings.kind,
                    model: settings.model.clone(),
                    cost_usd: cost,
                    cached: false,
                };
                if cache {
                    self.store_cache(&key_hash, &answer);
                }
                Ok(answer)
            }
            Err(e) => {
                entry.error = Some(e.to_string());
                self.append_log(&entry, cfg.log_keep);
                Err(e)
            }
        }
    }

    /// The request log, oldest first.
    pub fn log(&self) -> Vec<LogEntry> {
        let _g = self.log_lock.lock().unwrap_or_else(PoisonError::into_inner);
        read_log(&self.log_path())
    }

    pub fn clear_log(&self) {
        let _g = self.log_lock.lock().unwrap_or_else(PoisonError::into_inner);
        let _ = std::fs::remove_file(self.log_path());
    }

    pub fn clear_cache(&self) {
        let _ = std::fs::remove_dir_all(self.dir.join("ai-cache"));
    }

    fn log_path(&self) -> PathBuf {
        self.dir.join("ai-log.jsonl")
    }

    fn append_log(&self, entry: &LogEntry, keep: usize) {
        let _g = self.log_lock.lock().unwrap_or_else(PoisonError::into_inner);
        let path = self.log_path();
        let _ = std::fs::create_dir_all(&self.dir);
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&path)
            && let Ok(line) = serde_json::to_string(entry)
        {
            let _ = writeln!(f, "{line}");
        }
        let entries = read_log(&path);
        if entries.len() > keep.max(1) * 2 {
            let tail = &entries[entries.len() - keep.max(1)..];
            let text: String = tail
                .iter()
                .filter_map(|e| serde_json::to_string(e).ok())
                .map(|l| l + "\n")
                .collect();
            let tmp = path.with_extension("tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(tmp, path);
            }
        }
    }

    fn cached(&self, key: &str) -> Option<Answer> {
        let bytes = std::fs::read(self.dir.join("ai-cache").join(format!("{key}.json"))).ok()?;
        let c: CachedAnswer = serde_json::from_slice(&bytes).ok()?;
        Some(Answer {
            value: c.value,
            usage: c.usage,
            provider: c.provider,
            model: c.model,
            cost_usd: 0.0,
            cached: true,
        })
    }

    fn store_cache(&self, key: &str, a: &Answer) {
        let dir = self.dir.join("ai-cache");
        let _ = std::fs::create_dir_all(&dir);
        let c = CachedAnswer {
            value: a.value.clone(),
            usage: a.usage,
            provider: a.provider,
            model: a.model.clone(),
        };
        if let Ok(bytes) = serde_json::to_vec(&c) {
            let _ = std::fs::write(dir.join(format!("{key}.json")), bytes);
        }
    }
}

#[derive(Serialize, Deserialize)]
struct CachedAnswer {
    value: Value,
    usage: Usage,
    provider: ProviderKind,
    model: String,
}

fn cache_key(feature: Feature, p: &ProviderSettings, ask: &Ask) -> String {
    let mut h = blake3::Hasher::new();
    for part in [
        feature.name(),
        p.kind.key_name(),
        &p.model,
        &p.base(),
        &ask.tool.name,
        &ask.tool.schema.to_string(),
        &ask.system,
        &ask.user,
    ] {
        h.update(part.as_bytes());
        h.update(&[0]);
    }
    h.finalize().to_hex()[..32].to_owned()
}

fn read_log(path: &Path) -> Vec<LogEntry> {
    let Ok(f) = std::fs::File::open(path) else {
        return Vec::new();
    };
    std::io::BufReader::new(f)
        .lines()
        .map_while(Result::ok)
        .filter_map(|l| serde_json::from_str(&l).ok())
        .collect()
}

pub fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// (year, month) in UTC for unix seconds.
pub fn year_month(secs: u64) -> (i64, u32) {
    let days = (secs / 86_400) as i64;
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months() {
        assert_eq!(year_month(0), (1970, 1));
        assert_eq!(year_month(1_796_342_400), (2026, 12)); // 2026-12-04
        assert_eq!(year_month(951_782_400), (2000, 2)); // 2000-02-29
    }
}
