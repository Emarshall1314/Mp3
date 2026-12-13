//! Repair with AI: when several MusicBrainz releases fit an album about as well, a model compares
//! them with the files' evidence and picks one or abstains. It chooses only among the
//! candidates: every value it leads to still comes from MusicBrainz.
//!
//! What is sent, one album at a time: its tags (no paths), file names, durations, folder name,
//! and the candidates' track lists.

use cadenza_ai::capability::Probe;
use cadenza_ai::{AiConfig, Ask, ToolSpec};
use serde_json::{Value, json};

use crate::model::{Album, Confidence};
use crate::musicbrainz::{Release, credit_text};

pub const TOOL: &str = "release_choice";

/// Tags that help tell releases apart; nothing personal (no comments, lyrics or ratings).
const EVIDENCE: &[&str] = &[
    "title",
    "artist",
    "album",
    "albumartist",
    "tracknumber",
    "tracktotal",
    "discnumber",
    "date",
    "label",
    "catalognumber",
    "barcode",
    "media",
    "releasecountry",
    "musicbrainz_albumid",
];

const SYSTEM: &str = "You match a folder of music files to one MusicBrainz release by calling \
the release_choice tool. Never answer in prose.\n\
Rules:\n\
- Choose only from `candidates`, by index. Never invent a release.\n\
- Compare the evidence: track count, the order and lengths of tracks (within 3 seconds is the \
same), titles, bonus tracks, the folder name, dates, labels, catalogue numbers and barcodes in \
the tags.\n\
- If the evidence doesn't single out one candidate (for example two pressings with identical \
track lists and nothing in the files to tell them apart), set choice to null. Abstaining is \
better than guessing.\n\
- confidence is high only when the evidence clearly points to that release; medium when it \
leans that way.\n\
- reason is one short sentence naming the deciding evidence.";

pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "choice": { "type": ["integer", "null"], "description": "Index into candidates, or null to abstain." },
            "confidence": { "type": "string", "enum": ["high", "medium", "low"] },
            "reason": { "type": "string" }
        },
        "required": ["choice", "confidence", "reason"],
        "additionalProperties": false
    })
}

pub fn tool() -> ToolSpec {
    ToolSpec {
        name: TOOL.to_owned(),
        description: "Which candidate release the files are, or null if they can't be told apart."
            .to_owned(),
        schema: schema(),
    }
}

fn seconds(ms: Option<u64>) -> Value {
    ms.map_or(Value::Null, |ms| json!((ms as f64 / 1000.0).round() as u64))
}

/// The request for one album and its close candidates.
pub fn request(album: &Album, candidates: &[Release], cfg: &AiConfig) -> Ask {
    let files: Vec<Value> = album
        .tracks
        .iter()
        .map(|t| {
            let tags: serde_json::Map<String, Value> = EVIDENCE
                .iter()
                .filter_map(|f| t.get(f).map(|v| ((*f).to_owned(), json!(v))))
                .collect();
            json!({
                "file": t.file_name,
                "seconds": (t.duration_ms as f64 / 1000.0).round() as u64,
                "tags": tags,
            })
        })
        .collect();
    let cands: Vec<Value> = candidates
        .iter()
        .enumerate()
        .map(|(i, r)| {
            json!({
                "i": i,
                "title": r.title,
                "artist": credit_text(&r.artist_credit),
                "date": r.date,
                "country": r.country,
                "barcode": r.barcode,
                "label": r.label_info.iter().find_map(|l| l.label.as_ref().map(|x| x.name.clone())),
                "catalog_number": r.label_info.iter().find_map(|l| l.catalog_number.clone()),
                "media": r.media.iter().map(|m| json!({
                    "format": m.format,
                    "tracks": m.tracks.iter().map(|t| json!({
                        "n": t.position,
                        "title": t.title,
                        "seconds": seconds(t.length),
                    })).collect::<Vec<_>>(),
                })).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ask {
        system: SYSTEM.to_owned(),
        user: json!({ "folder": album.folder, "files": files, "candidates": cands }).to_string(),
        tool: tool(),
        max_tokens: cfg.repair_max_tokens,
        effort: Some(cfg.repair_effort.clone()),
        refusal_fallback: cfg.anthropic_refusal_fallback,
    }
}

pub fn summary(album: &Album, candidates: usize) -> String {
    format!(
        "One album's tags, file names and lengths ({} songs, folder name, no paths) and {candidates} MusicBrainz track lists.",
        album.tracks.len()
    )
}

/// The model's pick: (candidate index, confidence, reason). `None` when it abstained or the
/// answer points outside the list. The model's own "high" stands only when the scoring agrees
/// (its pick is the best-scored candidate); otherwise it's at most medium.
pub fn choice(value: &Value, scores: &[f64]) -> Option<(usize, Confidence, String)> {
    let i = usize::try_from(value.get("choice")?.as_i64()?).ok()?;
    if i >= scores.len() {
        return None;
    }
    let reason = value
        .get("reason")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let best = scores.iter().copied().fold(f64::MIN, f64::max);
    let top = scores[i] + 1e-9 >= best;
    let confidence = match value.get("confidence").and_then(Value::as_str) {
        Some("high") if top => Confidence::High,
        Some("high" | "medium") => Confidence::Medium,
        _ => return None,
    };
    Some((i, confidence, reason))
}

/// The capability check's requests for Repair.
pub fn probes(cfg: &AiConfig) -> Vec<Probe> {
    use crate::model::Track;
    use crate::musicbrainz::{MbTrack, Medium};
    let track = |n: u32, title: &str, s: u64| MbTrack {
        id: format!("t{n}"),
        position: n,
        title: title.to_owned(),
        length: Some(s * 1000),
        ..MbTrack::default()
    };
    let release = |id: &str, extra: bool, country: &str| Release {
        id: id.to_owned(),
        title: "Probe Album".to_owned(),
        country: Some(country.to_owned()),
        media: vec![Medium {
            position: 1,
            tracks: if extra {
                vec![
                    track(1, "One", 200),
                    track(2, "Two", 180),
                    track(3, "Bonus", 150),
                ]
            } else {
                vec![track(1, "One", 200), track(2, "Two", 180)]
            },
            ..Medium::default()
        }],
        ..Release::default()
    };
    let file = |id: i64, title: &str, s: u64| Track {
        id,
        file_name: format!("0{id} {title}.flac"),
        duration_ms: s * 1000,
        fields: [
            ("title".to_owned(), vec![title.to_owned()]),
            ("album".to_owned(), vec!["Probe Album".to_owned()]),
        ]
        .into(),
        art: None,
    };
    let with_bonus = Album {
        id: 1,
        folder: "Probe Album (Bonus Edition)".to_owned(),
        tracks: vec![
            file(1, "One", 200),
            file(2, "Two", 181),
            file(3, "Bonus", 150),
        ],
    };
    let identical = Album {
        id: 2,
        folder: "Probe Album".to_owned(),
        tracks: vec![file(1, "One", 200), file(2, "Two", 180)],
    };
    vec![
        Probe {
            name: "Pick the release with the bonus track".to_owned(),
            needed_for: "choosing between close releases".to_owned(),
            ask: request(
                &with_bonus,
                &[release("a", false, "GB"), release("b", true, "GB")],
                cfg,
            ),
            expect: |v| match v["choice"].as_i64() {
                Some(1) => Ok(()),
                _ => Err(format!("expected candidate 1, got {v}")),
            },
        },
        Probe {
            name: "Abstain when releases can't be told apart".to_owned(),
            needed_for: "not guessing".to_owned(),
            ask: request(
                &identical,
                &[release("a", false, "GB"), release("b", false, "US")],
                cfg,
            ),
            expect: |v| match v["choice"] {
                Value::Null => Ok(()),
                _ => Err(format!("expected null (abstain), got {v}")),
            },
        },
        Probe {
            name: "Tidy capitals without changing words".to_owned(),
            needed_for: "tidying text".to_owned(),
            ask: tidy_request(
                &[
                    TidyItem {
                        track_id: 1,
                        field: "title".to_owned(),
                        value: "SONG OF THE YEAR".to_owned(),
                    },
                    TidyItem {
                        track_id: 1,
                        field: "artist".to_owned(),
                        value: "Gamma".to_owned(),
                    },
                ],
                &crate::Style::default(),
                cfg,
            ),
            expect: |v| {
                let edits = v["edits"].as_array().cloned().unwrap_or_default();
                let ok = edits.len() == 1
                    && edits[0]["i"] == 0
                    && edits[0]["value"].as_str().is_some_and(|s| {
                        s.eq_ignore_ascii_case("song of the year") && s.starts_with("Song")
                    });
                if ok {
                    Ok(())
                } else {
                    Err(format!(
                        "expected only item 0 as \"Song of the Year\", got {v}"
                    ))
                }
            },
        },
    ]
}

// ---- Text tidying ----------------------------------------------------------------------------

pub const TIDY_TOOL: &str = "tidy_text";

/// Fields the AI may reformat.
const TIDY_FIELDS: &[&str] = &["title", "artist", "albumartist", "album"];

const TIDY_SYSTEM: &str = "You tidy the text of music tags by calling the tidy_text tool. Never \
answer in prose.\n\
Rules:\n\
- Change only capitalisation, spacing, punctuation, and the form of featured credits (write \
\"feat.\"). Never add, remove, translate or correct words; never add version info.\n\
- `capitalisation` \"title case\": capitalise as releases usually print it (small words like \
of, the, a, and, in lower case unless first). \"as released\": only fix text that is all \
capitals or all lower case; leave deliberate styling alone. Either way keep names the way the \
artist writes them (AC/DC, will.i.am), and every word in `keep_as_written` exactly as given.\n\
- A featured artist belongs in the artist field as \"Main feat. Guest\", unless `featured` says \
\"title\": then the title gets \" (feat. Guest)\" and the artist is the main artist.\n\
- Return only items you change, by their index. Return an empty list if nothing needs it.";

pub fn tidy_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "edits": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "i": { "type": "integer", "description": "Index into items." },
                        "value": { "type": "string" }
                    },
                    "required": ["i", "value"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["edits"],
        "additionalProperties": false
    })
}

/// One field of one song offered for tidying.
#[derive(Debug, Clone, PartialEq)]
pub struct TidyItem {
    pub track_id: i64,
    pub field: String,
    pub value: String,
}

/// Whether an album has text worth asking about.
/// With title case chosen, a title with a long word in lower case also counts.
pub fn wants_tidy(album: &Album, style: &crate::Style) -> bool {
    album.tracks.iter().any(|t| {
        TIDY_FIELDS.iter().any(|f| {
            t.get(f).is_some_and(|v| {
                crate::text::looks_untidy(v)
                    || (style.title_case
                        && *f != "artist"
                        && *f != "albumartist"
                        && crate::text::not_title_case(v, &style.case_exceptions))
            })
        })
    })
}

/// The items sent: every tidy field of the album (so the model sees the context), one value each.
pub fn tidy_items(album: &Album) -> Vec<TidyItem> {
    album
        .tracks
        .iter()
        .flat_map(|t| {
            TIDY_FIELDS.iter().filter_map(move |f| {
                let v = t.values(f);
                (v.len() == 1 && !v[0].trim().is_empty()).then(|| TidyItem {
                    track_id: t.id,
                    field: (*f).to_owned(),
                    value: v[0].clone(),
                })
            })
        })
        .collect()
}

/// `featured_in_title`: the style guide puts featured artists in the title.
pub fn tidy_request(items: &[TidyItem], style: &crate::Style, cfg: &AiConfig) -> Ask {
    let list: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(i, it)| json!({ "i": i, "song": it.track_id, "field": it.field, "value": it.value }))
        .collect();
    Ask {
        system: TIDY_SYSTEM.to_owned(),
        user: json!({
            "featured": if style.featured_in_title { "title" } else { "artist" },
            "capitalisation": if style.title_case { "title case" } else { "as released" },
            "keep_as_written": style.case_exceptions,
            "items": list,
        })
        .to_string(),
        tool: ToolSpec {
            name: TIDY_TOOL.to_owned(),
            description: "The items whose text changes, with the new text.".to_owned(),
            schema: tidy_schema(),
        },
        max_tokens: cfg.repair_max_tokens,
        effort: Some(cfg.repair_effort.clone()),
        refusal_fallback: cfg.anthropic_refusal_fallback,
    }
}

pub fn tidy_summary(items: usize) -> String {
    format!("{items} titles, artists and album names from one album (no paths, no other tags).")
}

/// The answer as a finding. Each song's edits are kept only if, taken together, they keep the
/// song's words (a featured credit may move between artist and title); everything else is
/// dropped. Always medium: style is a matter of taste, so it's never applied unreviewed.
pub fn tidy_finding(
    album: &Album,
    items: &[TidyItem],
    value: &Value,
    model: &str,
) -> Option<crate::model::Finding> {
    use std::collections::BTreeMap;
    let edits = value.get("edits")?.as_array()?;
    // song → field → new value
    let mut per_song: BTreeMap<i64, BTreeMap<String, String>> = BTreeMap::new();
    for e in edits {
        let Some(it) = e
            .get("i")
            .and_then(Value::as_u64)
            .and_then(|i| items.get(usize::try_from(i).ok()?))
        else {
            continue;
        };
        let Some(v) = e.get("value").and_then(Value::as_str) else {
            continue;
        };
        let v = v.split_whitespace().collect::<Vec<_>>().join(" ");
        if v != it.value {
            per_song
                .entry(it.track_id)
                .or_default()
                .insert(it.field.clone(), v);
        }
    }
    let mut changes = Vec::new();
    for (song, new) in per_song {
        let Some(track) = album.tracks.iter().find(|t| t.id == song) else {
            continue;
        };
        let fields: Vec<&String> = new.keys().collect();
        let before: Vec<String> = fields.iter().map(|f| track.values(f).concat()).collect();
        let after: Vec<&str> = new.values().map(String::as_str).collect();
        let before: Vec<&str> = before.iter().map(String::as_str).collect();
        if !crate::text::same_words(&before, &after) {
            continue;
        }
        for (f, v) in new {
            changes.push(crate::model::Change {
                track_id: song,
                before: track.values(&f),
                field: f,
                after: vec![v],
            });
        }
    }
    if changes.is_empty() {
        return None;
    }
    let first = &changes[0];
    let reason = format!(
        "Tidied text, same words: “{}” → “{}”",
        first.before.concat(),
        first.after.concat()
    );
    let mut tracks: Vec<i64> = changes.iter().map(|c| c.track_id).collect();
    tracks.dedup();
    Some(crate::model::Finding {
        album_id: album.id,
        check: crate::model::Check::TextCleanup,
        confidence: Confidence::Medium,
        source: crate::model::Source::Reformatted {
            field: first.field.clone(),
            model: model.to_owned(),
        },
        reason,
        changes,
        tracks,
    })
}

pub const GENRE_TOOL: &str = "album_genres";

/// Albums per genre request: only titles, artists and genres go, so many fit in one.
pub const GENRE_BATCH: usize = 50;

const GENRE_SYSTEM: &str = "You name the genre of music albums by calling the album_genres tool. \
Never answer in prose.\n\
Rules:\n\
- For each album, choose the one broad genre from the list that best describes it, from what \
you know of the artist and the album. A film, TV or game score or soundtrack album is \
Soundtrack.\n\
- `current` is the genre the files have now; it is often wrong, so don't rely on it.\n\
- Choose Unknown when you don't know the artist or album well enough to be sure. Guessing \
from the title alone is wrong.\n\
- Return every album, by its index.";

pub fn genre_schema() -> Value {
    let mut names: Vec<&str> = crate::genre::FAMILIES.to_vec();
    names.push("Unknown");
    json!({
        "type": "object",
        "properties": {
            "albums": {
                "type": "array",
                "items": {
                    "type": "object",
                    "properties": {
                        "i": { "type": "integer", "description": "Index into albums." },
                        "genre": { "type": "string", "enum": names }
                    },
                    "required": ["i", "genre"],
                    "additionalProperties": false
                }
            }
        },
        "required": ["albums"],
        "additionalProperties": false
    })
}

/// One album as the genre request describes it.
#[derive(Debug, Clone, PartialEq)]
pub struct GenreItem {
    pub album_id: i64,
    pub title: String,
    pub artist: String,
    pub current: Vec<String>,
}

/// The albums worth asking about: those with a title and an artist.
pub fn genre_items(albums: &[Album]) -> Vec<GenreItem> {
    albums
        .iter()
        .filter_map(|a| {
            let t = a.tracks.first()?;
            let title = t.get("album")?.to_owned();
            let artist = t.get("albumartist").or_else(|| t.get("artist"))?.to_owned();
            let mut current: Vec<String> =
                a.tracks.iter().flat_map(|t| t.values("genre")).collect();
            current.sort();
            current.dedup();
            Some(GenreItem {
                album_id: a.id,
                title,
                artist,
                current,
            })
        })
        .collect()
}

pub fn genre_request(items: &[GenreItem], cfg: &AiConfig) -> Ask {
    let list: Vec<Value> = items
        .iter()
        .enumerate()
        .map(|(i, it)| {
            json!({ "i": i, "album": it.title, "artist": it.artist, "current": it.current })
        })
        .collect();
    Ask {
        system: GENRE_SYSTEM.to_owned(),
        user: json!({ "albums": list }).to_string(),
        tool: ToolSpec {
            name: GENRE_TOOL.to_owned(),
            description: "Each album's broad genre, or Unknown.".to_owned(),
            schema: genre_schema(),
        },
        max_tokens: cfg.repair_max_tokens,
        effort: Some(cfg.repair_effort.clone()),
        refusal_fallback: cfg.anthropic_refusal_fallback,
    }
}

pub fn genre_summary(items: usize) -> String {
    format!(
        "{items} album titles, their artists and current genres (no songs, paths or other tags)."
    )
}

/// The answer as findings: one per album whose genre isn't in the family the model named.
/// Always medium (a model's knowledge, never applied unreviewed); Unknown and names outside
/// the list are dropped.
pub fn genre_findings(
    albums: &[Album],
    items: &[GenreItem],
    value: &Value,
    model: &str,
    style: &crate::Style,
    library: &std::collections::BTreeMap<String, usize>,
) -> Vec<crate::model::Finding> {
    let Some(answers) = value.get("albums").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for a in answers {
        let Some(it) = a
            .get("i")
            .and_then(Value::as_u64)
            .and_then(|i| items.get(usize::try_from(i).ok()?))
        else {
            continue;
        };
        let Some(family) = a
            .get("genre")
            .and_then(Value::as_str)
            .and_then(|g| crate::genre::FAMILIES.iter().find(|f| **f == g))
        else {
            continue;
        };
        let Some(album) = albums.iter().find(|x| x.id == it.album_id) else {
            continue;
        };
        if out
            .iter()
            .any(|f: &crate::model::Finding| f.album_id == album.id)
        {
            continue;
        }
        let Some(to) = crate::genre::spelling(family, None, style, library) else {
            continue;
        };
        out.extend(crate::genre::propose(
            album,
            family,
            &to,
            Confidence::Medium,
            crate::model::Source::AiGenre {
                model: model.to_owned(),
            },
            &format!("{model} knows {} as {family}", it.artist),
        ));
    }
    out
}
