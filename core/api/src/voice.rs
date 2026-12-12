//! Voice control in the app: the names the matcher knows, interpreting a transcript (grammar
//! first, then the AI layer), pickers, loose history requests, spoken answers, and the commands
//! that live here (sleep timer, stop after, playing a decade or genre). Everything else a voice
//! command does is an existing API call the UI makes, so its undo is the UI's.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cadenza_ai::Feature;
use cadenza_voice::resolve::{Choice, Field, Outcome, TrackFacts};
use cadenza_voice::station::{PoolSong, station};
use cadenza_voice::{Action, Context, Entry, Index, Intent, Interpretation, Kind};
use serde::{Deserialize, Serialize};

use crate::{Cadenza, Result};

/// A spoken alias the owner gave something ("Sigur Ros" said as "see-gur rose").
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceAlias {
    pub kind: Kind,
    pub id: String,
    pub alias: String,
}

/// Voice settings on this device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct VoiceSettings {
    pub aliases: Vec<VoiceAlias>,
    /// Read confirmations and answers aloud (hands-free mode).
    pub speak_replies: bool,
    /// Listen for the wake word (off by default; on the device only).
    pub wake_word: bool,
}

/// What the UI gets back for one utterance.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VoiceResult {
    #[serde(flatten)]
    pub interpretation: Interpretation,
    /// The spoken answer to a question, or a note when the AI path couldn't help.
    pub answer: Option<String>,
    /// For play commands on things only the backend can list (history, decades): the songs.
    pub track_ids: Vec<i64>,
}

/// How long the name index is reused before it's rebuilt.
const INDEX_FRESH: Duration = Duration::from_secs(30);

#[derive(Debug, Default)]
pub(crate) struct VoiceCache {
    index: Mutex<Option<(Instant, Arc<Index>)>>,
}

impl VoiceCache {
    pub(crate) fn invalidate(&self) {
        *self.index.lock().unwrap_or_else(PoisonError::into_inner) = None;
    }
}

/// A sort name is the same name rearranged ("Beatles, The", "West, Kanye"). One that isn't
/// (a mis-tagged file's "50 Cent" on a Kanye West album) would make the artist answer to
/// someone else's name.
fn same_words(sort: &str, name: &str) -> bool {
    let words = |s: &str| -> Vec<String> {
        s.to_lowercase()
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| !w.is_empty() && *w != "the")
            .map(str::to_owned)
            .collect()
    };
    let n = words(name);
    let s = words(sort);
    !s.is_empty() && s.iter().all(|w| n.contains(w))
}

/// How long a loose request's queue runs.
const STATION_MINUTES: u32 = 60;

fn random_seed() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

impl Cadenza {
    fn voice_index(&self) -> Result<Arc<Index>> {
        let mut slot = self
            .voice
            .index
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some((at, idx)) = slot.as_ref()
            && at.elapsed() < INDEX_FRESH
        {
            return Ok(Arc::clone(idx));
        }
        let names = self.library.voice_names()?;
        let aliases = self.settings().voice.aliases;
        let alias_for = |kind: Kind, id: &str| -> Vec<String> {
            aliases
                .iter()
                .filter(|a| a.kind == kind && a.id == id)
                .map(|a| a.alias.clone())
                .collect()
        };
        let mut entries = Vec::new();
        for (name, sort, plays) in names.artists {
            let mut al = alias_for(Kind::Artist, &name);
            if !sort.is_empty()
                && sort.to_lowercase() != name.to_lowercase()
                && same_words(&sort, &name)
            {
                al.push(sort);
            }
            entries.push(Entry {
                kind: Kind::Artist,
                id: name.clone(),
                name,
                artist: None,
                aliases: al,
                weight: plays as f64,
                detail: None,
            });
        }
        for a in names.albums {
            let id = a.id.to_string();
            entries.push(Entry {
                kind: Kind::Album,
                aliases: alias_for(Kind::Album, &id),
                id,
                name: a.title,
                artist: Some(a.artist),
                weight: a.plays as f64,
                detail: Some(match a.year {
                    Some(y) => format!("{y} · {} songs", a.tracks),
                    None => format!("{} songs", a.tracks),
                }),
            });
        }
        for (id, title, artist, plays) in names.tracks {
            entries.push(Entry {
                kind: Kind::Track,
                id: id.to_string(),
                name: title,
                artist: Some(artist),
                aliases: vec![],
                weight: plays as f64,
                detail: None,
            });
        }
        for g in names.genres {
            entries.push(Entry {
                kind: Kind::Genre,
                id: g.clone(),
                name: g,
                artist: None,
                aliases: vec![],
                weight: 0.0,
                detail: None,
            });
        }
        for p in self.library.playlists()? {
            let id = p.id.to_string();
            entries.push(Entry {
                kind: Kind::Playlist,
                aliases: alias_for(Kind::Playlist, &id),
                id,
                name: p.name,
                artist: None,
                weight: 0.0,
                detail: None,
            });
        }
        for m in self.mixes().unwrap_or_default() {
            entries.push(Entry {
                kind: Kind::Mix,
                aliases: alias_for(Kind::Mix, &m.id),
                id: m.id,
                name: m.name,
                artist: None,
                weight: 0.0,
                detail: None,
            });
        }
        let idx = Arc::new(Index::new(entries));
        *slot = Some((Instant::now(), Arc::clone(&idx)));
        Ok(idx)
    }

    fn voice_context(&self) -> Result<Context> {
        let library = (*self.voice_index()?).clone();
        let devices = self
            .sync_status()
            .devices
            .into_iter()
            .filter(|d| !d.this_device)
            .map(|d| Entry {
                kind: Kind::Device,
                id: d.id,
                aliases: vec![d.platform.clone()],
                name: d.name,
                artist: None,
                weight: if d.online { 1.0 } else { 0.0 },
                detail: Some(d.platform),
            })
            .collect();
        Ok(Context {
            library,
            devices: Index::new(devices),
            has_current: self.engine.state().track_id.is_some(),
        })
    }

    /// Understands one transcript: the grammar first; the AI layer when the grammar doesn't
    /// understand or a name isn't found, if voice AI is available.
    pub fn voice_interpret(&self, transcript: &str) -> Result<VoiceResult> {
        let ctx = self.voice_context()?;
        let first = cadenza_voice::local(transcript, &ctx);
        let mut note = None;
        let interpretation = if cadenza_voice::wants_ai(&first)
            && self.ai().available(Feature::Voice)
        {
            let ai = self.ai();
            let (ask, cands) = cadenza_voice::ai::request(transcript, &ctx, &ai.config());
            match ai.ask(
                Feature::Voice,
                &ask,
                &cadenza_voice::ai::summary(cands.len()),
                true,
            ) {
                Ok(answer) => cadenza_voice::from_ai(transcript, &answer.value, &cands, &ctx),
                Err(e) => {
                    note = Some(e.to_string());
                    first
                }
            }
        } else {
            if matches!(first.outcome, Outcome::NeedsAi) {
                note = Some(match self.ai().route(Feature::Voice) {
                    cadenza_ai::Route::None { reason } => {
                        format!("Didn't catch a command. ({reason}, so only simple commands work.)")
                    }
                    cadenza_ai::Route::Provider { .. } => "Didn't catch a command".to_owned(),
                });
            }
            first
        };
        self.finish_voice(interpretation, note, &ctx)
    }

    /// Continues after the person picked from a list.
    pub fn voice_pick(
        &self,
        transcript: &str,
        intent: Intent,
        field: Field,
        choice: Choice,
    ) -> Result<VoiceResult> {
        let ctx = self.voice_context()?;
        let outcome = cadenza_voice::resolve::pick(&intent, field, choice, &ctx);
        let interpretation = Interpretation {
            transcript: transcript.to_owned(),
            outcome,
            via: "picker",
        };
        self.finish_voice(interpretation, None, &ctx)
    }

    /// History requests, decades and questions are settled here, where the data is.
    fn finish_voice(
        &self,
        mut i: Interpretation,
        note: Option<String>,
        _ctx: &Context,
    ) -> Result<VoiceResult> {
        let mut answer = note;
        let mut track_ids = Vec::new();
        if let Outcome::Run(r) = &mut i.outcome {
            let action = r.intent.action.unwrap_or(Action::Unsupported);
            match (action, r.intent.kind) {
                (
                    Action::Play | Action::Shuffle | Action::PlayNext | Action::PlayLater,
                    Some(Kind::History),
                ) => {
                    let options = self.history_albums(&r.intent)?;
                    match options.len() {
                        0 => {
                            i.outcome = Outcome::NotFound {
                                message: "Nothing like that in your recent listening".to_owned(),
                            };
                        }
                        1 => {
                            let mut run = r.clone();
                            run.target = options.into_iter().next();
                            run.say = cadenza_voice::resolve::confirmation(&run);
                            *r = run;
                        }
                        _ => {
                            let mut intent = r.intent.clone();
                            intent.kind = Some(Kind::Album);
                            i.outcome = Outcome::Choose {
                                intent,
                                field: Field::Target,
                                options,
                                prompt: "Which one?".to_owned(),
                            };
                        }
                    }
                }
                // Loose requests (a decade, a genre, a feeling) play about an hour picked
                // across albums and artists, not every matching song.
                (_, _)
                    if r.target.as_ref().is_some_and(|t| {
                        matches!(t.kind, Kind::Decade | Kind::Genre | Kind::Mood)
                    }) =>
                {
                    let t = r.target.clone().unwrap_or_else(|| unreachable!());
                    let (first, second) = t.id.split_once('|').unwrap_or((t.id.as_str(), ""));
                    let some = |s: &str| Some(s.to_owned()).filter(|s| !s.is_empty());
                    let (genre, decade, feel) = match t.kind {
                        Kind::Decade => (
                            some(second),
                            first.parse().ok().filter(|d: &i64| *d > 0),
                            None,
                        ),
                        Kind::Mood => (
                            some(second),
                            None,
                            cadenza_voice::mood::spec(first).map(|m| cadenza_library::Feel {
                                energy: m.energy,
                                bpm: m.bpm,
                                minor: m.minor,
                            }),
                        ),
                        _ => (some(&t.id), None, None),
                    };
                    let pool = self.library.voice_pool(genre.as_deref(), decade, feel)?;
                    let pool: Vec<PoolSong> = pool
                        .into_iter()
                        .map(|p| PoolSong {
                            id: p.id,
                            artist: p.artist,
                            album: p.album_id,
                            duration_ms: p.duration_ms,
                        })
                        .collect();
                    track_ids = station(&pool, STATION_MINUTES, random_seed());
                    if track_ids.is_empty() {
                        let message = if t.kind == Kind::Mood && self.library.analysed_songs()? < 50
                        {
                            format!(
                                "Cadenza is still listening to your library, so it can't pick {} \
                                 yet. Try again once it has analysed more songs.",
                                t.label
                            )
                        } else {
                            format!("No {} in the library", t.label)
                        };
                        i.outcome = Outcome::NotFound { message };
                    }
                }
                (Action::Question | Action::WhatsPlaying, _) => {
                    answer = Some(self.voice_answer(&r.intent)?);
                    r.say = answer.clone().unwrap_or_default();
                }
                _ => {
                    if let Some(t) = &r.target {
                        track_ids = self.voice_tracks(t)?;
                    }
                }
            }
        }
        // A history request with one match became that album above.
        if track_ids.is_empty()
            && let Outcome::Run(r) = &i.outcome
            && let Some(t) = r.target.as_ref().filter(|t| t.kind == Kind::Album)
        {
            track_ids = self.voice_tracks(t)?;
        }
        Ok(VoiceResult {
            interpretation: i,
            answer,
            track_ids,
        })
    }

    /// The songs a picked target stands for, in play order.
    fn voice_tracks(&self, t: &Choice) -> Result<Vec<i64>> {
        let state = self.engine.state();
        let current = state.track_id;
        let facts = || -> Result<Option<cadenza_library::SongFacts>> {
            match current {
                Some(id) => Ok(self.library.song_facts(id)?),
                None => Ok(None),
            }
        };
        Ok(match t.kind {
            Kind::Album => match t.id.parse() {
                Ok(id) => self.library.songs_of_album(id)?,
                Err(_) => vec![],
            },
            Kind::Artist => self.library.songs_of_artist(&t.id)?,
            Kind::Track => t.id.parse().map(|id| vec![id]).unwrap_or_default(),
            Kind::Playlist => match t.id.parse() {
                Ok(id) => self
                    .library
                    .playlist(id)?
                    .items
                    .into_iter()
                    .map(|i| i.track.id)
                    .collect(),
                Err(_) => vec![],
            },
            Kind::CurrentTrack => current.into_iter().collect(),
            Kind::CurrentAlbum => match facts()?.and_then(|f| f.album_id) {
                Some(a) => self.library.songs_of_album(a)?,
                None => vec![],
            },
            Kind::CurrentArtist => match facts()? {
                Some(f) => self.library.songs_of_artist(&f.artist)?,
                None => vec![],
            },
            _ => vec![],
        })
    }

    fn history_albums(&self, intent: &Intent) -> Result<Vec<Choice>> {
        let day = 86_400.0;
        let now = cadenza_ai::now() as i64;
        let since = intent.since_days.unwrap_or(30.0).max(0.0);
        let until = intent.until_days.unwrap_or(0.0).clamp(0.0, since);
        let from = now - (since * day) as i64;
        let to = now - (until * day) as i64 + 1;
        let mut played = self.library.albums_played_between(from, to)?;
        if let Some(colour) = intent.colour.as_deref() {
            played.retain(|a| a.family.as_deref() == Some(colour));
        }
        Ok(played
            .into_iter()
            .take(6)
            .map(|a| Choice {
                kind: Kind::Album,
                id: a.id.to_string(),
                label: a.title,
                detail: Some(format!("{} · played {} times", a.artist, a.plays)),
            })
            .collect())
    }

    /// The answer to "who produced this?" and friends, from tags and the signal path.
    fn voice_answer(&self, intent: &Intent) -> Result<String> {
        let Some(id) = self.engine.state().track_id else {
            return Ok("Nothing is playing".to_owned());
        };
        let Some(f) = self.library.song_facts(id)? else {
            return Ok("Nothing is playing".to_owned());
        };
        let tag = |names: &[&str]| {
            f.tags
                .iter()
                .find(|(k, _)| names.contains(&k.as_str()))
                .map(|(_, v)| v.clone())
        };
        let format = {
            let codec = f.codec.to_uppercase();
            let rate = f.sample_rate as f64 / 1000.0;
            let rate = if rate.fract() == 0.0 {
                format!("{rate:.0}")
            } else {
                format!("{rate:.1}")
            };
            match (f.lossless, f.bit_depth) {
                (true, Some(b)) => format!("{codec}, {b}-bit / {rate} kHz"),
                (true, None) => format!("{codec}, {rate} kHz"),
                (false, _) => format!("{codec}, {} kbps / {rate} kHz", f.bitrate / 1000),
            }
        };
        let facts = TrackFacts {
            title: f.title.clone(),
            artist: f.artist.clone(),
            album: f.album.clone(),
            year: f.year,
            producer: tag(&["producer"]),
            composer: Some(f.composer.clone()).filter(|c| !c.is_empty()),
            label: tag(&["label", "organization", "publisher"]),
            genre: Some(f.genre.clone()).filter(|g| !g.is_empty()),
            format: Some(format),
        };
        Ok(cadenza_voice::resolve::answer(
            intent.question,
            intent.action.unwrap_or(Action::Question),
            &facts,
        ))
    }

    /// Pauses after `minutes`, or cancels with `None`.
    pub fn set_sleep_timer(&self, minutes: Option<f64>) {
        self.timers.set_sleep(minutes);
        (self.scanner.emit)(crate::ApiEvent::Timers {
            status: self.timers.status(),
        });
    }

    /// Stops when the current song ends, or (with `album`) when the queue leaves its album.
    /// Returns the song it will stop after.
    pub fn stop_after(&self, album: bool) -> Result<Option<i64>> {
        let state = self.engine.state();
        let (Some(index), Some(current)) = (state.index, state.track_id) else {
            return Ok(None);
        };
        let mut last = current;
        if album {
            let ids = self.engine.queue_ids(index, 500);
            let albums = self.library.album_ids_of(&ids)?;
            let this = albums.first().and_then(|(_, a)| *a);
            if this.is_some() {
                for (id, a) in albums {
                    if a != this {
                        break;
                    }
                    last = id;
                }
            }
        }
        self.timers.set_stop_after(Some(last));
        (self.scanner.emit)(crate::ApiEvent::Timers {
            status: self.timers.status(),
        });
        Ok(Some(last))
    }

    pub fn cancel_stop_after(&self) {
        self.timers.set_stop_after(None);
        (self.scanner.emit)(crate::ApiEvent::Timers {
            status: self.timers.status(),
        });
    }

    pub fn timers(&self) -> crate::timers::TimerStatus {
        self.timers.status()
    }

    pub fn voice_settings(&self) -> VoiceSettings {
        self.settings().voice
    }

    pub fn set_voice_settings(&self, voice: VoiceSettings) -> Result<()> {
        let mut settings = self.settings();
        settings.voice = voice;
        self.settings.save(&settings)?;
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        self.voice.invalidate();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::same_words;

    #[test]
    fn only_a_rearranged_name_counts_as_a_sort_name() {
        assert!(same_words("Beatles, The", "The Beatles"));
        assert!(same_words("West, Kanye", "Kanye West"));
        assert!(same_words("Eminem", "eminem"));
        // Another artist's sort name, picked up from a song on their album.
        assert!(!same_words("50 Cent", "Kanye West"));
        assert!(!same_words("50 Cent", "eminem"));
        assert!(!same_words("", "Kanye West"));
    }
}
