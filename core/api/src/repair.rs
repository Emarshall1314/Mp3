//! Library Repair in the app: reads albums' tags, runs the checks (`cadenza-repair`), keeps the
//! report, and applies chosen changes as one edit batch, so "Revert this run" is the edit
//! history's undo (docs/VOICE_AND_REPAIR.md).

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};

use cadenza_repair::{Album, Confidence, Finding, Style, Track};
use serde::{Deserialize, Serialize};

use crate::edit::TrackEdit;
use crate::{Cadenza, Error, Result};

/// Repair's settings on this device.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct RepairSettings {
    pub style: Style,
    /// Apply high-confidence changes without review. Off unless the owner turns it on.
    pub auto_apply: bool,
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
}

#[derive(Debug)]
pub(crate) struct RepairState {
    report: Mutex<Option<RepairReport>>,
    file: PathBuf,
}

impl RepairState {
    pub(crate) fn new(data_dir: &std::path::Path) -> RepairState {
        let file = data_dir.join("repair-report.json");
        let report = std::fs::read(&file)
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok());
        RepairState {
            report: Mutex::new(report),
            file,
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
        let mut albums = Vec::new();
        let mut titles = BTreeMap::new();
        let mut track_count = 0;
        for id in ids {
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
        let settings = self.settings().repair;
        let findings = cadenza_repair::scan(&albums, &settings.style);
        let report = RepairReport {
            made_at: cadenza_ai::now(),
            albums: albums.len(),
            tracks: track_count,
            findings,
            album_titles: titles,
            applied: Vec::new(),
        };
        self.repair.save(&report);
        *self
            .repair
            .report
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some(report.clone());
        if settings.auto_apply {
            let high: Vec<usize> = report
                .findings
                .iter()
                .enumerate()
                .filter(|(_, f)| f.confidence == Confidence::High && !f.changes.is_empty())
                .map(|(i, _)| i)
                .collect();
            if !high.is_empty() {
                self.repair_apply(report.made_at, &high)?;
                return self
                    .repair_report()
                    .ok_or_else(|| Error::Other("report missing".into()));
            }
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
        // In report order, so steps compose (an encoding fix, then a number stripped).
        let mut chosen: Vec<usize> = findings.to_vec();
        chosen.sort_unstable();
        chosen.dedup();
        let mut per_track: BTreeMap<i64, BTreeMap<String, Vec<String>>> = BTreeMap::new();
        let mut count = 0;
        for i in chosen {
            let Some(f) = report.findings.get(i) else {
                continue;
            };
            for c in &f.changes {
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
                pictures: None,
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
        self.repair.save(report);
        Ok(batch)
    }

    pub fn repair_settings(&self) -> RepairSettings {
        self.settings().repair
    }

    pub fn set_repair_settings(&self, repair: RepairSettings) -> Result<()> {
        let mut settings = self.settings();
        settings.repair = repair;
        self.settings.save(&settings)?;
        if let Ok(mut s) = self.current.lock() {
            *s = settings;
        }
        Ok(())
    }
}
