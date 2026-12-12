//! Providers, per-feature modes, and which provider a request actually goes to.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    Anthropic,
    OpenAi,
    Gemini,
    /// Any server speaking OpenAI's chat completions API: OpenRouter, Mistral, LM Studio…
    OpenAiCompatible,
    /// Ollama's OpenAI-compatible endpoint on this machine or the local network.
    Ollama,
}

impl ProviderKind {
    pub const ALL: [ProviderKind; 5] = [
        ProviderKind::Anthropic,
        ProviderKind::OpenAi,
        ProviderKind::Gemini,
        ProviderKind::OpenAiCompatible,
        ProviderKind::Ollama,
    ];

    pub fn name(self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "Anthropic",
            ProviderKind::OpenAi => "OpenAI",
            ProviderKind::Gemini => "Google Gemini",
            ProviderKind::OpenAiCompatible => "OpenAI-compatible",
            ProviderKind::Ollama => "Ollama",
        }
    }

    pub fn default_base(self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "https://api.anthropic.com",
            ProviderKind::OpenAi => "https://api.openai.com/v1",
            ProviderKind::Gemini => "https://generativelanguage.googleapis.com",
            ProviderKind::OpenAiCompatible => "http://localhost:1234/v1",
            ProviderKind::Ollama => "http://localhost:11434/v1",
        }
    }

    /// The key-store name for this provider's API key.
    pub fn key_name(self) -> &'static str {
        match self {
            ProviderKind::Anthropic => "anthropic",
            ProviderKind::OpenAi => "openai",
            ProviderKind::Gemini => "gemini",
            ProviderKind::OpenAiCompatible => "openai-compatible",
            ProviderKind::Ollama => "ollama",
        }
    }
}

/// One provider and model, as chosen in settings.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderSettings {
    pub kind: ProviderKind,
    pub model: String,
    /// Overrides the provider's usual address (required in practice for OpenAI-compatible).
    #[serde(default)]
    pub base_url: Option<String>,
}

impl ProviderSettings {
    pub fn base(&self) -> String {
        self.base_url
            .as_deref()
            .filter(|b| !b.trim().is_empty())
            .unwrap_or(self.kind.default_base())
            .trim_end_matches('/')
            .to_owned()
    }

    /// The host name requests go to, for the log and the "what is sent" summary.
    pub fn host(&self) -> String {
        host_of(&self.base())
    }

    /// Whether the server runs on this device or the local network, so nothing leaves home.
    pub fn is_local(&self) -> bool {
        is_local_host(&self.host())
    }

    /// Whether requests need an API key. Local servers usually don't.
    pub fn needs_key(&self) -> bool {
        !self.is_local()
    }
}

pub fn host_of(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |(_, r)| r);
    let authority = rest.split('/').next().unwrap_or("");
    let authority = authority.rsplit_once('@').map_or(authority, |(_, h)| h);
    if let Some(v6) = authority.strip_prefix('[') {
        return v6.split(']').next().unwrap_or("").to_ascii_lowercase();
    }
    authority
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase()
}

/// Loopback, private IPv4 ranges, link-local, `.local` names and single-label names.
pub fn is_local_host(host: &str) -> bool {
    if host == "localhost" || host.ends_with(".local") || host.ends_with(".lan") || host == "::1" {
        return true;
    }
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        return ip.is_loopback() || ip.is_private() || ip.is_link_local();
    }
    if let Ok(ip) = host.parse::<std::net::Ipv6Addr>() {
        return ip.is_loopback() || (ip.segments()[0] & 0xfe00) == 0xfc00;
    }
    !host.is_empty() && !host.contains('.')
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Feature {
    Voice,
    Repair,
}

impl Feature {
    pub fn name(self) -> &'static str {
        match self {
            Feature::Voice => "Voice",
            Feature::Repair => "Repair",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Mode {
    Off,
    /// On the device or a server on the local network only.
    Local,
    /// A cloud model may be used; falls back to local until a key is added.
    #[default]
    Cloud,
}

/// One feature's AI settings.
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct FeatureAi {
    pub mode: Mode,
    pub cloud: Option<ProviderSettings>,
    pub local: Option<ProviderSettings>,
}

/// Where a request would go right now, and why, for settings to show.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase", tag = "kind")]
pub enum Route {
    /// AI is off or nothing usable is set up; the non-AI paths still work.
    None { reason: String },
    Provider {
        settings: ProviderSettings,
        local: bool,
    },
}

impl FeatureAi {
    /// Picks the provider for a request. `has_key` says whether a key is stored for a kind.
    pub fn route(&self, has_key: impl Fn(ProviderKind) -> bool) -> Route {
        let usable_local = self
            .local
            .as_ref()
            .filter(|p| !p.model.trim().is_empty() && (p.is_local() || has_key(p.kind)));
        let local = || match usable_local {
            Some(p) => Route::Provider {
                settings: p.clone(),
                local: p.is_local(),
            },
            None => Route::None {
                reason: "No local model is set up".to_owned(),
            },
        };
        match self.mode {
            Mode::Off => Route::None {
                reason: "AI is off".to_owned(),
            },
            Mode::Local => match usable_local {
                Some(p) if p.is_local() => local(),
                Some(_) => Route::None {
                    reason: "The local model's address isn't on this device or network".to_owned(),
                },
                None => local(),
            },
            Mode::Cloud => match &self.cloud {
                // Without an address an OpenAI-compatible service would mean LM Studio on this
                // computer: never what "cloud" meant.
                Some(p)
                    if p.kind == ProviderKind::OpenAiCompatible
                        && p.base_url.as_deref().is_none_or(|b| b.trim().is_empty()) =>
                {
                    Route::None {
                        reason:
                            "Add the service's address (DeepSeek's is https://api.deepseek.com)"
                                .to_owned(),
                    }
                }
                Some(p) if !p.model.trim().is_empty() && (!p.needs_key() || has_key(p.kind)) => {
                    Route::Provider {
                        settings: p.clone(),
                        local: p.is_local(),
                    }
                }
                _ => match local() {
                    Route::None { .. } => Route::None {
                        reason: "Add an API key, or set up a local model".to_owned(),
                    },
                    r => r,
                },
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(kind: ProviderKind, base: Option<&str>) -> ProviderSettings {
        ProviderSettings {
            kind,
            model: "m".to_owned(),
            base_url: base.map(str::to_owned),
        }
    }

    #[test]
    fn hosts_and_locality() {
        assert_eq!(host_of("https://api.anthropic.com/v1"), "api.anthropic.com");
        assert_eq!(host_of("http://user@192.168.1.4:1234/v1"), "192.168.1.4");
        assert!(p(ProviderKind::Ollama, None).is_local());
        assert!(
            p(
                ProviderKind::OpenAiCompatible,
                Some("http://10.0.0.2:8080/v1")
            )
            .is_local()
        );
        assert!(p(ProviderKind::OpenAiCompatible, Some("http://studio:1234")).is_local());
        assert!(
            !p(
                ProviderKind::OpenAiCompatible,
                Some("https://openrouter.ai/api/v1")
            )
            .is_local()
        );
        assert!(!p(ProviderKind::Anthropic, None).is_local());
    }

    #[test]
    fn cloud_falls_back_to_local_until_a_key_exists() {
        let ai = FeatureAi {
            mode: Mode::Cloud,
            cloud: Some(p(ProviderKind::Anthropic, None)),
            local: Some(p(ProviderKind::Ollama, None)),
        };
        match ai.route(|_| false) {
            Route::Provider { settings, local } => {
                assert_eq!(settings.kind, ProviderKind::Ollama);
                assert!(local);
            }
            r => panic!("{r:?}"),
        }
        match ai.route(|k| k == ProviderKind::Anthropic) {
            Route::Provider { settings, .. } => assert_eq!(settings.kind, ProviderKind::Anthropic),
            r => panic!("{r:?}"),
        }
        let off = FeatureAi {
            mode: Mode::Off,
            ..ai.clone()
        };
        assert!(matches!(off.route(|_| true), Route::None { .. }));
        let local_only = FeatureAi {
            mode: Mode::Local,
            local: Some(p(
                ProviderKind::OpenAiCompatible,
                Some("https://openrouter.ai/api/v1"),
            )),
            ..ai
        };
        assert!(matches!(local_only.route(|_| true), Route::None { .. }));
    }
}
