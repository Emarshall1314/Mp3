//! Sending requests. The real transport is a blocking HTTPS client; tests replay recorded
//! responses through [`Replay`] so they never touch the network.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use crate::adapters::HttpRequest;

pub trait Transport: Send + Sync {
    /// Posts the body and returns the status and response text. `Err` is a network failure.
    fn post(&self, req: &HttpRequest, timeout: Duration) -> Result<(u16, String), String>;
}

/// HTTPS with rustls (ring). Desktop checks certificates with the platform's verifier, so
/// corporate or proxy roots installed on the system work; Android uses the Mozilla roots.
#[derive(Debug, Default)]
pub struct Https;

impl Transport for Https {
    fn post(&self, req: &HttpRequest, timeout: Duration) -> Result<(u16, String), String> {
        let agent = agent(timeout);
        let mut builder = agent.post(&req.url);
        for (k, v) in &req.headers {
            builder = builder.header(k.as_str(), v.as_str());
        }
        let body = serde_json::to_vec(&req.body).map_err(|e| e.to_string())?;
        match builder.send(&body[..]) {
            Ok(mut resp) => {
                let status = resp.status().as_u16();
                let text = resp
                    .body_mut()
                    .with_config()
                    .limit(32 * 1024 * 1024)
                    .read_to_string()
                    .map_err(|e| e.to_string())?;
                Ok((status, text))
            }
            Err(e) => Err(network_message(&e)),
        }
    }
}

/// A GET for JSON, used by Repair's lookups. Sends a descriptive user agent.
pub fn get(url: &str, user_agent: &str, timeout: Duration) -> Result<(u16, String), String> {
    let agent = agent(timeout);
    match agent
        .get(url)
        .header("user-agent", user_agent)
        .header("accept", "application/json")
        .call()
    {
        Ok(mut resp) => {
            let status = resp.status().as_u16();
            let text = resp
                .body_mut()
                .with_config()
                .limit(32 * 1024 * 1024)
                .read_to_string()
                .map_err(|e| e.to_string())?;
            Ok((status, text))
        }
        Err(e) => Err(network_message(&e)),
    }
}

/// GET for bytes (artwork).
pub fn get_bytes(
    url: &str,
    user_agent: &str,
    timeout: Duration,
    limit: u64,
) -> Result<(u16, Vec<u8>), String> {
    let agent = agent(timeout);
    match agent.get(url).header("user-agent", user_agent).call() {
        Ok(mut resp) => {
            let status = resp.status().as_u16();
            let bytes = resp
                .body_mut()
                .with_config()
                .limit(limit)
                .read_to_vec()
                .map_err(|e| e.to_string())?;
            Ok((status, bytes))
        }
        Err(e) => Err(network_message(&e)),
    }
}

fn agent(timeout: Duration) -> ureq::Agent {
    use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
    // ring rather than aws-lc-rs: it cross-compiles to Android and Windows with no C
    // toolchain extras. Its lack of post-quantum key exchange is acceptable for API calls.
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    #[cfg(not(target_os = "android"))]
    let roots = RootCerts::PlatformVerifier;
    #[cfg(target_os = "android")]
    let roots = RootCerts::WebPki;
    let tls = TlsConfig::builder()
        .provider(TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(provider)
        .root_certs(roots)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(timeout))
        // Error statuses come back as responses so their bodies can be read.
        .http_status_as_error(false)
        .build()
        .new_agent()
}

fn network_message(e: &ureq::Error) -> String {
    match e {
        ureq::Error::Timeout(_) => "The request timed out".to_owned(),
        ureq::Error::HostNotFound => "The server couldn't be found (offline?)".to_owned(),
        ureq::Error::Io(io) => format!("Couldn't connect: {io}"),
        other => format!("Couldn't connect: {other}"),
    }
}

/// Replays recorded responses in order and remembers what was sent, minus secret headers.
#[derive(Debug, Default, Clone)]
pub struct Replay {
    inner: Arc<Mutex<ReplayState>>,
}

#[derive(Debug, Default)]
struct ReplayState {
    replies: VecDeque<Result<(u16, String), String>>,
    sent: Vec<HttpRequest>,
}

impl Replay {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&self, status: u16, body: impl Into<String>) {
        self.lock().replies.push_back(Ok((status, body.into())));
    }

    pub fn push_network_error(&self, msg: &str) {
        self.lock().replies.push_back(Err(msg.to_owned()));
    }

    /// Requests sent so far, with key headers replaced by `<secret>`.
    pub fn sent(&self) -> Vec<HttpRequest> {
        self.lock().sent.clone()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ReplayState> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

pub fn redact(req: &HttpRequest) -> HttpRequest {
    let mut r = req.clone();
    for (k, v) in &mut r.headers {
        let k = k.to_ascii_lowercase();
        if k == "authorization" || k == "x-api-key" || k == "x-goog-api-key" {
            *v = "<secret>".to_owned();
        }
    }
    r
}

impl Transport for Replay {
    fn post(&self, req: &HttpRequest, _timeout: Duration) -> Result<(u16, String), String> {
        let mut state = self.lock();
        state.sent.push(redact(req));
        state
            .replies
            .pop_front()
            .unwrap_or_else(|| Err("no recorded response left".to_owned()))
    }
}
