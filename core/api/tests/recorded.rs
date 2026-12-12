//! Real answers from the services Voice and Repair use, recorded once and replayed in every test
//! run (tests never use the network).
//!
//! - `record_fixtures` (ignored; run by `cargo xtask record-fixtures`) makes the real requests and
//!   writes `core/repair/tests/fixtures/recorded-*.json`.
//! - The other tests replay whatever recordings exist: each AI provider's answers must pass the
//!   same capability probes the app runs, and each MusicBrainz release must parse, score as a
//!   match for an album built from it with sloppy tags, and propose grounded values.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};
use std::time::Duration;

use cadenza_ai::adapters::HttpRequest;
use cadenza_ai::capability::check_model;
use cadenza_ai::secrets::{MemoryStore, SecretStore};
use cadenza_ai::{Ai, AiSettings, Feature, ProviderKind, ProviderSettings, Replay, Transport};
use cadenza_repair::musicbrainz::{self, Release, Verdict};
use cadenza_repair::{Album, Confidence, Track};
use serde::{Deserialize, Serialize};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../repair/tests/fixtures")
}

/// One provider's recorded answers to one feature's probes, in the order asked.
#[derive(Debug, Serialize, Deserialize)]
struct AiRecording {
    provider: ProviderKind,
    model: String,
    feature: Feature,
    recorded_on: String,
    answers: Vec<(u16, String)>,
}

fn probes(ai: &Ai, feature: Feature) -> Vec<cadenza_ai::capability::Probe> {
    let cfg = ai.config();
    match feature {
        Feature::Voice => cadenza_voice::ai::probes(&cfg),
        Feature::Repair => cadenza_repair::ai::probes(&cfg),
    }
}

fn recordings(prefix: &str) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(fixtures())
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with(prefix) && n.ends_with(".json"))
        })
        .collect();
    out.sort();
    out
}

#[test]
fn recorded_ai_answers_pass_the_probes() {
    let files = recordings("recorded-ai-");
    if files.is_empty() {
        eprintln!("no recorded AI answers yet (cargo xtask record-fixtures)");
    }
    for path in files {
        let rec: AiRecording = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        let replay = Replay::new();
        for (status, body) in &rec.answers {
            replay.push(*status, body.clone());
        }
        let secrets = MemoryStore::default();
        secrets.set(rec.provider.key_name(), "k").unwrap();
        let tmp = tempfile::tempdir().unwrap();
        let ai = Ai::new(
            tmp.path(),
            AiSettings::default(),
            Box::new(secrets),
            Box::new(replay),
        );
        let settings = ProviderSettings {
            kind: rec.provider,
            model: rec.model.clone(),
            base_url: None,
        };
        let report = check_model(&ai, rec.feature, &settings, &probes(&ai, rec.feature));
        for r in &report.results {
            assert!(r.ok, "{}: {} failed: {}", path.display(), r.name, r.detail);
        }
    }
}

/// An album as a careless tagger would leave this release: lower-case titles, no album artist,
/// no ids, the right lengths.
fn sloppy(release: &Release) -> Album {
    let tracks = release
        .tracks()
        .enumerate()
        .map(|(i, (disc, t))| {
            let mut fields = std::collections::BTreeMap::new();
            fields.insert("title".to_owned(), vec![t.title.to_lowercase()]);
            fields.insert("album".to_owned(), vec![release.title.to_lowercase()]);
            fields.insert(
                "artist".to_owned(),
                vec![musicbrainz::credit_text(&release.artist_credit)],
            );
            fields.insert("tracknumber".to_owned(), vec![t.position.to_string()]);
            fields.insert("discnumber".to_owned(), vec![disc.to_string()]);
            Track {
                id: i as i64 + 1,
                file_name: format!("{:02} {}.flac", t.position, t.title),
                fields,
                duration_ms: t.length.unwrap_or(180_000),
                art: None,
            }
        })
        .collect();
    Album {
        id: 1,
        folder: release.title.clone(),
        tracks,
    }
}

#[test]
fn recorded_musicbrainz_releases_parse_and_match() {
    let files = recordings("recorded-mb-release-");
    if files.is_empty() {
        eprintln!("no recorded MusicBrainz releases yet (cargo xtask record-fixtures)");
    }
    for path in files {
        let body = std::fs::read_to_string(&path).unwrap();
        let release =
            musicbrainz::parse_release(&body).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(release.total_tracks() > 0, "{}", path.display());
        let album = sloppy(&release);
        match musicbrainz::decide(&album, vec![release.clone()]) {
            Verdict::Match { score, .. } => assert!(score >= 0.9, "{}: {score}", path.display()),
            other => panic!("{}: {other:?}", path.display()),
        }
        let f = musicbrainz::propose(&album, &release, Confidence::High).unwrap();
        // Where MusicBrainz names a composer, it's proposed (classical conventions).
        let has_composer = release.tracks().any(|(_, m)| {
            m.recording
                .as_ref()
                .is_some_and(|r| !r.composers().is_empty())
        });
        if has_composer {
            assert!(
                f.changes.iter().any(|c| c.field == "composer"),
                "{}: no composer proposed",
                path.display()
            );
        }
        // Every proposed value is the release's: titles back to how MusicBrainz writes them.
        for (t, (_, m)) in album.tracks.iter().zip(release.tracks()) {
            let title = f
                .changes
                .iter()
                .find(|c| c.track_id == t.id && c.field == "title")
                .map(|c| c.after[0].clone());
            if t.fields["title"][0] != m.title {
                assert_eq!(
                    title.as_deref(),
                    Some(m.title.as_str()),
                    "{}",
                    path.display()
                );
            }
        }
    }
}

/// Posts for real and keeps every answer.
struct Recording {
    inner: cadenza_ai::Https,
    answers: std::sync::Mutex<Vec<(u16, String)>>,
}

impl Transport for Recording {
    fn post(&self, req: &HttpRequest, timeout: Duration) -> Result<(u16, String), String> {
        let got = self.inner.post(req, timeout)?;
        self.answers.lock().unwrap().push(got.clone());
        Ok(got)
    }
}

/// Keeps a provider's key for one recording, from the app's key store; if it has none, a
/// stand-in, for environments whose network proxy adds the real key to the request.
struct OneKey(Option<String>);

impl SecretStore for OneKey {
    fn get(&self, _name: &str) -> Option<String> {
        Some(
            self.0
                .clone()
                .unwrap_or_else(|| "injected-by-proxy".to_owned()),
        )
    }
    fn set(&self, _: &str, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn delete(&self, _: &str) -> Result<(), String> {
        Ok(())
    }
    fn describe(&self) -> &'static str {
        "recording"
    }
}

fn today() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs()
        / 86_400;
    // Civil date from days since 1970-01-01 (Howard Hinnant's algorithm).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

fn encode(s: &str) -> String {
    s.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

/// `CADENZA_RECORD_AI`: "anthropic=claude-opus-5-5,gemini=gemini-2.5-pro" (provider=model).
/// `CADENZA_RECORD_MB`: "Album|Artist;Album|Artist" to search for and look up (default: a few
/// well-known albums, one of them classical for the composer relationships).
/// `CADENZA_KEYS_DIR`: the Cadenza data folder whose key store holds the AI keys (optional).
/// `CADENZA_MB_CONTACT`: contact for MusicBrainz's user agent (optional).
#[test]
#[ignore = "makes real requests; run with cargo xtask record-fixtures"]
fn record_fixtures() {
    let out = fixtures();
    let keys = std::env::var("CADENZA_KEYS_DIR")
        .ok()
        .map(|d| cadenza_ai::secrets::default_store(Path::new(&d)));
    let mut failures = Vec::new();

    for spec in std::env::var("CADENZA_RECORD_AI")
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.trim().is_empty())
    {
        let (name, model) = spec.split_once('=').unwrap_or((spec, ""));
        let kind = ProviderKind::ALL
            .into_iter()
            .find(|k| k.key_name() == name.trim())
            .unwrap_or_else(|| panic!("unknown provider {name}"));
        for feature in [Feature::Voice, Feature::Repair] {
            let transport = std::sync::Arc::new(Recording {
                inner: cadenza_ai::Https,
                answers: Default::default(),
            });
            let tmp = tempfile::tempdir().unwrap();
            let key = keys.as_ref().and_then(|k| k.get(kind.key_name()));
            let ai = Ai::new(
                tmp.path(),
                AiSettings::default(),
                Box::new(OneKey(key)),
                Box::new(Shared(std::sync::Arc::clone(&transport))),
            );
            let settings = ProviderSettings {
                kind,
                model: model.trim().to_owned(),
                base_url: None,
            };
            let report = check_model(&ai, feature, &settings, &probes(&ai, feature));
            let bad: Vec<_> = report.results.iter().filter(|r| !r.ok).collect();
            if !bad.is_empty() {
                failures.push(format!("{name} {feature:?}: {bad:?}"));
                continue;
            }
            let rec = AiRecording {
                provider: kind,
                model: settings.model.clone(),
                feature,
                recorded_on: today(),
                answers: transport.answers.lock().unwrap().clone(),
            };
            let file = out.join(format!(
                "recorded-ai-{name}-{}.json",
                format!("{feature:?}").to_lowercase()
            ));
            std::fs::write(&file, serde_json::to_vec_pretty(&rec).unwrap()).unwrap();
            eprintln!("wrote {}", file.display());
        }
    }

    let albums = std::env::var("CADENZA_RECORD_MB").unwrap_or_else(|_| {
        "Kind of Blue|Miles Davis;OK Computer|Radiohead;The Four Seasons|Vivaldi".to_owned()
    });
    if albums.trim() != "none" {
        let contact = std::env::var("CADENZA_MB_CONTACT")
            .unwrap_or_else(|_| "personal music player".to_owned());
        let agent = format!("Cadenza/{} ( {contact} )", env!("CARGO_PKG_VERSION"));
        // MusicBrainz: one request a second; "busy" (503) means slow down, so wait longer and
        // try again a few times.
        let get = |url: &str| {
            let mut wait = Duration::from_millis(1100);
            let mut last = Err("not tried".to_owned());
            for _ in 0..6 {
                std::thread::sleep(wait);
                last = cadenza_ai::transport::get(url, &agent, Duration::from_secs(30));
                if !matches!(last, Ok((503, _))) {
                    break;
                }
                wait *= 2;
            }
            last
        };
        for pair in albums.split(';').filter(|s| !s.trim().is_empty()) {
            let (album, artist) = pair.split_once('|').unwrap_or((pair, ""));
            let q = format!("release:\"{album}\" AND artist:\"{artist}\" AND status:official");
            let url = format!(
                "{}/release?query={}&fmt=json&limit=1",
                musicbrainz::BASE,
                encode(&q)
            );
            let found = match get(&url) {
                Ok((200, body)) => musicbrainz::parse_search(&body).unwrap_or_default(),
                other => {
                    failures.push(format!("search {pair}: {other:?}"));
                    continue;
                }
            };
            let Some(first) = found.first() else {
                failures.push(format!("search {pair}: nothing found"));
                continue;
            };
            match get(&musicbrainz::lookup_url(&first.id)) {
                Ok((200, body)) => {
                    let file = out.join(format!("recorded-mb-release-{}.json", first.id));
                    std::fs::write(&file, body).unwrap();
                    eprintln!("wrote {}", file.display());
                }
                other => failures.push(format!("lookup {}: {other:?}", first.id)),
            }
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

/// The recording transport, shared so its answers can be read after the AI layer is done.
struct Shared(std::sync::Arc<Recording>);

impl Transport for Shared {
    fn post(&self, req: &HttpRequest, timeout: Duration) -> Result<(u16, String), String> {
        self.0.post(req, timeout)
    }
}
