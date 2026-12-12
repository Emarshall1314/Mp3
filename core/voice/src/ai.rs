//! The AI path: what is sent (the transcript and a few candidate names, nothing else) and how
//! the structured answer becomes an [`Intent`].

use cadenza_ai::capability::Probe;
use cadenza_ai::{AiConfig, Ask, ToolSpec};
use serde::Serialize;
use serde_json::{Value, json};

use crate::matcher::Entry;
use crate::normalise::fold;
use crate::resolve::Context;
use crate::schema::{Action, Intent, Kind, intent_schema};

pub const TOOL: &str = "music_command";

const SYSTEM: &str = "You turn one spoken request to a music player into exactly one command by \
calling the music_command tool. Never answer in prose.\n\
Rules:\n\
- Use only names from `candidates` for albums, artists, tracks, playlists, mixes and devices. \
When one fits, set `candidate` to its index and copy its kind, name and artist. Never invent a \
name that isn't in the request or the candidates.\n\
- \"this\", \"this song\", \"this album\" mean what is playing: kind current_track, \
current_album or current_artist.\n\
- Requests about what was played before (\"the album I had on last week\") use kind history \
with since_days and until_days (days ago; last week is since_days 14, until_days 7) and, if a \
cover colour is mentioned, colour (brown or beige is earth; black, white or grey is \
monochrome). The app searches its own history; don't guess the album.\n\
- \"90s jazz\" is kind decade with decade 1990 and name \"jazz\".\n\
- A feeling or activity (\"some chill music\", \"something upbeat\", \"music to study to\") \
is kind mood with mood set (chill, upbeat, energetic, sad, focus, sleep, party or workout) and \
name the genre if one is said (\"chill jazz\": mood chill, name \"jazz\"). A style of music \
(\"some rock and roll\") is kind genre, not a song of that name.\n\
- Ratings are 1-5 in number. Volume is 0-100 in number. Tempo is BPM in number. Durations go \
in minutes.\n\
- If the request is ambiguous or you are not sure, use action clarify and put a short question \
in ask. If it is not something a music player does, use action unsupported with a short reason \
in ask. Never bulk-edit tags: for fixing tags or metadata use open_repair.\n\
- Set every field you don't use to null.";

/// One candidate as sent.
#[derive(Debug, Clone, Serialize)]
pub struct Candidate {
    pub i: usize,
    pub kind: Kind,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
}

/// The few library names most like parts of the transcript.
pub fn candidates(transcript: &str, ctx: &Context, limit: usize) -> Vec<Entry> {
    let words: Vec<String> = fold(transcript)
        .split_whitespace()
        .map(str::to_owned)
        .collect();
    let mut scored: Vec<(f64, Entry)> = Vec::new();
    let mut push = |m: crate::matcher::Match| {
        if let Some(existing) = scored
            .iter_mut()
            .find(|(_, e)| e.kind == m.entry.kind && e.id == m.entry.id)
        {
            existing.0 = existing.0.max(m.score);
        } else {
            scored.push((m.score, m.entry));
        }
    };
    for len in (1..=5.min(words.len())).rev() {
        for start in 0..=words.len() - len {
            let phrase = words[start..start + len].join(" ");
            if len == 1 && phrase.len() < 4 {
                continue;
            }
            for m in ctx.library.find(&phrase, None, &[], 3) {
                push(m);
            }
            for m in ctx.devices.find(&phrase, None, &[], 2) {
                push(m);
            }
        }
    }
    scored.sort_by(|a, b| b.0.total_cmp(&a.0).then(b.1.weight.total_cmp(&a.1.weight)));
    scored.into_iter().take(limit).map(|(_, e)| e).collect()
}

/// The request for one transcript. The user content is the only thing that varies.
pub fn request(transcript: &str, ctx: &Context, cfg: &AiConfig) -> (Ask, Vec<Entry>) {
    let cands = candidates(transcript, ctx, cfg.voice_candidates);
    let sent: Vec<Candidate> = cands
        .iter()
        .enumerate()
        .map(|(i, e)| Candidate {
            i,
            kind: e.kind,
            name: e.name.clone(),
            artist: e.artist.clone(),
        })
        .collect();
    let user = json!({
        "transcript": transcript,
        "something_playing": ctx.has_current,
        "candidates": sent,
    })
    .to_string();
    (
        Ask {
            system: SYSTEM.to_owned(),
            user,
            tool: tool(),
            max_tokens: cfg.voice_max_tokens,
            effort: Some(cfg.voice_effort.clone()),
            refusal_fallback: cfg.anthropic_refusal_fallback,
        },
        cands,
    )
}

pub fn tool() -> ToolSpec {
    ToolSpec {
        name: TOOL.to_owned(),
        description: "The single command the spoken request maps to.".to_owned(),
        schema: intent_schema(),
    }
}

/// A plain sentence for the request log.
pub fn summary(candidates: usize) -> String {
    format!("The words you said and {candidates} matching names from your library. No audio.")
}

/// Reads the answer, taking names from the chosen candidate so they match exactly.
pub fn intent_from(value: &Value, candidates: &[Entry]) -> Option<Intent> {
    let mut intent: Intent = serde_json::from_value(value.clone()).ok()?;
    if let Some(e) = intent
        .candidate
        .and_then(|i| usize::try_from(i).ok())
        .and_then(|i| candidates.get(i))
    {
        match (intent.action, e.kind) {
            (_, Kind::Device) => intent.device = Some(e.name.clone()),
            (Some(Action::AddToPlaylist), Kind::Playlist) => intent.playlist = Some(e.name.clone()),
            (Some(Action::StartMix), Kind::Mix) => intent.mix = Some(e.name.clone()),
            (_, kind) => {
                intent.kind = Some(kind);
                intent.name = Some(e.name.clone());
                intent.artist = e.artist.clone();
            }
        }
    }
    Some(intent)
}

/// The capability check for voice: the schema, choosing a candidate, and asking back.
pub fn probes(cfg: &AiConfig) -> Vec<Probe> {
    let ctx = Context {
        library: crate::matcher::Index::new(vec![
            Entry {
                kind: Kind::Album,
                id: "1".to_owned(),
                name: "OK Computer".to_owned(),
                artist: Some("Radiohead".to_owned()),
                aliases: vec![],
                weight: 0.0,
                detail: None,
            },
            Entry {
                kind: Kind::Playlist,
                id: "2".to_owned(),
                name: "Road Trip".to_owned(),
                artist: None,
                aliases: vec![],
                weight: 0.0,
                detail: None,
            },
        ]),
        devices: crate::matcher::Index::default(),
        has_current: true,
    };
    let (play, _) = request("put on that radiohead record, ok computer", &ctx, cfg);
    let (add, _) = request("stick this one on my road trip list", &ctx, cfg);
    vec![
        Probe {
            name: "Play an album".to_owned(),
            needed_for: "choosing from library names".to_owned(),
            ask: play,
            expect: |v| match (v["action"].as_str(), v["candidate"].as_i64()) {
                (Some("play" | "shuffle_play"), Some(0)) => Ok(()),
                _ => Err(format!("expected play with candidate 0, got {v}")),
            },
        },
        Probe {
            name: "Add to a playlist".to_owned(),
            needed_for: "editing commands".to_owned(),
            ask: add,
            expect: |v| match v["action"].as_str() {
                Some("add_to_playlist") => Ok(()),
                _ => Err(format!("expected add_to_playlist, got {v}")),
            },
        },
    ]
}
