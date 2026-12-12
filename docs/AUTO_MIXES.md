# Auto Mixes

Automated, temporary playlists ("mixes") drawn only from the owner's library and listening. One
engine runs every mix; each mix is a generator that plugs into it. This document is the design;
`docs/PROGRESS.md` tracks what is built. Every number below is a default, and all of them live in
one place: `core/mixes/src/config.rs` (`MixConfig`), overridable per mix from Settings.

## 1. What already exists, and what each mix reuses

| Piece | Where | Reused for | Missing |
| --- | --- | --- | --- |
| Rediscover (Album of the Day, Still Unplayed, Forgotten Favourites, Deep Cuts, On This Day, dayparts) | `core/library/src/rediscover.rs`, `ui/src/views/Rediscover.tsx`, Home | The existing automated playlists: moved onto the engine (step 3); its seeded `chance()` picking and local-day maths | Editions, expiry, pinning, reasons, sync |
| Smart playlist rules | — (saved searches only: `saved_searches`, the search grammar in `search.rs`) | Candidate queries can use the search grammar for the on-demand "Common Thread" | No rule-based playlists exist |
| Play events | `play_events(track_uid, at, played_ms, completed, sync_id)`, `user_data` counts | Every history mix | UTC offset, device, source, skipped (added) |
| Sync | `core/sync` ops (D55), Wi-Fi peers (D64) | Play ops; edition ops (new `Change::Edition`) | Play fields; editions |
| Artwork colour | `art::palette` (RGB, 4 colours from a 128 px thumbnail) | The thumbnail path | OKLCH, shares, border/text rejection (added) |
| BPM, key | Tags stored per field (`bpm`, `key` in `tags`) | Steady Tempo, Wind Down, flow ordering | Analysis for untagged tracks, confidence (added) |
| Loudness | `loudness.rs` (EBU R128 integrated, peaks) | Energy score | LRA, onset density, brightness (added) |
| Credits | `tags` table: producer, composer, lyricist, conductor, performer:*, label, mood, releasecountry, originaldate | Common Thread | — |
| Release dates | `albums.year/date`, tag `originaldate`, `release_group_mbid` | Career Retrospective | Original vs reissue kept apart (added) |
| Home page | `HomeView.tsx` shelves + Rediscover cards | "Your Mixes" shelf | Edition cards, mosaic, updated time |
| Health check | — (planned for M8) | Exclusions | A "broken" flag: set when decoding fails during analysis |
| Skip when shuffling | — | Exclusions | Added with the "never in mixes" options |
| Ratings | Removed by owner decision (D50) | — | Wherever the prompt says "rated", favourites stand in |

## 2. Data

### Play events (migration 7)
`play_events` gains `utc_offset_min` (the device's offset when the play started, so local time of
day stays right when travelling), `device` (sync device id), `source` (`album`, `playlist`, `mix`,
`shuffle`, `queue`; plus the album/playlist/mix id in `source_id`) and `skipped`. Older events keep
NULLs and count where they can: they count as plays and for dates, but not for time-of-day
learning (no offset known: they use the offset of the device that reads them) or for skip and
source rules.

- **Skipped**: not completed and under half the track (or under 30 s).
- **Offset**: the UI tells the core its UTC offset at start and whenever it changes
  (`set_utc_offset`); plays record the offset current when they start.
- **Sync**: `Change::Play` gains the four fields as optional (`#[serde(default)]`), so old segments
  read as before.
- **History import**: plays from another player's history can be imported (a CSV/JSON of artist,
  title, album, time, ms played) and are matched to library tracks; imported plays have
  `source = 'import'` and count for every history mix. (The owner starts with no history: history
  mixes stay hidden until there is enough.)

### The feature table (migration 7)
One indexed table, keyed by audio hash (features belong to the audio, and survive moves and tag
edits), that generators read instead of files:

```
track_features(audio_hash PK,
  bpm, bpm_conf, bpm_source ('tag'|'analysis'), tempo_steady,
  key ('C', 'Am', ...), key_conf, key_source,
  loudness_lufs, lra, onset_rate, brightness, energy,
  colour_family, colour_share, colour_l, colour_c, colour_h,   -- the album artwork's dominant colour
  original_year, original_date,
  broken, analysed_at, version)
art_colours(art_hash PK, colours JSON [{l,c,h,share}], family, family_share)
```
Indexes on `bpm`, `energy`, `colour_family`, `original_year`, `key`.

### Audio analysis (background, local, no audio leaves the device)
Runs after scans like loudness analysis, one track at a time per core, at low priority, never on
the audio thread. Written in Rust on `realfft` (MIT/Apache) and `ebur128` (MIT), both already
dependencies. **Licences checked**: Essentia (AGPL-3.0), aubio (GPL-3.0), libKeyFinder (GPL-3.0)
and Queen Mary Vamp plugins (GPL-2.0) were rejected for that reason; nothing GPL or AGPL is used.

- **Decode** to mono at 11 025 Hz (first 120 s and a middle 60 s are enough).
- **Onsets**: spectral flux over 2048-sample frames, hop 512; onset rate = peaks per second.
- **Tempo**: autocorrelation of the onset envelope over 60–200 BPM, with a log-Gaussian prior around
  120 BPM; confidence = (best peak − mean) / (best peak), clamped 0–1. Tags win when present
  (`bpm_source = 'tag'`, confidence 1).
- **Steady tempo**: tempo measured over 4 windows; steady when all are within 4 % of the median.
- **Key**: a chroma vector (pitch-class energy from the spectrum, 55–1760 Hz), correlated with the
  Krumhansl–Kessler major and minor profiles in all 12 rotations; confidence = margin between the
  best and second-best correlation, scaled to 0–1. Tags win when present.
- **Loudness and LRA**: EBU R128 integrated loudness and loudness range (`ebur128` with `Mode::LRA`).
- **Brightness**: spectral centroid, normalised to 0–1 over 0–4 kHz.
- **Broken**: a track that fails to decode is flagged; mixes skip it.

### Energy score (`core/mixes/src/energy.rs`, the only place it is computed)
```
tempo_n    = clamp((bpm − 60) / 120, 0, 1)            # 60 BPM → 0, 180 → 1
loud_n     = clamp((lufs + 30) / 22, 0, 1)            # −30 LUFS → 0, −8 → 1
onset_n    = clamp(onset_rate / 6, 0, 1)              # 6 onsets/s → 1
bright_n   = brightness                               # already 0–1
energy     = 0.30·tempo_n + 0.30·loud_n + 0.25·onset_n + 0.15·bright_n
```
Missing inputs drop out and the remaining weights are rescaled.

### Artwork colour
From the 128 px thumbnail, the outer 8 % is cut away (borders), pixels are converted to OKLab and
clustered (k-means, k = 5, seeded); clusters under 3 % are dropped, and small high-contrast clusters
next to each other (text) are merged away. Each cluster is stored in OKLCH with its share.
**Families** (OKLCH ranges, `config.rs`): monochrome (C < 0.04), earth (C 0.04–0.10, hue 30–90,
L < 0.65), red (hue 0–42), orange (42–75), yellow (75–115), green (115–170), teal (170–225),
blue (225–285), purple (285–335), pink (335–360). An album belongs to a family when that
family's clusters cover at least 35 % of the artwork.

### Release dates
`original_date`: the `originaldate` tag, else the earliest date among albums sharing the release
group MBID, else the album's own date. The album's `date` stays the release (reissue/remaster) date.

## 3. The engine (`core/mixes`)

A pure crate: generators read a `Snapshot` (present tracks with features, albums, plays, previous
editions, feedback, exclusions) and return an edition. The library gathers the snapshot and stores
editions; `cadenza-api` schedules refreshes on a background thread.

### Generator interface
```rust
trait Generator {
    fn id(&self) -> &'static str;           // "wind-down"
    fn name(&self) -> &'static str;         // "Wind Down"
    fn description(&self) -> &'static str;
    fn params(&self) -> Vec<Param>;         // with defaults
    fn schedule(&self) -> Schedule;         // Daily{at}, Nightly, Weekly{weekday,at}, Monthly, Window{..}, OnDemand
    fn period(&self, now: Local) -> String; // "2026-12-12", "2026-W50", "2026-12"
    fn generate(&self, ctx: &Context) -> Option<Draft>;  // candidates → scored → ordered, or None
}
```
`Draft` = title, subtitle, tracks with one-line reasons, an optional tint (Colour Mix), and an
`about_one` flag (one artist or album) that relaxes the variety rules. `Context` carries the
snapshot, the seed, parameters, the config and the helpers below.

### Editions
Keyed by `(mix id, period)`, e.g. `mornings/2026-12-12`. Each refresh makes a new edition. The
newest edition of a mix is current; an unpinned edition expires when the next replaces it; the last
four stay browsable (read-only), older ones are deleted. **Pin** keeps an edition; **Save a Copy**
makes it a normal playlist.

### Rules (applied by the engine to every draft)
- **Minimum size** 12 tracks after rules; otherwise not published (the mix is hidden until it can be).
- **Default length** 25 tracks or 90 minutes, whichever comes first.
- **Variety**: no artist twice within 4 tracks; at most 3 tracks per artist and 2 per album, unless
  the draft is about one artist or album. Tracks in the last two editions of the same mix are avoided
  (used only when the mix would otherwise be too short).
- **Exclusions**: "skip when shuffling" tracks; "never in mixes" tracks, artists, albums and genres;
  "never in this mix" feedback; broken files; trashed and missing tracks.

### Ordering helpers
- `flow`: greedy nearest-neighbour from a seeded start over a distance of tempo (log ratio, with
  half/double time), key (Camelot-wheel distance) and energy difference; then 2-opt passes.
- `keep_albums_together`: consecutive tracks of a gapless album (no gap between them in the file
  order and the album's tracks consecutive in the draft) stay adjacent and in order.
- `strict`: keep the generator's order.
- `energy_curve(from, to)`: assign tracks to positions along a target energy curve (Wind Down).

### Reasons
Every track carries one line, e.g. "Played 14 times last December", "Also produced by Nigel
Godrich", "From 1994", "Cover mostly blue", "You played the first 2 tracks in March".

### Feedback
"Remove from this edition" (only this edition) and "Never suggest in this mix" (stored per mix; the
next refreshes exclude it). Both are kept locally and synced as part of the edition and settings.

### Determinism and sync
- The seed is FNV-1a of `mix id + period`, so two devices with the same library and history build the
  same edition.
- Editions sync as `Change::Edition { mix, period, created_at, title, subtitle, tracks (audio hashes),
  reasons, expires_at, pinned }`; the merge keeps, for each (mix, period), the edition created first
  (earliest HLC). A device offline makes its own editions; when devices meet, the earlier one wins
  everywhere. Pin/unpin syncs as a field change on the edition.
- Older peers that don't know `Edition` report those segments as unreadable and carry on (all devices
  should update together).

### Performance
Generation runs on a background thread from a snapshot read in one transaction; generators never
touch files. Budget: under 20 s for all mixes on a 200 000-track library (tested with the perf
library), never on the UI or audio threads.

## 4. The generators

Defaults in brackets. Each is hidden (not published) while it lacks data or tracks.

### Theme
- **Common Thread** [daily, 3 editions a day: `common-thread-1..3`]. Traits: producer, composer,
  lyricist, conductor, orchestra (performer:orchestra), featured artist (artists after "feat."),
  label, release year, key, mood, a genre, release country, same title by different artists. A
  thread qualifies with 12–60 tracks, from ≥ 3 albums or ≥ 3 artists, covering < 2 % of the
  library; album and album artist never count. A thread spanning few albums gets looser per-album
  and per-artist caps (enough to reach 12 tracks), since at two per album three albums make only six. Threads are scored by the owner's plays and
  favourites in them plus a seeded random part, with ≥ 30 % of chosen tracks rarely played; a thread
  isn't repeated within 30 days. Order: flow. Title: "Produced by …", "All from 1994", "All in D minor",
  "On Warp Records", "Composed by …", "Featuring …". On demand from a track's menu ("Common Thread" →
  that track's qualifying traits).
- **Career Retrospective** [weekly; on demand from an artist page]. Releases: studio albums (not
  compilations, live, EPs, singles: options), remasters and deluxe editions folded into their
  original (same release group, or same title after removing edition words). Guest appearances
  skipped (album artist must be the artist). 1–3 tracks per release (most played/favourite + one
  rarely played), fewer for long careers to land in 60–90 min. Order: strict, by original date then
  track number. Scheduled pick: artists with ≥ 4 releases, favouring once-played-now-quiet ones.
  Header: year span.
- **Colour Mix** [weekly, rotating families]. Albums whose family share ≥ 35 %; 1–2 tracks per album.
  Order: flow, or "gradient" (by OKLCH lightness then hue drift). Card and page tinted with the
  family colour; artwork mosaic.

### Tempo and energy (tracks with bpm_conf < 0.5 or key_conf < 0.3 left out where used)
- **Steady Tempo** [on demand]. Presets: Focus 80–100 BPM, energy ≤ 0.6; Walk 115–125; Run 160–180
  with half/double time on; Custom target ±3 BPM. Unsteady tempo excluded. Duration chosen (default
  30 min). Order: key compatibility and steady energy.
- **Wind Down** [nightly at 20:00, shown 19:00–02:00]. Energy curve from ~0.55 down to the calmest by
  45 min. Mostly familiar (≥ 70 % played or favourite). LRA > 12 LU excluded; neighbouring tracks
  within 12 BPM and 2 Camelot steps.

### Time of day
- **Mornings** [05:00–11:00] and **Late Night** [22:00–03:00], in each play's local time. Score =
  (share of a track's plays in the window) / (share of all plays in the window) with ≥ 3 plays in
  the window. 70 % learned, 30 % similar (within the window's tempo/energy/genre profile, played
  less). Cold start under 200 plays in the window: rules (mornings: brightness ≥ 0.5, 90–130 BPM;
  late night: energy ≤ 0.45, ≤ 110 BPM), titled "Still learning". Weekday/weekend profiles once each
  has 200 plays. Generated an hour before the window, shown during it.

### History (hidden until there's enough; imported plays count)
- **On This Day** [daily; needs ≥ 1 year]. Plays on today's month-day in earlier years, widened to ±3
  days when under 12 tracks. Strict order by year, oldest first. "Played on Dec 11, 2023".
- **This Time Last Year** [weekly; ≥ 1 year]. Most played in [today − 1 year ± 14 days], leaving out
  tracks played ≥ 3 times in the last 30 days.
- **Rising** [weekly; ≥ 4 months]. ≥ 3 plays in 30 days and a 30-day rate ≥ 3× the rate over the 90
  days before. **Fading** [weekly]: top 10 % over two years, ≤ 1 play in 90 days.
- **Comfort Rotation** [monthly; ≥ 2 years]. Rank by share of months with ≥ 1 play over the last 24+
  months; each edition keeps the previous one and swaps in ≤ 5 new tracks.
- **Unfinished Business** [weekly]. Albums whose first 1–3 tracks were played from the album itself
  (source = album) but no later track ever was; continue each from where it stopped, in order, 3–4
  albums per edition.
- **The Backlog** [weekly]. Albums added but never played, oldest first, whole albums in order, a few
  per edition; the next edition continues past what's been played since.

### The existing Rediscover mixes, on the engine (step 3)
Forgotten Favourites, Deep Cuts and the daypart mixes become generators (dayparts give way to
Mornings/Late Night once those have learned enough). Album of the Day and Still Unplayed stay album
shelves; On This Day becomes the generator above.

## 5. Where mixes appear
- **Home**: "Your Mixes" shelf of cards (mosaic, title, subtitle, "Updated …"); time-based mixes only
  during their window.
- **Library**: a Mixes section listing every mix and its past editions.
- **Mix page**: a reason beside each track; Play, Shuffle, Refresh, Pin, Save a Copy; a Tune sheet with
  the mix's parameters.
- **Settings → Mixes**: each mix on/off, refresh times, exclusions.

## 6. Tests
- A synthetic library of generated tracks (features set directly) with three years of plays across
  three devices and three time zones (`core/mixes/src/testlib.rs`), deterministic.
- Each generator: selection rules (who qualifies and who doesn't) and ordering rules.
- Engine: variety, minimum size, exclusions, feedback, previous-edition avoidance, determinism.
- Sync: two devices generate the same edition offline; after syncing both keep the earlier.
- Analysis: synthetic click tracks at known tempos and tones in known keys; colour extraction on
  generated images with borders and text.
