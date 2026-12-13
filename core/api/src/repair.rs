//! Library Repair in the app: reads albums' tags, runs the checks (`cadenza-repair`), keeps the
//! report, and applies chosen changes as one edit batch, so "Revert this run" is the edit
//! history's undo (docs/VOICE_AND_REPAIR.md).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use cadenza_ai::Feature;
use cadenza_repair::ai as repair_ai;
use cadenza_repair::musicbrainz::{self, Fetch, Verdict};
use cadenza_repair::{Album, Check, Confidence, Finding, Source, Style, Track};
use cadenza_repair::{acoustid, artwork, genre};
use serde::{Deserialize, Serialize};

use crate::edit::{PictureEdit, TrackEdit};
use crate::{ApiEvent, Cadenza, Error, Result};

/// MusicBrainz allows one request a second per client.
const MB_GAP: Duration = Duration::from_millis(1_100);
/// Candidate releases looked up per album.
const MB_CANDIDATES: usize = 3;
/// Requests per album, for the estimate: a search and the candidates.
/// The keychain entry for the AcoustID application key.
use crate::keys::ACOUSTID_KEY;

/// Search, candidate lookups, and the cover listing and image.
const MB_REQUESTS_PER_ALBUM: u64 = 1 + MB_CANDIDATES as u64 + 2;

/// HTTPS to MusicBrainz at its pace.
#[derive(Debug)]
struct Paced {
    user_agent: String,
    last: Mutex<Option<Instant>>,
}

impl Fetch for Paced {
    fn get(&self, url: &str) -> std::result::Result<(u16, String), String> {
        {
            let mut last = self.last.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(at) = *last {
                let since = at.elapsed();
                if since < MB_GAP {
                    std::thread::sleep(MB_GAP - since);
                }
            }
            *last = Some(Instant::now());
        }
        // "Busy" (503) is MusicBrainz asking for fewer requests: back off and try again a few
        // times before giving up on this one.
        let mut wait = MB_GAP * 2;
        let mut got = cadenza_ai::transport::get(url, &self.user_agent, Duration::from_secs(30));
        for _ in 0..4 {
            if !matches!(got, Ok((503, _))) {
                break;
            }
            std::thread::sleep(wait);
            wait *= 2;
            got = cadenza_ai::transport::get(url, &self.user_agent, Duration::from_secs(30));
            *self.last.lock().unwrap_or_else(PoisonError::into_inner) = Some(Instant::now());
        }
        got
    }

    fn get_bytes(&self, url: &str) -> std::result::Result<(u16, Vec<u8>), String> {
        // The Cover Art Archive has no published rate limit; one image at a time is enough.
        cadenza_ai::transport::get_bytes(url, &self.user_agent, Duration::from_secs(60), 16 << 20)
    }
}

/// Repair's settings on this device.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepairSettings {
    pub style: Style,
    /// Write sure (high-confidence) fixes as soon as they're found, from any check; only the
    /// others wait for Approve or Disapprove. On unless the owner turns it off. (Replaces the
    /// old opt-in `autoApply`, whose saved value is ignored.)
    pub apply_sure: bool,
    /// Look albums up on MusicBrainz. Off until the owner turns it on (it sends album titles,
    /// artists and track counts to musicbrainz.org).
    pub online: bool,
    /// Contact for MusicBrainz's user agent (they ask for one: an email or a web page).
    pub contact: String,
    /// Identify songs by their sound too: Chromaprint fingerprints computed here, looked up on
    /// AcoustID (sends each sampled song's fingerprint and duration; needs an AcoustID key).
    pub fingerprints: bool,
    /// Check newly added albums after each library scan; those with findings wait in the
    /// "Needs review" inbox. Off by default.
    pub check_imports: bool,
}

impl Default for RepairSettings {
    fn default() -> Self {
        Self {
            style: Style::default(),
            apply_sure: true,
            online: false,
            contact: String::new(),
            fingerprints: false,
            check_imports: false,
        }
    }
}

/// New albums with something to look at.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairInbox {
    /// Albums added after this (seconds since 1970) haven't been checked yet.
    pub since: i64,
    pub albums: Vec<InboxAlbum>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InboxAlbum {
    pub id: i64,
    pub title: String,
    /// Findings with changes, and flags.
    pub fixes: usize,
    pub flags: usize,
}

/// One run's findings.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RepairReport {
    /// When it was made (seconds since 1970); also its id.
    pub made_at: u64,
    pub albums: usize,
    pub tracks: usize,
    pub findings: Vec<Finding>,
    /// Album titles by id, for grouping the report.
    pub album_titles: BTreeMap<i64, String>,
    /// The edit batch each apply made, newest last.
    #[serde(default)]
    pub applied: Vec<i64>,
    /// Albums already looked up online, so a stopped run resumes where it was.
    #[serde(default)]
    pub identified: Vec<i64>,
    /// Albums whose text the AI has already looked at.
    #[serde(default)]
    pub tidied: Vec<i64>,
    /// Albums whose genre the AI has already been asked about.
    #[serde(default)]
    pub genres_checked: Vec<i64>,
    /// What became of each applied finding (by index), checked against the files once written.
    #[serde(default)]
    pub outcomes: BTreeMap<usize, Outcome>,
}

/// Where an applied finding stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum OutcomeState {
    /// Approved; written as soon as the tag writer is free.
    Approved,
    /// Turned down: never written.
    Dismissed,
    /// Sent to the tag writer; not yet checked.
    Writing,
    /// Every song now holds the new values.
    Applied,
    /// Some songs do, some don't.
    Partly,
    /// No song does.
    NotApplied,
}

/// An applied finding's result, from reading the files back after the write.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub state: OutcomeState,
    /// The edit batch that wrote it (undo).
    pub batch: i64,
    /// Songs now holding the new values, of those the finding changes.
    pub done: usize,
    pub total: usize,
    /// For a song that didn't take: what its file holds instead, or why it can't be written.
    pub note: Option<String>,
}

/// An online lookup in progress (or the last one's end).
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IdentifyStatus {
    /// What's running: "lookup" (MusicBrainz), "tidy" or "genres" (the AI).
    pub task: String,
    pub running: bool,
    pub done: usize,
    pub total: usize,
    /// Seconds left at MusicBrainz's pace.
    pub eta_secs: u64,
    pub matched: usize,
    pub close: usize,
    /// Of `matched`, albums where the AI chose between close releases.
    pub ai_chose: usize,
    pub error: Option<String>,
}

pub(crate) struct RepairState {
    report: Mutex<Option<RepairReport>>,
    file: PathBuf,
    status: Mutex<IdentifyStatus>,
    stop: AtomicBool,
    /// How lookups reach MusicBrainz; tests put recorded answers here.
    fetch: Mutex<Option<Arc<dyn Fetch + Send + Sync>>>,
    inbox: Mutex<RepairInbox>,
    inbox_file: PathBuf,
}

impl std::fmt::Debug for RepairState {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RepairState")
            .field("file", &self.file)
            .finish_non_exhaustive()
    }
}

/// Composer "spellings" guessed from other albums (an old local check that took a whole
/// credit list from one album for another) are set aside if still undecided: composers now
/// come only from MusicBrainz.
fn set_aside_composer_guesses(mut report: RepairReport) -> RepairReport {
    for (i, f) in report.findings.iter().enumerate() {
        if f.check == cadenza_repair::Check::ComposerVariant && !report.outcomes.contains_key(&i) {
            report.outcomes.insert(
                i,
                Outcome {
                    state: OutcomeState::Dismissed,
                    batch: 0,
                    done: 0,
                    total: songs(f).len(),
                    note: Some("Composers now come only from MusicBrainz".into()),
                },
            );
        }
    }
    report
}

impl RepairState {
    pub(crate) fn new(data_dir: &std::path::Path) -> RepairState {
        let file = data_dir.join("repair-report.json");
        let inbox_file = data_dir.join("repair-inbox.json");
        let inbox = std::fs::read(&inbox_file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        let report = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice::<RepairReport>(&b).ok())
            .map(set_aside_composer_guesses);
        RepairState {
            report: Mutex::new(report),
            file,
            status: Mutex::new(IdentifyStatus::default()),
            stop: AtomicBool::new(false),
            fetch: Mutex::new(None),
            inbox: Mutex::new(inbox),
            inbox_file,
        }
    }

    fn save_inbox(&self, inbox: &RepairInbox) {
        if let Ok(json) = serde_json::to_vec(inbox) {
            let tmp = self.inbox_file.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &self.inbox_file);
            }
        }
    }

    fn save(&self, report: &RepairReport) {
        if let Ok(json) = serde_json::to_vec(report) {
            let tmp = self.file.with_extension("json.tmp");
            if std::fs::write(&tmp, json).is_ok() {
                let _ = std::fs::rename(&tmp, &self.file);
            }
        }
    }
}

impl Cadenza {
    /// The albums' files as Repair sees them: tags, file names, durations, artwork sizes.
    fn read_albums(&self, ids: &[i64]) -> Result<(Vec<Album>, BTreeMap<i64, String>, usize)> {
        let mut albums = Vec::new();
        let mut titles = BTreeMap::new();
        let mut track_count = 0;
        for &id in ids {
            let track_ids = self.library.songs_of_album(id)?;
            if track_ids.is_empty() {
                continue;
            }
            let rows = self.library.tracks(&track_ids)?;
            let tags = self.editor.tags(&track_ids)?;
            let mut folder = String::new();
            let mut tracks = Vec::new();
            for t in tags {
                // Songs from cue sheets and read-only files can't be changed.
                if t.read_only.is_some() {
                    continue;
                }
                let path = PathBuf::from(&t.path);
                if folder.is_empty() {
                    folder = path
                        .parent()
                        .and_then(|p| p.file_name())
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default();
                }
                let duration_ms = rows
                    .iter()
                    .find(|r| r.id == t.track_id)
                    .map_or(0, |r| r.duration_ms.max(0) as u64);
                let art = t
                    .pictures
                    .iter()
                    .filter(|p| p.hash.is_some())
                    .map(|p| (p.width, p.height))
                    .max_by_key(|(w, h)| u64::from(*w) * u64::from(*h));
                tracks.push(Track {
                    id: t.track_id,
                    file_name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_default(),
                    fields: t.fields,
                    duration_ms,
                    art,
                });
            }
            if tracks.is_empty() {
                continue;
            }
            track_count += tracks.len();
            if let Some(r) = rows.first() {
                titles.insert(id, r.album.clone());
            }
            albums.push(Album { id, folder, tracks });
        }
        Ok((albums, titles, track_count))
    }

    /// Reads the albums' tags (all albums with `None`) and runs the checks. Network-free.
    pub fn repair_scan(&self, album_ids: Option<Vec<i64>>) -> Result<RepairReport> {
        let ids = match album_ids {
            Some(ids) => ids,
            None => self
                .library
                .voice_names()?
                .albums
                .into_iter()
                .map(|a| a.id)
                .collect(),
        };
        let (albums, titles, track_count) = self.read_albums(&ids)?;
        let settings = self.settings().repair;
        let findings = cadenza_repair::scan(&albums, &settings.style);
        let report = RepairReport {
            made_at: cadenza_ai::now(),
            albums: albums.len(),
            tracks: track_count,
            findings,
            album_titles: titles,
            applied: Vec::new(),
            identified: Vec::new(),
            tidied: Vec::new(),
            genres_checked: Vec::new(),
            outcomes: BTreeMap::new(),
        };
        self.repair.save(&report);
        *self
            .repair
            .report
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(report.clone());
        if settings.apply_sure {
            self.approve_sure(report.made_at)?;
            return self
                .repair_report()
                .ok_or_else(|| Error::Other("report missing".into()));
        }
        Ok(report)
    }

    /// The last run's report.
    pub fn repair_report(&self) -> Option<RepairReport> {
        self.repair
            .report
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    /// Writes the changes of the chosen findings (indexes into the report `made_at` names) as
    /// one edit batch; returns the batch, which the edit history can undo.
    pub fn repair_apply(&self, made_at: u64, findings: &[usize]) -> Result<i64> {
        let mut guard = self
            .repair
            .report
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let report = guard
            .as_mut()
            .filter(|r| r.made_at == made_at)
            .ok_or_else(|| Error::Other("That repair report is out of date; scan again".into()))?;
        if self.editor.status().running {
            return Err(Error::Other(
                "Still writing the last changes; apply again when they're saved".into(),
            ));
        }
        // In report order, so steps compose (an encoding fix, then a number stripped). Findings
        // already applied (or being written) aren't applied twice.
        let mut chosen: Vec<usize> = findings
            .iter()
            .copied()
            .filter(|i| {
                report.outcomes.get(i).is_none_or(|o| {
                    matches!(
                        o.state,
                        OutcomeState::NotApplied | OutcomeState::Partly | OutcomeState::Approved
                    )
                })
            })
            .collect();
        chosen.sort_unstable();
        chosen.dedup();
        let applying = chosen.clone();
        let mut per_track: BTreeMap<i64, BTreeMap<String, Vec<String>>> = BTreeMap::new();
        // Front covers (artwork-cache hashes) by track.
        let mut covers: BTreeMap<i64, String> = BTreeMap::new();
        let mut count = 0;
        for i in chosen {
            let Some(f) = report.findings.get(i) else {
                continue;
            };
            for c in &f.changes {
                if c.field == "picture" {
                    if let Some(hash) = c.after.first().and_then(|a| a.strip_prefix("front:")) {
                        covers.insert(c.track_id, hash.to_owned());
                        per_track.entry(c.track_id).or_default();
                        count += 1;
                    }
                    continue;
                }
                per_track
                    .entry(c.track_id)
                    .or_default()
                    .insert(c.field.clone(), c.after.clone());
                count += 1;
            }
        }
        if per_track.is_empty() {
            return Err(Error::Other("Nothing to change".into()));
        }
        let edits = per_track
            .into_iter()
            .map(|(track_id, fields)| TrackEdit {
                track_id,
                fields,
                pictures: covers
                    .get(&track_id)
                    .map(|hash| PictureEdit::SetFront { hash: hash.clone() }),
            })
            .collect();
        let description = format!(
            "Library Repair: {count} change{}",
            if count == 1 { "" } else { "s" }
        );
        let batch = self
            .editor
            .start(edits, &description, self.settings().tag_backups)?;
        report.applied.push(batch);
        for i in applying {
            let total = report.findings.get(i).map_or(0, |f| songs(f).len());
            report.outcomes.insert(
                i,
                Outcome {
                    state: OutcomeState::Writing,
                    batch,
                    done: 0,
                    total,
                    note: None,
                },
            );
        }
        self.repair.save(report);
        Ok(batch)
    }

    /// Reads back the files of findings still marked as being written (once the tag writer is
    /// done with their batch) and records what each now holds: applied, partly, or not.
    /// Reads back what was written (see `verify_writes`), then writes fixes approved while
    /// the tag writer was busy.
    pub fn repair_verify(&self, made_at: u64) -> Result<RepairReport> {
        self.verify_writes(made_at)?;
        self.write_approved(made_at)?;
        self.repair_report()
            .ok_or_else(|| Error::Other("The repair report went away".into()))
    }

    /// Approves (written now, or as soon as the last write finishes) or turns down one fix.
    pub fn repair_decide(
        &self,
        made_at: u64,
        finding: usize,
        approve: bool,
    ) -> Result<RepairReport> {
        {
            let mut guard = self
                .repair
                .report
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let report = guard
                .as_mut()
                .filter(|r| r.made_at == made_at)
                .ok_or_else(|| {
                    Error::Other("That repair report is out of date; scan again".into())
                })?;
            let f = report
                .findings
                .get(finding)
                .ok_or_else(|| Error::Other("No such fix".into()))?;
            if f.changes.is_empty() {
                return Err(Error::Other("That's a note, with nothing to change".into()));
            }
            let total = songs(f).len();
            if report
                .outcomes
                .get(&finding)
                .is_some_and(|o| matches!(o.state, OutcomeState::Writing | OutcomeState::Applied))
            {
                return Err(Error::Other("That fix is already applied".into()));
            }
            report.outcomes.insert(
                finding,
                Outcome {
                    state: if approve {
                        OutcomeState::Approved
                    } else {
                        OutcomeState::Dismissed
                    },
                    batch: 0,
                    done: 0,
                    total,
                    note: None,
                },
            );
            self.repair.save(report);
        }
        if approve {
            self.write_approved(made_at)?;
        }
        self.repair_report()
            .ok_or_else(|| Error::Other("The repair report went away".into()))
    }

    /// Takes back a decision not yet acted on: a turned-down fix, or an approved one still
    /// waiting to be written, goes back to review.
    pub fn repair_undecide(&self, made_at: u64, finding: usize) -> Result<RepairReport> {
        let mut guard = self
            .repair
            .report
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        let report = guard
            .as_mut()
            .filter(|r| r.made_at == made_at)
            .ok_or_else(|| Error::Other("That repair report is out of date; scan again".into()))?;
        if report
            .outcomes
            .get(&finding)
            .is_some_and(|o| matches!(o.state, OutcomeState::Dismissed | OutcomeState::Approved))
        {
            report.outcomes.remove(&finding);
            self.repair.save(report);
        }
        Ok(report.clone())
    }

    /// With "apply sure fixes" on, approves every sure fix nobody has decided on yet and writes
    /// it (now, or after the write in progress).
    fn approve_sure(&self, made_at: u64) -> Result<()> {
        if !self.settings().repair.apply_sure {
            return Ok(());
        }
        {
            let mut guard = self
                .repair
                .report
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let Some(report) = guard.as_mut().filter(|r| r.made_at == made_at) else {
                return Ok(());
            };
            let sure: Vec<(usize, usize)> = report
                .findings
                .iter()
                .enumerate()
                .filter(|(i, f)| {
                    f.confidence == Confidence::High
                        && !f.changes.is_empty()
                        && !report.outcomes.contains_key(i)
                })
                .map(|(i, f)| (i, songs(f).len()))
                .collect();
            if sure.is_empty() {
                return Ok(());
            }
            for (i, total) in sure {
                report.outcomes.insert(
                    i,
                    Outcome {
                        state: OutcomeState::Approved,
                        batch: 0,
                        done: 0,
                        total,
                        note: None,
                    },
                );
            }
            self.repair.save(report);
        }
        self.write_approved(made_at)
    }

    /// Writes approved fixes as one batch, if the tag writer is free.
    fn write_approved(&self, made_at: u64) -> Result<()> {
        if self.editor.status().running {
            return Ok(());
        }
        let waiting: Vec<usize> = self
            .repair_report()
            .filter(|r| r.made_at == made_at)
            .map(|r| {
                r.outcomes
                    .iter()
                    .filter(|(_, o)| o.state == OutcomeState::Approved)
                    .map(|(i, _)| *i)
                    .collect()
            })
            .unwrap_or_default();
        if waiting.is_empty() {
            return Ok(());
        }
        match self.repair_apply(made_at, &waiting) {
            Ok(_) => Ok(()),
            // Started by someone else a moment ago: these wait for the next check.
            Err(_) if self.editor.status().running => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// Reads the files of finished writes back and records, per fix, whether it took.
    fn verify_writes(&self, made_at: u64) -> Result<RepairReport> {
        let writing = self.editor.status();
        let report = self
            .repair_report()
            .filter(|r| r.made_at == made_at)
            .ok_or_else(|| Error::Other("That repair report is out of date; scan again".into()))?;
        let due: Vec<usize> = report
            .outcomes
            .iter()
            .filter(|(_, o)| {
                o.state == OutcomeState::Writing
                    && !(writing.running && writing.batch == Some(o.batch))
            })
            .map(|(i, _)| *i)
            .collect();
        if due.is_empty() {
            return Ok(report);
        }
        // Per batch, each song's final value per field: a later finding in the same batch may
        // have changed what an earlier one wrote (an encoding fix, then a number stripped).
        let mut expect: BTreeMap<(i64, String), Vec<String>> = BTreeMap::new();
        let mut order: Vec<usize> = report
            .outcomes
            .iter()
            .filter(|(_, o)| !matches!(o.state, OutcomeState::Approved | OutcomeState::Dismissed))
            .map(|(i, _)| *i)
            .collect();
        order.sort_unstable();
        for i in &order {
            if let Some(f) = report.findings.get(*i) {
                for c in &f.changes {
                    expect.insert((c.track_id, c.field.clone()), c.after.clone());
                }
            }
        }
        let ids: Vec<i64> = due
            .iter()
            .filter_map(|i| report.findings.get(*i))
            .flat_map(songs)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let files: BTreeMap<i64, crate::edit::TrackTags> = self
            .editor
            .tags(&ids)?
            .into_iter()
            .map(|t| (t.track_id, t))
            .collect();
        let mut results = Vec::new();
        for i in due {
            let Some(f) = report.findings.get(i) else {
                continue;
            };
            let mut done = 0;
            let mut note = None;
            let tracks = songs(f);
            for id in &tracks {
                let Some(file) = files.get(id) else {
                    note.get_or_insert_with(|| "a song is no longer in the library".to_owned());
                    continue;
                };
                let mut ok = true;
                for c in f.changes.iter().filter(|c| c.track_id == *id) {
                    let want = expect
                        .get(&(c.track_id, c.field.clone()))
                        .unwrap_or(&c.after);
                    if !holds(file, &c.field, want) {
                        ok = false;
                        note.get_or_insert_with(|| {
                            if let Some(why) = &file.read_only {
                                format!("can't write {}: {why}", file_name(&file.path))
                            } else if c.field == "picture" {
                                format!("{} still has its old cover", file_name(&file.path))
                            } else {
                                let has = file.fields.get(&c.field).cloned().unwrap_or_default();
                                format!(
                                    "{} has {} “{}”, not “{}”",
                                    file_name(&file.path),
                                    c.field,
                                    if has.is_empty() {
                                        "(empty)".to_owned()
                                    } else {
                                        has.join("; ")
                                    },
                                    want.join("; ")
                                )
                            }
                        });
                    }
                }
                if ok {
                    done += 1;
                }
            }
            let total = tracks.len();
            let state = if done == total {
                OutcomeState::Applied
            } else if done == 0 {
                OutcomeState::NotApplied
            } else {
                OutcomeState::Partly
            };
            results.push((
                i,
                state,
                done,
                total,
                if state == OutcomeState::Applied {
                    None
                } else {
                    note
                },
            ));
        }
        let mut guard = self
            .repair
            .report
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(r) = guard.as_mut().filter(|r| r.made_at == made_at) {
            for (i, state, done, total, note) in results {
                if let Some(o) = r.outcomes.get_mut(&i) {
                    *o = Outcome {
                        state,
                        batch: o.batch,
                        done,
                        total,
                        note,
                    };
                }
            }
            self.repair.save(r);
        }
        drop(guard);
        self.repair_report()
            .ok_or_else(|| Error::Other("The repair report went away".into()))
    }

    /// Undoes the report's last apply (the whole batch) and forgets its outcomes, so its
    /// findings can be applied again. Returns the undo's own batch.
    pub fn repair_undo(&self, made_at: u64) -> Result<i64> {
        let batch = self
            .repair_report()
            .filter(|r| r.made_at == made_at)
            .and_then(|r| r.applied.last().copied())
            .ok_or_else(|| Error::Other("Nothing applied to undo".into()))?;
        let undo = self.undo_edit(batch)?;
        let mut guard = self
            .repair
            .report
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(r) = guard.as_mut().filter(|r| r.made_at == made_at) {
            r.applied.retain(|b| *b != batch);
            r.outcomes.retain(|_, o| o.batch != batch);
            self.repair.save(r);
        }
        Ok(undo)
    }

    /// Releases a few of the album's songs are on, by their sound: Chromaprint fingerprints
    /// computed here and looked up on AcoustID. Songs that can't be decoded are skipped; an
    /// AcoustID error (a bad key) stops the run.
    fn releases_by_sound(
        &self,
        album: &Album,
        key: &str,
        fetch: &(dyn Fetch + Send + Sync),
    ) -> std::result::Result<Vec<String>, String> {
        let ids: Vec<i64> = acoustid::pick(album.tracks.len())
            .into_iter()
            .map(|i| album.tracks[i].id)
            .collect();
        let paths = self.editor.tags(&ids).map_err(|e| e.to_string())?;
        let mut songs = Vec::new();
        for t in paths {
            let Ok((fp, secs)) = fingerprint(std::path::Path::new(&t.path)) else {
                continue;
            };
            let (status, body) = fetch.get(&acoustid::lookup_url(key, secs, &fp))?;
            if status != 200 && status != 400 {
                return Err(format!("AcoustID answered {status}"));
            }
            songs.extend(acoustid::parse(&body)?);
        }
        Ok(acoustid::releases(&songs, 3))
    }

    /// Saves (or with `None` removes) the AcoustID application key, in the same keychain as
    /// the AI keys. Never in settings or logs.
    pub fn set_acoustid_key(&self, key: Option<&str>) -> Result<()> {
        let ai = self.ai();
        match key.map(str::trim).filter(|k| !k.is_empty()) {
            Some(k) => ai.secrets().set(ACOUSTID_KEY, k),
            None => ai.secrets().delete(ACOUSTID_KEY),
        }
        .map_err(Error::Other)?;
        self.keys
            .touched(ACOUSTID_KEY, cadenza_sync::hlc::wall_ms());
        Ok(())
    }

    pub fn has_acoustid_key(&self) -> bool {
        self.ai().secrets().has(ACOUSTID_KEY)
    }

    /// The matched release's front cover from the Cover Art Archive, compared with the album's
    /// own. `None` when the release has no cover, it can't be read, or nothing needs doing.
    fn repair_cover(
        &self,
        album: &Album,
        release: &str,
        fetch: &(dyn Fetch + Send + Sync),
        min_px: u32,
    ) -> Option<Finding> {
        let (status, listing) = fetch.get(&artwork::release_url(release)).ok()?;
        if status != 200 {
            return None;
        }
        let url = artwork::front_url(&listing)?;
        let (status, bytes) = fetch.get_bytes(&url).ok()?;
        if status != 200 {
            return None;
        }
        let found = picture_hash(&image::load_from_memory(&bytes).ok()?);
        let stored = self.library.store_artwork(&bytes).ok()??;
        // The album's largest embedded picture.
        let ids: Vec<i64> = album.tracks.iter().map(|t| t.id).collect();
        let current = self
            .editor
            .tags(&ids)
            .ok()?
            .into_iter()
            .flat_map(|t| t.pictures)
            .filter_map(|p| Some((p.hash?, p.width, p.height)))
            .max_by_key(|(_, w, h)| u64::from(*w) * u64::from(*h))
            .and_then(|(hash, width, height)| {
                let path = self.library.artwork_thumbnail(&hash, 256).ok()?;
                let mut pic = picture_hash(&image::open(path).ok()?);
                (pic.width, pic.height) = (width, height);
                Some(pic)
            });
        artwork::decide(album, release, current, found, &stored.hash, min_px)
    }

    /// When several releases fit about as well, asks the Repair AI (if one is set up) to pick
    /// one. It chooses only among the candidates; the values still come from MusicBrainz.
    /// `None` when there's no AI, it abstains, or the request fails (the flag stays instead).
    fn ai_choose_release(
        &self,
        album: &Album,
        candidates: &[(musicbrainz::Release, f64)],
    ) -> Option<Finding> {
        let ai = self.ai();
        if !ai.available(Feature::Repair) {
            return None;
        }
        let releases: Vec<musicbrainz::Release> =
            candidates.iter().map(|(r, _)| r.clone()).collect();
        let scores: Vec<f64> = candidates.iter().map(|(_, s)| *s).collect();
        let ask = repair_ai::request(album, &releases, &ai.config());
        let answer = ai
            .ask(
                Feature::Repair,
                &ask,
                &repair_ai::summary(album, releases.len()),
                true,
            )
            .ok()?;
        let (i, confidence, why) = repair_ai::choice(&answer.value, &scores)?;
        let original = self.settings().repair.style.original_year;
        let mut f = musicbrainz::propose_styled(album, &releases[i], confidence, original)?;
        f.reason = format!(
            "AI chose between {} close releases: {why}. {}",
            releases.len(),
            f.reason
        );
        Some(f)
    }

    /// Looks the report's albums up on MusicBrainz, adding a finding for each match (and a flag
    /// where several releases fit about as well). Blocking: about four seconds an album, with
    /// progress as [`ApiEvent::RepairProgress`]. Resumes after albums already looked up;
    /// [`Cadenza::repair_stop`] stops after the current album.
    pub fn repair_identify(&self, made_at: u64) -> Result<RepairReport> {
        let settings = self.settings().repair;
        if !settings.online {
            return Err(Error::Other(
                "Turn on MusicBrainz lookups in Library Repair first".into(),
            ));
        }
        let report = self
            .repair_report()
            .filter(|r| r.made_at == made_at)
            .ok_or_else(|| Error::Other("That repair report is out of date; scan again".into()))?;
        let todo: Vec<i64> = report
            .album_titles
            .keys()
            .copied()
            .filter(|id| !report.identified.contains(id))
            .collect();
        let fetch: Arc<dyn Fetch + Send + Sync> = self
            .repair
            .fetch
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
            .unwrap_or_else(|| {
                let contact = if settings.contact.trim().is_empty() {
                    "personal music player".to_owned()
                } else {
                    settings.contact.trim().to_owned()
                };
                Arc::new(Paced {
                    user_agent: format!("Cadenza/{} ( {contact} )", env!("CARGO_PKG_VERSION")),
                    last: Mutex::new(None),
                })
            });
        self.repair.stop.store(false, Ordering::Release);
        let acoustid_key = settings
            .fingerprints
            .then(|| self.ai().secrets().get(ACOUSTID_KEY))
            .flatten()
            .filter(|k| !k.trim().is_empty());
        let per_album = MB_REQUESTS_PER_ALBUM
            + if acoustid_key.is_some() {
                acoustid::SONGS_PER_ALBUM as u64
            } else {
                0
            };
        // Genre spellings in use, so a proposed genre is written the library's way.
        let library: BTreeMap<String, usize> = self
            .library
            .browse(None, None)?
            .genres
            .into_iter()
            .filter(|g| !g.name.is_empty())
            .map(|g| (g.name, usize::try_from(g.album_count).unwrap_or(0)))
            .collect();
        let total = todo.len();
        let mut status = IdentifyStatus {
            task: "lookup".into(),
            running: true,
            total,
            eta_secs: total as u64 * per_album * MB_GAP.as_secs().max(1),
            ..IdentifyStatus::default()
        };
        self.repair_progress(&status);
        for (i, id) in todo.iter().enumerate() {
            if self.repair.stop.load(Ordering::Acquire) {
                break;
            }
            let (albums, _, _) = self.read_albums(&[*id])?;
            let mut found = Vec::new();
            let by_sound = match (albums.first(), acoustid_key.as_deref()) {
                (Some(album), Some(key)) => {
                    match self.releases_by_sound(album, key, fetch.as_ref()) {
                        Ok(ids) => ids,
                        Err(e) => {
                            status.error = Some(e);
                            break;
                        }
                    }
                }
                _ => Vec::new(),
            };
            if let Some(album) = albums.first() {
                match musicbrainz::identify_with(album, fetch.as_ref(), MB_CANDIDATES, &by_sound) {
                    Ok(Verdict::Match { release, .. }) => {
                        if let Some(f) = musicbrainz::propose_styled(
                            album,
                            &release,
                            Confidence::High,
                            settings.style.original_year,
                        ) {
                            found.push(f);
                        }
                        found.extend(genre::from_musicbrainz(
                            album,
                            &release,
                            &settings.style,
                            &library,
                        ));
                        status.matched += 1;
                    }
                    Ok(Verdict::Close { candidates }) => {
                        // Close candidates are usually pressings of one album: where they agree
                        // on the genre, it doesn't matter which one the files are.
                        let verdicts: Vec<_> = candidates
                            .iter()
                            .map(|(r, _)| genre::from_release(r).map(|v| v.family))
                            .collect();
                        if verdicts.first().is_some_and(Option::is_some)
                            && verdicts.windows(2).all(|w| w[0] == w[1])
                        {
                            found.extend(genre::from_musicbrainz(
                                album,
                                &candidates[0].0,
                                &settings.style,
                                &library,
                            ));
                        }
                        if let Some(f) = self.ai_choose_release(album, &candidates) {
                            found.push(f);
                            status.matched += 1;
                            status.ai_chose += 1;
                        } else {
                            let names: Vec<String> = candidates
                                .iter()
                                .map(|(r, score)| {
                                    format!(
                                        "{} ({}{}, {:.0}%)",
                                        r.title,
                                        r.date.clone().unwrap_or_default(),
                                        r.country
                                            .as_ref()
                                            .map(|c| format!(" {c}"))
                                            .unwrap_or_default(),
                                        score * 100.0
                                    )
                                })
                                .collect();
                            found.push(Finding {
                                album_id: album.id,
                                check: Check::Identified,
                                confidence: Confidence::Low,
                                source: Source::MusicBrainz {
                                    release: candidates
                                        .first()
                                        .map(|(r, _)| r.id.clone())
                                        .unwrap_or_default(),
                                },
                                reason: format!(
                                    "Several MusicBrainz releases fit about as well: {}",
                                    names.join("; ")
                                ),
                                changes: vec![],
                                tracks: album.tracks.iter().map(|t| t.id).collect(),
                            });
                            status.close += 1;
                        }
                    }
                    Ok(Verdict::None) => {}
                    Err(e) => {
                        status.error = Some(e);
                        break;
                    }
                }
            }
            // The matched release's cover, compared with the album's own.
            if let Some(album) = albums.first() {
                let matched = found.iter().find_map(|f| match &f.source {
                    Source::MusicBrainz { release }
                        if f.check == Check::Identified && !f.changes.is_empty() =>
                    {
                        Some(release.clone())
                    }
                    _ => None,
                });
                if let Some(release) = matched {
                    let min_px = settings.style.min_artwork_px;
                    found.extend(self.repair_cover(album, &release, fetch.as_ref(), min_px));
                }
            }
            {
                let mut guard = self
                    .repair
                    .report
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner);
                if let Some(r) = guard.as_mut().filter(|r| r.made_at == made_at) {
                    r.findings.extend(found);
                    r.identified.push(*id);
                    self.repair.save(r);
                }
            }
            self.approve_sure(made_at)?;
            status.done = i + 1;
            status.eta_secs = (total - status.done) as u64 * MB_REQUESTS_PER_ALBUM;
            self.repair_progress(&status);
        }
        status.running = false;
        self.repair_progress(&status);
        self.repair_report()
            .ok_or_else(|| Error::Other("report missing".into()))
    }

    /// Stops an online lookup after the current album; it resumes from there next time.
    /// Asks the Repair AI to tidy text (capitals, spacing, "feat.") on albums whose text looks
    /// untidy. Only reformatting with the same words survives; findings are medium, never
    /// applied without review. Blocking: one request per such album. Resumes after albums
    /// already tidied; [`Cadenza::repair_stop`] stops after the current album.
    pub fn repair_tidy(&self, made_at: u64) -> Result<RepairReport> {
        let ai = self.ai();
        if !ai.available(Feature::Repair) {
            return Err(Error::Other(
                "Set up an AI for Library Repair in Settings → AI first".into(),
            ));
        }
        let report = self
            .repair_report()
            .filter(|r| r.made_at == made_at)
            .ok_or_else(|| Error::Other("That repair report is out of date; scan again".into()))?;
        let style = self.settings().repair.style;
        let todo: Vec<i64> = report
            .album_titles
            .keys()
            .copied()
            .filter(|id| !report.tidied.contains(id))
            .collect();
        self.repair.stop.store(false, Ordering::Release);
        let mut status = IdentifyStatus {
            task: "tidy".into(),
            running: true,
            total: todo.len(),
            ..IdentifyStatus::default()
        };
        self.repair_progress(&status);
        let result = self.tidy_albums(made_at, &todo, &style, &mut status);
        status.running = false;
        if let Err(e) = &result {
            status.error = Some(e.to_string());
        }
        self.repair_progress(&status);
        result?;
        self.repair_report()
            .ok_or_else(|| Error::Other("The repair report went away".into()))
    }

    fn tidy_albums(
        &self,
        made_at: u64,
        todo: &[i64],
        style: &Style,
        status: &mut IdentifyStatus,
    ) -> Result<()> {
        let ai = self.ai();
        let style = style.clone();
        for &id in todo {
            if self.repair.stop.load(Ordering::Acquire) {
                break;
            }
            let (albums, _, _) = self.read_albums(&[id])?;
            let mut found = Vec::new();
            if let Some(album) = albums.first().filter(|a| repair_ai::wants_tidy(a, &style)) {
                let items = repair_ai::tidy_items(album);
                let ask = repair_ai::tidy_request(&items, &style, &ai.config());
                let answer = ai
                    .ask(
                        Feature::Repair,
                        &ask,
                        &repair_ai::tidy_summary(items.len()),
                        true,
                    )
                    .map_err(|e| Error::Other(e.to_string()))?;
                found.extend(repair_ai::tidy_finding(
                    album,
                    &items,
                    &answer.value,
                    &answer.model,
                ));
            }
            let mut guard = self
                .repair
                .report
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(r) = guard.as_mut().filter(|r| r.made_at == made_at) {
                status.matched += found.len();
                r.findings.extend(found);
                r.tidied.push(id);
                self.repair.save(r);
            }
            drop(guard);
            status.done += 1;
            self.repair_progress(status);
        }
        Ok(())
    }

    /// Asks the Repair AI for the broad genre of albums whose genre nothing else settled
    /// (MusicBrainz's votes, a soundtrack title), [`GENRE_BATCH`](repair_ai::GENRE_BATCH)
    /// albums a request; a finding for each album whose genre is in another family. Findings
    /// are medium, never applied unreviewed. Resumes after albums already asked about;
    /// [`Cadenza::repair_stop`] stops after the current request.
    pub fn repair_genres(&self, made_at: u64) -> Result<RepairReport> {
        let ai = self.ai();
        if !ai.available(Feature::Repair) {
            return Err(Error::Other(
                "Set up an AI for Library Repair in Settings → AI first".into(),
            ));
        }
        let report = self
            .repair_report()
            .filter(|r| r.made_at == made_at)
            .ok_or_else(|| Error::Other("That repair report is out of date; scan again".into()))?;
        let style = self.settings().repair.style;
        let settled: Vec<i64> = report
            .findings
            .iter()
            .filter(|f| f.check == Check::Genre && !f.changes.is_empty())
            .map(|f| f.album_id)
            .collect();
        let todo: Vec<i64> = report
            .album_titles
            .keys()
            .copied()
            .filter(|id| !report.genres_checked.contains(id) && !settled.contains(id))
            .collect();
        let library: BTreeMap<String, usize> = self
            .library
            .browse(None, None)?
            .genres
            .into_iter()
            .filter(|g| !g.name.is_empty())
            .map(|g| (g.name, usize::try_from(g.album_count).unwrap_or(0)))
            .collect();
        self.repair.stop.store(false, Ordering::Release);
        let mut status = IdentifyStatus {
            task: "genres".into(),
            running: true,
            total: todo.len(),
            ..IdentifyStatus::default()
        };
        self.repair_progress(&status);
        let result = self.genre_albums(made_at, &todo, &style, &library, &mut status);
        status.running = false;
        if let Err(e) = &result {
            status.error = Some(e.to_string());
        }
        self.repair_progress(&status);
        result?;
        self.repair_report()
            .ok_or_else(|| Error::Other("The repair report went away".into()))
    }

    fn genre_albums(
        &self,
        made_at: u64,
        todo: &[i64],
        style: &Style,
        library: &BTreeMap<String, usize>,
        status: &mut IdentifyStatus,
    ) -> Result<()> {
        let ai = self.ai();
        for batch in todo.chunks(repair_ai::GENRE_BATCH) {
            if self.repair.stop.load(Ordering::Acquire) {
                break;
            }
            let (albums, _, _) = self.read_albums(batch)?;
            let items = repair_ai::genre_items(&albums);
            let mut found = Vec::new();
            if !items.is_empty() {
                let ask = repair_ai::genre_request(&items, &ai.config());
                let answer = ai
                    .ask(
                        Feature::Repair,
                        &ask,
                        &repair_ai::genre_summary(items.len()),
                        true,
                    )
                    .map_err(|e| Error::Other(e.to_string()))?;
                found = repair_ai::genre_findings(
                    &albums,
                    &items,
                    &answer.value,
                    &answer.model,
                    style,
                    library,
                );
            }
            let mut guard = self
                .repair
                .report
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            if let Some(r) = guard.as_mut().filter(|r| r.made_at == made_at) {
                status.matched += found.len();
                r.findings.extend(found);
                r.genres_checked.extend_from_slice(batch);
                self.repair.save(r);
            }
            drop(guard);
            status.done += batch.len();
            self.repair_progress(status);
        }
        Ok(())
    }

    /// Checks albums added since the last call (no network), and returns the inbox: the new
    /// albums with something to review. Cheap when nothing is new; the UI calls it after scans.
    pub fn repair_inbox(&self) -> Result<RepairInbox> {
        let settings = self.settings().repair;
        let mut inbox = self
            .repair
            .inbox
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if settings.check_imports {
            let checked_at = cadenza_ai::now() as i64;
            let new = self.library.albums_added_since(inbox.since)?;
            if !new.is_empty() {
                let (albums, titles, _) = self.read_albums(&new)?;
                for album in &albums {
                    let findings =
                        cadenza_repair::scan(std::slice::from_ref(album), &settings.style);
                    let fixes = findings.iter().filter(|f| !f.changes.is_empty()).count();
                    let flags = findings.len() - fixes;
                    if findings.is_empty() || inbox.albums.iter().any(|a| a.id == album.id) {
                        continue;
                    }
                    inbox.albums.push(InboxAlbum {
                        id: album.id,
                        title: titles.get(&album.id).cloned().unwrap_or_default(),
                        fixes,
                        flags,
                    });
                }
            }
            inbox.since = checked_at;
            *self
                .repair
                .inbox
                .lock()
                .unwrap_or_else(PoisonError::into_inner) = inbox.clone();
            self.repair.save_inbox(&inbox);
        }
        Ok(inbox)
    }

    /// Makes a report of the inbox's albums (as [`Cadenza::repair_scan`] does for them) and
    /// empties the inbox.
    pub fn repair_review_inbox(&self) -> Result<RepairReport> {
        let ids: Vec<i64> = {
            let inbox = self
                .repair
                .inbox
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            inbox.albums.iter().map(|a| a.id).collect()
        };
        if ids.is_empty() {
            return Err(Error::Other("Nothing is waiting for review".into()));
        }
        let report = self.repair_scan(Some(ids))?;
        let mut inbox = self
            .repair
            .inbox
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        inbox.albums.clear();
        self.repair.save_inbox(&inbox);
        Ok(report)
    }

    pub fn repair_stop(&self) {
        self.repair.stop.store(true, Ordering::Release);
    }

    pub fn repair_status(&self) -> IdentifyStatus {
        self.repair
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }

    fn repair_progress(&self, status: &IdentifyStatus) {
        *self
            .repair
            .status
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = status.clone();
        (self.scanner.emit)(ApiEvent::RepairProgress {
            status: status.clone(),
        });
    }

    /// Tests: answer MusicBrainz lookups from recordings.
    pub fn replace_repair_fetch(&self, fetch: Arc<dyn Fetch + Send + Sync>) {
        *self
            .repair
            .fetch
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(fetch);
    }

    pub fn repair_settings(&self) -> RepairSettings {
        self.settings().repair
    }

    pub fn set_repair_settings(&self, repair: RepairSettings) -> Result<()> {
        let mut settings = self.settings();
        if repair.check_imports && !settings.repair.check_imports {
            // Start from now: turning it on doesn't put the whole library in the inbox.
            let mut inbox = self
                .repair
                .inbox
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            inbox.since = cadenza_ai::now() as i64;
            self.repair.save_inbox(&inbox);
        }
        settings.repair = repair;
        self.settings.save(&settings)?;
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        Ok(())
    }
}

/// A picture's size and difference hash.
fn picture_hash(img: &image::DynamicImage) -> artwork::Pic {
    let small = img
        .resize_exact(9, 8, image::imageops::FilterType::Triangle)
        .to_luma8();
    let mut grey = [0u8; 72];
    grey.copy_from_slice(small.as_raw());
    artwork::Pic {
        width: img.width(),
        height: img.height(),
        hash: artwork::dhash(&grey),
    }
}

/// A song's Chromaprint fingerprint (its first two minutes, as `fpcalc` does) in AcoustID's
/// text form, and its length in whole seconds.
pub(crate) fn fingerprint(path: &std::path::Path) -> std::result::Result<(String, u64), String> {
    use cadenza_decode::{Chunk, SampleFormat};
    use rusty_chromaprint::{Configuration, FingerprintCompressor, Fingerprinter};
    let mut dec = cadenza_decode::open(path).map_err(|e| e.to_string())?;
    let spec = dec.spec().clone();
    let channels = u32::from(spec.channels.max(1));
    if matches!(spec.format, SampleFormat::Dsd) {
        return Err("DSD isn't fingerprinted".into());
    }
    let config = Configuration::preset_test2();
    let mut fp = Fingerprinter::new(&config);
    fp.start(spec.sample_rate, channels)
        .map_err(|e| format!("{e:?}"))?;
    let limit = u64::from(acoustid::SECONDS) * u64::from(spec.sample_rate);
    let mut frames = 0u64;
    let mut buf: Vec<i16> = Vec::new();
    while let Some(chunk) = dec.next_chunk().map_err(|e| e.to_string())? {
        buf.clear();
        match (chunk, spec.format) {
            (Chunk::Int(s), SampleFormat::Int(bits)) => {
                let bits = u32::from(bits.clamp(1, 32));
                buf.extend(s.iter().map(|&v| {
                    if bits > 16 {
                        (v >> (bits - 16)) as i16
                    } else {
                        (v << (16 - bits)) as i16
                    }
                }));
            }
            (Chunk::Float(s), _) => {
                buf.extend(s.iter().map(|&v| (v.clamp(-1.0, 1.0) * 32767.0) as i16));
            }
            _ => return Err("unsupported samples".into()),
        }
        let n = (buf.len() / channels as usize) as u64;
        let keep = n.min(limit.saturating_sub(frames));
        fp.consume(&buf[..(keep as usize) * channels as usize]);
        frames += keep;
        if frames >= limit {
            break;
        }
    }
    fp.finish();
    let print = fp.fingerprint();
    if print.is_empty() {
        return Err("too short to fingerprint".into());
    }
    let compressed = FingerprintCompressor::from(&config).compress(print);
    let secs = spec
        .total_frames
        .map(|f| f / u64::from(spec.sample_rate.max(1)))
        .unwrap_or(frames / u64::from(spec.sample_rate.max(1)));
    Ok((acoustid::encode(&compressed), secs))
}

/// The songs a finding changes, each once.
fn songs(f: &Finding) -> Vec<i64> {
    let mut ids: Vec<i64> = f.changes.iter().map(|c| c.track_id).collect();
    ids.sort_unstable();
    ids.dedup();
    ids
}

fn file_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map_or_else(|| path.to_owned(), |n| n.to_string_lossy().into_owned())
}

/// Whether a file holds a change's new value. Numbers compare as numbers ("3" and "03/12" are
/// both track 3); text compares exactly, ignoring surrounding spaces.
fn holds(file: &crate::edit::TrackTags, field: &str, want: &[String]) -> bool {
    if field == "picture" {
        let Some(hash) = want.first().and_then(|w| w.strip_prefix("front:")) else {
            return true;
        };
        return file
            .pictures
            .iter()
            .any(|p| p.picture_type == 3 && p.hash.as_deref() == Some(hash));
    }
    let has: Vec<String> = file
        .fields
        .get(field)
        .cloned()
        .unwrap_or_default()
        .into_iter()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .collect();
    let want: Vec<String> = want
        .iter()
        .map(|v| v.trim().to_owned())
        .filter(|v| !v.is_empty())
        .collect();
    if matches!(
        field,
        "tracknumber" | "tracktotal" | "discnumber" | "disctotal"
    ) {
        let num = |v: &[String]| {
            v.first()
                .and_then(|x| x.split('/').next())
                .and_then(|x| x.trim().parse::<u32>().ok())
        };
        return num(&has) == num(&want);
    }
    has == want
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadenza_repair::{Change, Check, Source};

    fn finding(check: Check) -> Finding {
        Finding {
            album_id: 1,
            check,
            confidence: Confidence::Medium,
            source: Source::Library,
            reason: String::new(),
            changes: vec![Change {
                track_id: 7,
                field: "composer".into(),
                before: vec!["A. Young".into()],
                after: vec!["Drake, Shawn Carter & A. Young".into()],
            }],
            tracks: vec![7],
        }
    }

    #[test]
    fn saved_composer_guesses_are_set_aside() {
        let mut report = RepairReport {
            made_at: 1,
            albums: 1,
            tracks: 1,
            findings: vec![
                finding(Check::ComposerVariant),
                finding(Check::ComposerVariant),
                finding(Check::Genre),
            ],
            album_titles: BTreeMap::new(),
            applied: Vec::new(),
            identified: Vec::new(),
            tidied: Vec::new(),
            genres_checked: Vec::new(),
            outcomes: BTreeMap::new(),
        };
        // One was already approved and written: left as it is.
        report.outcomes.insert(
            1,
            Outcome {
                state: OutcomeState::Applied,
                batch: 3,
                done: 1,
                total: 1,
                note: None,
            },
        );
        let r = set_aside_composer_guesses(report);
        assert_eq!(r.outcomes[&0].state, OutcomeState::Dismissed);
        assert_eq!(r.outcomes[&1].state, OutcomeState::Applied);
        assert!(!r.outcomes.contains_key(&2));
    }
}
