//! Every number the mixes use, in one place (docs/AUTO_MIXES.md). Each is a starting default;
//! Settings can override any of them, as JSON merged over these.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct MixConfig {
    pub engine: EngineConfig,
    pub analysis: AnalysisConfig,
    pub energy: EnergyWeights,
    pub colour: ColourConfig,
    pub common_thread: CommonThreadConfig,
    pub career: CareerConfig,
    pub colour_mix: ColourMixConfig,
    pub steady_tempo: SteadyTempoConfig,
    pub wind_down: WindDownConfig,
    pub daypart: DaypartConfig,
    pub history: HistoryConfig,
}

impl MixConfig {
    /// The defaults with `overrides` (any subset of the fields, as JSON) merged over them.
    pub fn with_overrides(overrides: &serde_json::Value) -> Self {
        let mut base = serde_json::to_value(Self::default()).unwrap_or_default();
        merge(&mut base, overrides);
        serde_json::from_value(base).unwrap_or_default()
    }
}

fn merge(base: &mut serde_json::Value, over: &serde_json::Value) {
    match (base, over) {
        (serde_json::Value::Object(b), serde_json::Value::Object(o)) => {
            for (k, v) in o {
                match b.get_mut(k) {
                    Some(slot) => merge(slot, v),
                    None => {
                        b.insert(k.clone(), v.clone());
                    }
                }
            }
        }
        (slot, v) => *slot = v.clone(),
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EngineConfig {
    /// A mix with fewer good tracks than this isn't published.
    pub min_tracks: usize,
    /// Default length: this many tracks or `max_minutes`, whichever comes first.
    pub max_tracks: usize,
    pub max_minutes: u32,
    /// No artist twice within this many tracks.
    pub artist_gap: usize,
    pub max_per_artist: usize,
    pub max_per_album: usize,
    /// Tracks from this many previous editions of the same mix are avoided.
    pub avoid_editions: usize,
    /// Editions kept browsable per mix (the newest included).
    pub keep_editions: usize,
    /// Generation budget, all mixes, seconds.
    pub budget_s: u32,
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            min_tracks: 12,
            max_tracks: 25,
            max_minutes: 90,
            artist_gap: 4,
            max_per_artist: 3,
            max_per_album: 2,
            avoid_editions: 2,
            keep_editions: 4,
            budget_s: 20,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AnalysisConfig {
    /// Analysis sample rate (audio is decimated to about this).
    pub sample_rate: u32,
    /// Seconds analysed from the start, and from the middle.
    pub head_s: u32,
    pub middle_s: u32,
    pub min_bpm: f32,
    pub max_bpm: f32,
    /// Tempo prior: centre and width (octaves).
    pub prior_bpm: f32,
    pub prior_octaves: f32,
    /// Tempo is steady when every window is within this fraction of the median.
    pub steady_tolerance: f32,
    /// Estimates below these confidences are left out of tempo and energy mixes.
    pub min_bpm_conf: f32,
    pub min_key_conf: f32,
}

impl Default for AnalysisConfig {
    fn default() -> Self {
        Self {
            sample_rate: 11_025,
            head_s: 120,
            middle_s: 60,
            min_bpm: 60.0,
            max_bpm: 200.0,
            prior_bpm: 120.0,
            prior_octaves: 1.0,
            steady_tolerance: 0.04,
            min_bpm_conf: 0.5,
            min_key_conf: 0.3,
        }
    }
}

/// The energy score's weights and ranges (`energy.rs`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct EnergyWeights {
    pub tempo: f32,
    pub loudness: f32,
    pub onsets: f32,
    pub brightness: f32,
    /// BPM mapped to 0 and to 1.
    pub bpm_low: f32,
    pub bpm_high: f32,
    /// LUFS mapped to 0 and to 1.
    pub lufs_low: f32,
    pub lufs_high: f32,
    /// Onsets per second mapped to 1.
    pub onsets_high: f32,
}

impl Default for EnergyWeights {
    fn default() -> Self {
        Self {
            tempo: 0.30,
            loudness: 0.30,
            onsets: 0.25,
            brightness: 0.15,
            bpm_low: 60.0,
            bpm_high: 180.0,
            lufs_low: -30.0,
            lufs_high: -8.0,
            onsets_high: 6.0,
        }
    }
}

/// Colour families as OKLCH ranges, and how much of a cover a colour must take.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ColourConfig {
    /// The outer fraction of each edge ignored (borders).
    pub border: f32,
    pub clusters: usize,
    /// Clusters smaller than this share are dropped.
    pub min_cluster: f32,
    /// Small clusters (under this share) far lighter or darker than the main one are text.
    pub text_share: f32,
    pub text_contrast: f32,
    /// Below this chroma a colour is monochrome.
    pub mono_chroma: f32,
    /// Earth tones: chroma up to this, hue in `earth_hue`, lightness under `earth_lightness`.
    pub earth_chroma: f32,
    pub earth_hue: (f32, f32),
    pub earth_lightness: f32,
    /// Upper hue bound of each family, in order red, orange, yellow, green, teal, blue, purple,
    /// pink (red also takes hues above pink's bound).
    pub hue_bounds: [f32; 8],
    /// An album belongs to a family when it covers at least this share of the cover.
    pub family_share: f32,
}

impl Default for ColourConfig {
    fn default() -> Self {
        Self {
            border: 0.08,
            clusters: 5,
            min_cluster: 0.03,
            text_share: 0.08,
            text_contrast: 0.5,
            mono_chroma: 0.04,
            earth_chroma: 0.10,
            earth_hue: (30.0, 90.0),
            earth_lightness: 0.65,
            hue_bounds: [42.0, 75.0, 115.0, 170.0, 225.0, 285.0, 335.0, 360.0],
            family_share: 0.35,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CommonThreadConfig {
    pub per_day: usize,
    pub min_tracks: usize,
    pub max_tracks: usize,
    /// At least this many albums, or this many artists.
    pub min_albums: usize,
    pub min_artists: usize,
    /// A thread covers less than this share of the library.
    pub max_share: f32,
    /// At least this share of a thread's chosen tracks are rarely played.
    pub rare_share: f32,
    pub repeat_days: i64,
}

impl Default for CommonThreadConfig {
    fn default() -> Self {
        Self {
            per_day: 3,
            min_tracks: 12,
            max_tracks: 60,
            min_albums: 3,
            min_artists: 3,
            max_share: 0.02,
            rare_share: 0.3,
            repeat_days: 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct CareerConfig {
    pub include_eps: bool,
    pub include_singles: bool,
    pub include_live: bool,
    pub include_compilations: bool,
    pub max_per_release: usize,
    pub min_minutes: u32,
    pub max_minutes: u32,
    /// Scheduled picks need this many releases.
    pub min_releases: usize,
}

impl Default for CareerConfig {
    fn default() -> Self {
        Self {
            include_eps: false,
            include_singles: false,
            include_live: false,
            include_compilations: false,
            max_per_release: 3,
            min_minutes: 60,
            max_minutes: 90,
            min_releases: 4,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct ColourMixConfig {
    pub max_per_album: usize,
    /// Order by drifting shade rather than by musical flow.
    pub gradient: bool,
}

impl Default for ColourMixConfig {
    fn default() -> Self {
        Self {
            max_per_album: 2,
            gradient: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct SteadyTempoConfig {
    pub focus: (f32, f32),
    pub focus_max_energy: f32,
    pub walk: (f32, f32),
    pub run: (f32, f32),
    pub tolerance: f32,
    pub minutes: u32,
}

impl Default for SteadyTempoConfig {
    fn default() -> Self {
        Self {
            focus: (80.0, 100.0),
            focus_max_energy: 0.6,
            walk: (115.0, 125.0),
            run: (160.0, 180.0),
            tolerance: 3.0,
            minutes: 30,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct WindDownConfig {
    pub start_energy: f32,
    pub end_energy: f32,
    pub minutes: u32,
    /// Share of tracks that must be familiar (played or favourite).
    pub familiar_share: f32,
    pub max_lra: f32,
    pub max_bpm_jump: f32,
    pub max_key_steps: u8,
    /// Refreshed at this hour; shown on Home from `show_from` to `show_until` (local hours).
    pub refresh_hour: u32,
    pub show_from: u32,
    pub show_until: u32,
}

impl Default for WindDownConfig {
    fn default() -> Self {
        Self {
            start_energy: 0.55,
            end_energy: 0.15,
            minutes: 45,
            familiar_share: 0.7,
            max_lra: 12.0,
            max_bpm_jump: 12.0,
            max_key_steps: 2,
            refresh_hour: 20,
            show_from: 19,
            show_until: 2,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct DaypartConfig {
    /// Local hours, start inclusive, end exclusive (may wrap past midnight).
    pub mornings: (u32, u32),
    pub late_night: (u32, u32),
    pub min_window_plays: u32,
    pub learned_share: f32,
    /// Fewer plays in a window than this: simple rules, labelled "Still learning".
    pub cold_start_plays: usize,
    /// Each of weekday and weekend needs this many plays for its own profile.
    pub split_plays: usize,
    /// Generated this many minutes before the window.
    pub lead_min: u32,
}

impl Default for DaypartConfig {
    fn default() -> Self {
        Self {
            mornings: (5, 11),
            late_night: (22, 3),
            min_window_plays: 3,
            learned_share: 0.7,
            cold_start_plays: 200,
            split_plays: 200,
            lead_min: 60,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct HistoryConfig {
    pub on_this_day_widen: i64,
    pub last_year_window: i64,
    pub last_year_recent_plays: usize,
    pub rising_recent_days: i64,
    pub rising_before_days: i64,
    pub rising_min_plays: usize,
    pub rising_ratio: f32,
    pub fading_top: f32,
    pub fading_quiet_days: i64,
    pub fading_max_quiet_plays: usize,
    pub comfort_months: i64,
    pub comfort_swap: usize,
    pub unfinished_max_started: usize,
    pub unfinished_albums: usize,
    pub backlog_albums: usize,
    /// Days of history each needs before it shows.
    pub need_year_days: i64,
    pub need_rising_days: i64,
    pub need_comfort_days: i64,
}

impl Default for HistoryConfig {
    fn default() -> Self {
        Self {
            on_this_day_widen: 3,
            last_year_window: 14,
            last_year_recent_plays: 3,
            rising_recent_days: 30,
            rising_before_days: 90,
            rising_min_plays: 3,
            rising_ratio: 3.0,
            fading_top: 0.10,
            fading_quiet_days: 90,
            fading_max_quiet_plays: 1,
            comfort_months: 24,
            comfort_swap: 5,
            unfinished_max_started: 3,
            unfinished_albums: 4,
            backlog_albums: 4,
            need_year_days: 365,
            need_rising_days: 120,
            need_comfort_days: 730,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overrides_merge_over_the_defaults() {
        let c = MixConfig::with_overrides(&serde_json::json!({
            "engine": { "minTracks": 8 },
            "windDown": { "minutes": 60 }
        }));
        assert_eq!(c.engine.min_tracks, 8);
        assert_eq!(
            c.engine.max_tracks, 25,
            "untouched fields keep their defaults"
        );
        assert_eq!(c.wind_down.minutes, 60);
        assert_eq!(
            MixConfig::with_overrides(&serde_json::json!(null)),
            MixConfig::default()
        );
    }
}
