# Cadenza — Architecture

Status: **approved** (2026-10-21). Working name "Cadenza" is a placeholder.

**Scope (owner decision, overrides the original spec's platform list):** personal use only, never
published or distributed. Target platforms are **Linux desktop and Android**. Windows, macOS and iOS
are out of scope; the design keeps them possible (output-backend trait, UniFFI-ready API) but no work
is planned for them.

Priorities, in order, decide every trade-off below:
**never damage files → sound quality → metadata quality → design polish → feature breadth.**

---

## 1. Overview

```
┌────────────────────────── apps/cadenza (Tauri 2 shell) ──────────────────────────┐
│  ui/ (TypeScript + React, design tokens as CSS custom properties)                │
│      ▲ commands / paged queries        │ events (state, progress, sync)          │
│      │ cadenza:// URI scheme (artwork, waveform, spectrogram images)             │
├──────┴────────────────────────────────────────────────────────────────────────── │
│  Native plugins: media controls · background audio · USB DAC · tray/mini player  │
└───────────────────────────────────────┬──────────────────────────────────────────┘
                                        │ Rust API (cadenza-api, UniFFI-ready)
┌───────────────────────────────────────┴──── core/ (Rust workspace) ──────────────┐
│ api        façade: one `Cadenza` handle, async commands, event stream            │
│ library    SQLite catalogue, scanner, watcher, search, smart playlists           │
│ tags       read/write all tag formats, lossless round-trip, encodings, artwork   │
│ decode     Symphonia + DSD reader + libopus + libwavpack (+ FFmpeg fallback)     │
│ engine     queue/player state machine, gapless scheduler, DSP graph, signal path │
│ output     ALSA · AAudio (Android) · capture/null                               │
│ sync       change log, HLC, local store, Wi-Fi peers (mDNS, encrypted), crypto   │
│ online     MusicBrainz, Cover Art Archive, Discogs, AcoustID, LRCLIB, scrobblers │
│ fixtures   test-library generator (tools/), no copyrighted audio                 │
└──────────────────────────────────────────────────────────────────────────────────┘
```

**Playback and sync live in the core, never in the UI.** The webview can be suspended,
reloaded or crash and audio keeps playing; the UI is a view over core state.

## 2. Repository layout

```
core/                 Cargo workspace
  api/                cadenza-api: the only crate apps depend on
  library/ tags/ decode/ engine/ output/ dsp/ sync/ online/ common/
ui/                   Vite + React + TS; shared by every shell
apps/cadenza/         Tauri 2 project (Linux desktop + Android targets)
  plugins/            Tauri plugins in Rust/Swift/Kotlin (media session, audio session, USB)
tools/fixtures/       generates the test library (Rust + ffmpeg/sox CLI)
docs/                 ARCHITECTURE, ROADMAP, PROGRESS, demo scripts, user docs
```

## 3. Stack (versions checked 2026-10-21)

| Area | Choice | Version | Licence | Notes |
|---|---|---|---|---|
| Language | Rust | 1.97 | MIT/Apache | edition 2024 |
| App shell | tauri | 2.12 | MIT/Apache | desktop + mobile |
| UI | React / TypeScript / Vite | 19.3 / 7.0 / 8.3 | MIT / Apache / MIT | |
| UI state | zustand | 5.0 | MIT | thin; truth lives in core |
| Virtual lists | @tanstack/react-virtual | 3.14 | MIT | 200k rows |
| Icons | lucide-react | 1.61 | ISC | one consistent stroke set |
| Fonts | Inter (bundled), `system-ui` on Apple | 4.x | OFL-1.1 | never bundle Apple fonts |
| UI tests | vitest, Playwright | 5.0, 1.64 | MIT, Apache | |
| Database | rusqlite + bundled SQLite (WAL, FTS5) | 0.40 | MIT / public domain | |
| Decode | symphonia | 0.6 | **MPL-2.0** (file-level copyleft; fine unmodified) | FLAC, ALAC, WAV, AIFF, CAF, MP3, AAC, Vorbis, (APE — verify in M1) |
| Decode | libopus via `opus` bindings | 1.5 | BSD-3 | Opus |
| Decode | libwavpack (own thin FFI), vendored in `third_party/wavpack` and built with `cc` | 5.9.0 | BSD-3 | WavPack incl. hybrid/DSD (D27) |
| Decode | DSF/DFF reader | in-house | — | simple container formats |
| Decode fallback | FFmpeg, dynamically linked | 6.1+ | **LGPL-2.1+** | Linux + Android; also used by the converter |
| Tags | lofty | 0.25 | MIT/Apache | used at the *concrete* tag-type level (see §6) |
| Resampling | rubato | 5.0 | MIT/Apache | sinc, quality preset ~ SoX VHQ. `soxr` crate rejected: LGPL, unmaintained since 2024 |
| Loudness | ebur128 | 0.1 | MIT | R128 / ReplayGain 2 scan |
| Fingerprint | rusty-chromaprint | 0.3 | MIT | port of Chromaprint (avoids LGPL C lib) |
| Wake word (Android) | Vosk (`com.alphacephei:vosk-android`, JNA) + vosk-model-small-en-us-0.15, downloaded on first use | 0.3.75 | Apache-2.0 (library and model) | grammar-limited keyword spotting, on the device only (D66) |
| Ring buffer | rtrb | 0.4 | MIT/Apache | wait-free SPSC |
| Output Linux | alsa | 0.12 | MIT/Apache | `hw:`/`plughw:`/`default` (PipeWire) |
| Output Android | AAudio (own thin FFI to `libaaudio`) + Kotlin plugin | API 26+ | — (OS) | bit-perfect mixer attributes API 34+ (D28) |
| FS watch | notify | 8.2 | CC0 | |
| Hashing | blake3 | 1.8 | CC0/Apache | audio-stream hash, blob ids |
| Async | tokio | 1.54 | MIT | not on the audio thread |
| HTTP | reqwest (rustls) | 0.13 | MIT/Apache | |
| Sync segments | ciborium, ruzstd | 0.2, 0.9 | Apache-2.0, MIT | CBOR ops, pure-Rust zstd (D55) |
| Property tests | proptest | 1.12 | MIT/Apache | sync convergence (dev only) |
| Sync encryption | chacha20poly1305, argon2, hmac, sha2 | 0.10, 0.5, 0.12, 0.10 | MIT/Apache | pairing key and encrypted traffic between devices (D64) |
| Device discovery | mdns-sd | 0.21 | Apache-2.0/MIT | finding paired devices on the Wi-Fi (D64) |
| mDNS | mdns-sd | 0.21 | MIT/Apache | LAN fast path |
| Crypto | chacha20poly1305, argon2 (RustCrypto) | — | MIT/Apache | optional client-side encryption |
| Images | image, fast_image_resize | 0.25, 6.1 | MIT/Apache | thumbnails, bulk resize |
| Media controls | souvlaki (Linux MPRIS) + own Kotlin plugin (Android MediaSession) | 0.8 | MIT | |

No GPL dependencies; MPL-2.0 and dynamically linked LGPL accepted by the owner. Because the app is
never distributed, licences are a hygiene concern rather than a legal one; the no-GPL rule is kept
anyway so the option to share later stays open.
cpal is deliberately not used for output, as the spec asks: it hides `hw:` device control and format negotiation.

## 4. Data model (SQLite, one DB per device)

Key identities:
- **`audio_hash`**: BLAKE3 of the container's *audio region* (tag chunks/frames excluded, computed
  per container). Tag edits don't change it. This is a track's identity everywhere: moves, sync,
  dedupe. As built in M1 it is sampled: three 32 KiB windows plus the region length (D20).
- **`track_id`**: UUIDv7, stable for the track's lifetime; mapped 1:1 to `audio_hash` (re-mapped if a
  file is legitimately re-encoded).

```
library(id, root_uri, device_id, created)                 -- one per device
files(id, track_id, rel_path, size, mtime, inode_or_fileid, audio_hash, scan_state, last_verified)
tracks(id, audio_hash, codec, container, sample_rate, bit_depth, channels, is_float, dsd_rate,
       duration_samples, bitrate, enc_delay, enc_padding, flac_md5, cue_sheet_id, cue_index,
       start_sample, end_sample, added_at, quality_class)          -- quality_class: lossy|lossless|hires|dsd
tag_values(track_id, field, idx, value, hlc)              -- normalised, multi-value via idx
tag_raw(track_id, format, blob)                           -- verbatim copy of the native tag for diffing
albums(id, album_artist_key, title_key, release_key, release_group_mbid, ...)  -- materialised
artists(id, name, sort_name, mbid) / track_artists(track_id, artist_id, role, idx)
                                                          -- role: artist|album_artist|composer|conductor|performer|lyricist|...
artwork(hash, mime, w, h, bytes_len, source) / track_artwork(track_id, hash, picture_type, idx)
user_data(track_id, favourite, favourite_hlc, skip_on_shuffle, start_ms, end_ms, volume_db, ...)
play_events(id, track_id, device_id, at, duration_played, completed)    -- grow-only; counts are derived
playlists(id, parent_id, name, kind, rules_json, sort_key) / playlist_items(id, playlist_id, track_id, pos_key, tombstone)
edit_batches(id, at, description) / edit_changes(batch_id, track_id, field, old, new)  -- undo/redo/revert
search_fts  -- FTS5 contentless table over title/artist/album/composer/genre/..., word-prefix (D23)
sync_log_local(seq, hlc, op_blob) / sync_cursors(remote_device_id, seq) / trash(...)
```

The schema above is the target across all milestones. M1 builds the subset it needs (roots, albums,
tracks, tags, artwork, user_data, play_events, saved_searches, search_fts) in migration v1; later
milestones add tables through further migrations.

Album identity: `(normalised album artist, normalised title, release_key)` where `release_key` is the
MusicBrainz release ID if present, else the parent folder, with `CD1`/`Disc 2` folders collapsed (D21). Same-named albums therefore never merge; editions sharing a release-group MBID or normalised
title + album artist appear under "Other versions".

## 5. Audio pipeline

```
 player thread                                                             output thread
 file ─► decode ─► gapless trim ─► ReplayGain ─► crossfade mix ─► remix ─► resample ─► ring (f64) ─► DSP chain ─► volume ─► quantise ─► device
         (DSD: packed as DoP/native, or DSD→PCM)                           rubato      2 s, rtrb    preamp, EQ,   ramp      exact on the
                                                                                                    crossfeed,              integer grid,
                                                                                                    convolution,            else TPDF
                                                                                                    limiter
```

- **Threads.** The *player thread* decodes ahead (2 s) into a lock-free ring. The *output thread*
  takes from the ring and runs the DSP chain, volume and conversion to the device format. It does no
  I/O and takes no blocking locks: a new DSP chain arrives through a `try_lock` slot, and the player
  thread builds it, including loading impulse responses. Buffers are reused, but there is no
  allocator guard in tests yet (planned).
- **Why DSP sits after the ring.** EQ and other changes are heard within one 10 ms buffer instead of
  after 2 s of queued audio (D33). ReplayGain and crossfade are per track, so they run before the ring,
  where track boundaries are known.
- **f64 throughout** (D29). Integer PCM of every depth up to 32 bits is exact in f64. The output's
  quantiser converts a buffer whose samples all lie on the device's integer grid exactly: the
  bit-perfect case. Anything else gets TPDF dither.
- **Bit-perfect** means the output is exclusive, at the source's rate and channel count, in a format
  that carries the source's depth, with no ReplayGain, DSP or volume touching it. The engine computes
  this per stream (`StreamInfo::bit_perfect`), and the signal path panel shows each stage and the
  reasons when it isn't. Tests check it byte for byte through ALSA (D30).
- **Gapless.** When a decoder ends, the next entry is opened at once, while ~2 s of audio is still
  queued. Encoder delay and padding are removed (LAME/Xing, iTunSMPB, Opus pre-skip, MP4 edit lists).
  If the next track fits the open stream (same rate and channels, and on an exclusive device a depth
  the format carries), its samples follow in the same ring: sample-accurate gapless playback. If it
  doesn't, the ring drains, the device is reopened (rate switch), and playback resumes. That boundary
  is the only non-gapless case.
- **Crossfade** (optional): the next track is mixed under the end of the current one with equal-power
  curves, except within an album or across a rate or channel change (D36).
- **Seeks.** A seek flushes the ring with an epoch handshake and refills from the new position. It is
  fast in practice; the < 100 ms target has no benchmark yet.
- **DSD.** DSF/DFF are read natively. On an exclusive ALSA device, native DSD formats are used when
  the driver offers them. *DoP* (0x05/0xFA markers, 24-bit at DSD rate/16) is used only where the
  owner marked the device DoP-capable (D32). Otherwise a multistage FIR decimator converts DSD to PCM
  at 176.4 kHz (D24). DSD passed as DSD bypasses ReplayGain, DSP and volume.
- **Multichannel.** Native channel layout passes through if the device has enough channels; otherwise
  it is downmixed to stereo with ITU-R BS.775 coefficients (flagged as processing).
- **CUE.** Single-file albums become virtual tracks (`start_sample`/`end_sample`). Gapless across them is
  automatic, because the underlying file is continuous.
- **Output backends.** `OutputBackend::open(request)` takes the source's rate, channels, bit depth and
  whether it is DSD, and returns an `Output` stating what the device granted (rate, channels, format,
  exclusive). `output::devices()` lists outputs: System Default (shared) plus every ALSA playback
  device as a stable `hw:CARD=<id>,DEV=<n>` (exclusive). The list is read afresh when the output menu
  opens; there are no hot-plug notifications yet. Exclusive opens take the card's
  `org.freedesktop.ReserveDevice1` name first, so PipeWire/PulseAudio release it (D31). Per-device
  settings so far: DoP on/off and the DSP profile (D34).
- **Capture backend.** A `capture` output records exactly what would reach the device, and can act as
  an exclusive integer, DoP or native-DSD device. Bit-perfect tests use it, and on Linux they also run
  through ALSA's `file` plugin for the real ALSA path (D30).

## 6. Tags and metadata safety

- Read and write through lofty's **concrete** types (`Id3v2Tag`, `VorbisComments`, `Ilst`, `ApeTag`),
  never the lossy generic `Tag`, so unknown frames and atoms survive. Where lofty has gaps (e.g. some
  ID3 frames, DSF ID3 chunk, unusual MP4 freeform atoms), add targeted handling in `tags/` and send
  fixes upstream.
- **Field map.** A single table maps our field names (§ spec "Fields") to each format's frame, comment
  or atom name, including multi-value conventions: ID3v2.4 null-separated, ID3v2.3 `/` or `;` per
  setting, repeated Vorbis keys, repeated MP4 freeform values.
- **Legacy encodings.** Latin-1 ID3 frames are run through a detector (chardetng: Shift-JIS, CP1251,
  …). The UI shows the best guess and alternatives, and the fixer rewrites them as UTF-8.
- **Safe write protocol.** (1) Write into a temp file in the same directory. (2) Re-read and verify that
  the tags equal the intended tags and the audio hash is unchanged. (3) fsync. (4) Atomically rename
  over the original (`rename(2)`, then fsync the directory). (5) Optionally keep the old file in
  backups. Any failure leaves the original untouched; read-only or locked files are reported per file.
- **Round-trip tests** run for every format with fixture files full of unknown frames (see ROADMAP M1/M4).

## 7. Library, scanner, search

- **Scanner.** A parallel walk (rayon) skips files whose `(size, mtime, file id)` are unchanged. New or
  changed files are hashed and parsed, then written in batches of 500 inside a transaction.
  `notify` watches for changes, with a periodic verification sweep. The first scan streams results,
  so the UI is usable within seconds.
- **Move detection.** A disappearing path and an appearing path with the same `audio_hash` are treated
  as a move, so `track_id`, stats and playlists are kept.
- **Search.** FTS5 word-prefix matching over denormalised text gives as-you-type results (D23). The advanced syntax
  (`artist:"x" year:>2000 format:flac`) is parsed into an AST, then turned into SQL with
  indexed columns. Saved searches store the query string. Smart playlists compile the same way.
- **IPC to UI.** Lists are paged by `(sort_key, id)` windows; the UI never holds 200k rows of objects,
  only a virtual window plus id arrays.

## 8. Sync design (devices on the same Wi-Fi, no server; D64)

Each device keeps its own store (`<data>/sync/store/`), laid out as a shared folder would be:
```
devices/<device-id>.json         name, platform, last change
log/<device-id>/<seq>.seg        immutable segments (zstd CBOR ops), one per push
handoff/<device-id>.json         what that device was last playing
art/<aa>/<art_hash>              artwork that edits refer to
```
Songs aren't in it: a device that wants a song asks one that has it, which streams it from its
own music folder (`blobs/<aa>/<audio_hash>.<ext>` names it on the wire).

- **Ops**, each with a hybrid logical clock (HLC) and device ID:
  - `SetField{track, field, values}`: last writer wins per *field*, ordered by HLC
  - `SetFavourite`, `Trash`, `Shared{track, rel_path, size}` (a device offers a song)
  - `Play{track, at}`: grow-only, so counts always add up
  - Later: playlists (sequence ops on fractional position keys, D61)
- **Apply.** Every device rewrites its *own* copy's tags from ops using the safe write protocol. A tag
  edit therefore costs bytes, not the file. Applying follows the merged state (D56).
- **Pairing.** The first device makes a 12-character pairing code (60 random bits); the library
  key is Argon2id over it, with a salt that is public. A device joining reads the salt and a
  check value from the other's `/hello`, takes the code from the owner and derives the same key.
  Every device shows the code, so a new one can join from any of them.
- **Finding each other.** mDNS (`_cadenza._tcp`) advertises each device's id, name, platform and
  library id (the start of the salt). Where multicast is blocked, an address can be typed in;
  a device that is contacted also learns the caller's address.
- **A round** (a minute after the last, a few seconds after a local change, or when another device
  pokes): copy from each paired device in reach what its store has and this one's lacks (others'
  segments and artwork once; that device's own device and handoff files when they change), push
  and pull through the local store, apply, then poke the others if there was news. Then copy
  songs this device lacks from whichever device has them, if the owner asked.
- **Wire.** A small HTTP/1.1 server per device (port 47100 when free). Requests are signed with
  the key (HMAC-SHA256 over method, path, device, port and time; five minutes' skew allowed);
  answers are sealed with XChaCha20-Poly1305 bound to the path, songs in 1 MiB STREAM chunks.
  Only `/hello` is plain. A device on the same Wi-Fi without the key gets nothing.
- **Conflicts.** Concurrent edits within the same HLC causality window that touch the same field with
  different values are resolved by LWW *and* logged to Sync Conflicts for review. Nothing is
  silently discarded: the losing value is kept in the conflict record.
- **Deletes.** A deleted file goes to an in-app trash folder on every device. Purged after 30 days.
- **Transfers.** Through a hidden `.part` file, renamed into place only when complete and
  genuine, so a partial download is never visible as a track.

## 9. UI architecture and design system

- Every colour, radius, spacing value, font, blur, shadow and duration is a CSS custom property in
  `ui/src/theme/tokens.css`. Themes are JSON → tokens. Layout presets are JSON describing sidebar,
  player bar and dock positions, consumed by a layout engine (resizable split panes + floating panels).
- **Platform shells:** desktop uses a sidebar layout; mobile (narrow and touch) uses a tab bar, a
  floating mini player and a swipe-up Now Playing.
- **Motion:** CSS springs via `linear()` easing (`--ease-spring`) for view, panel and menu entrances
  and button presses. Reduce Motion and Reduce Transparency are app settings that add to the
  desktop's own preferences (D40): either one sets an attribute on `<html>`, and the stylesheet keys
  off the attributes only.
- **Keyboard:** shortcuts come from one table that both handles keys and lists them in Settings.
  Long lists and grids are one Tab stop each, with arrow keys inside (D42).
- **Artwork** is served by a custom `cadenza://art/<hash>?s=<size>` protocol from the thumbnail
  cache (sizes 64/128/256/512/1024, WebP). The artwork gradient for Now Playing uses palette extraction
  in the core.

## 10. Per-platform capabilities and limits

| Capability | Linux | Android |
|---|---|---|
| Bit-perfect | ALSA `hw:` exclusive. **The device must be released by PipeWire/PulseAudio**: the output picker detects a busy device and explains how to release it (PipeWire device profile "Off", or `pw-reserve`-style D-Bus device reservation, which we request automatically). | API 34+ (Android 14) bit-perfect mixer attributes for USB DACs. Older versions or internal speakers are resampled by the OS, shown in the signal path. |
| Sample-rate switching | Reopen `hw:` at the track's rate | Via mixer attributes on API 34+ USB; otherwise the OS mixer rate |
| DSD | DoP via `hw:`; native DSD (`DSD_U32_BE`) where the driver exposes it | DoP over USB on API 34+ bit-perfect path; otherwise DSD→PCM |
| Shared mode | ALSA `default` (PipeWire), our resampler targets the server rate | AAudio shared stream |
| Media controls | MPRIS (D-Bus) | MediaSession + notification + lock screen, via a Kotlin foreground `MediaSessionService` |
| Translucent sidebar | Real window transparency needs a compositor; WebKitGTK `backdrop-filter` works in-page. Falls back to solid with Reduce Transparency or no compositor. | In-page blur |
| Mini player always-on-top / tray | Yes (tray needs a StatusNotifier host, e.g. KDE or GNOME with AppIndicator extension) | — (floating mini player in-app) |
| Custom CSS | Yes | No (spec: desktop only) |
| Global media hotkeys | MPRIS covers media keys under most desktops; X11 global shortcuts; Wayland via the GlobalShortcuts portal where available | Headset/Bluetooth via MediaSession |
| Background sync | Always | WorkManager for periodic sync, foreground service while transferring; Wi-Fi-only and charging-only options |
| Casting | Chromecast, UPnP/DLNA | Chromecast, UPnP/DLNA |

## 11. Mobile approach (Android; decision pending a spike)

**Default: Tauri 2 Android + native plugins.** Audio, decoding and sync run in Rust and don't depend on
the webview. A Kotlin `MediaSessionService` foreground service owns the media session (lock screen,
notification, headset and Bluetooth buttons, audio focus). The Rust engine outputs via AAudio, and USB
DACs use `AudioManager.setPreferredMixerAttributes` (API 34+) for bit-perfect output.

**Fallback:** a Jetpack Compose UI over the same core via UniFFI. `cadenza-api` is designed
UniFFI-ready from day one (plain data types, callback-interface events), so switching replaces only
the UI.

**Spike criteria** (all must pass on the owner's phone for Tauri to be kept):
- 30 min of background playback with the screen locked
- notification and lock-screen controls work
- Bluetooth and headset buttons work
- calls interrupt playback and it resumes afterwards
- gapless playback is maintained in the background
- USB DAC at native rate on Android 14+
- memory stays bounded with a 200k-track catalogue
- scrolling stays at 60 fps

The spike APK is built by CI (or locally once `dl.google.com` is reachable) and sideloaded.

**As built** (`apps/cadenza/plugins/android`): a local Tauri plugin carries the Kotlin half, so the
generated Android project stays generated.
- `CadenzaPlugin`: file access (D43) and the music folder picker, called from Rust commands.
- `PlaybackService`: a foreground service with a framework `MediaSession` (no AndroidX Media
  dependency) and a MediaStyle notification. It holds audio focus while playing and pauses when
  headphones are unplugged.
- `MediaBridge`: JNI into the app library for state and commands (D44).
- The test script is `docs/demos/Android.md`.

## 12. Testing strategy

- **Fixtures** (`tools/fixtures`, run by `cargo xtask fixtures`) are generated with ffmpeg/sox plus our
  own writers. They cover:
  - every format, bit depth (16/24/32i/32f), rate (44.1–384k) and DSD64–256
  - multichannel audio and CUE sheets
  - every tag type, with unknown frames, Unicode, multi-value fields and legacy encodings
  - 20 MB artwork and corrupt or truncated files
  - a synthetic library of 200k tracks for performance (generated as tiny files plus DB-only rows)
- **Required tests:**
  - tag round-trips per format, including preservation of unknown fields
  - bit-perfect: decoded PCM matches the FLAC STREAMINFO MD5, and capture output equals the source
  - gapless: a continuous sine split across tracks has no discontinuity (checked on sample deltas)
  - interrupted writes: the write is killed at every step and the file must still be intact
  - sync convergence: property tests with randomised offline edits on N simulated devices against an
    in-memory and a MinIO-style local S3 store, plus interrupted transfers and trash recovery
  - performance budgets as benchmarks with thresholds in CI
- **CI:** GitHub Actions on Ubuntu builds and tests core, UI and the Linux bundle, and builds the
  Android APK. Android device tests need the owner's phone.

## 13. Decisions log

| # | Decision | Why |
|---|---|---|
| D1 | rubato over libsoxr | MIT, maintained; quality preset matches our requirements |
| D2 | No cpal; per-OS backends | exclusive/hog/hw control, per spec |
| D3 | libopus + libwavpack + own DSD reader alongside Symphonia; FFmpeg only as fallback and for the converter | native libs are BSD and cross-compile cleanly for Android |
| D4 | rusty-chromaprint over libchromaprint | MIT vs LGPL; no C build |
| D5 | Track identity = BLAKE3 of the audio stream | survives tag edits, moves, sync |
| D6 | lofty concrete tag types only | lossless round-trip |
| D7 | OpenDAL for cloud providers (superseded by D64: sync is device to device) | one maintained crate covers all five providers |
| D8 | Minimal OAuth scopes (app folder / `drive.file`) | avoids Google restricted-scope audit; least privilege |
| D9 | One Tauri project covers desktop + mobile | shared UI; native fallback kept cheap via UniFFI-ready API |
| D10 | ~~No native ASIO~~ | Moot: Windows out of scope (D11) |
| D11 | Platforms: Linux + Android only (Windows added by D63) | Owner decision 2026-10-21 |
| D12 | Personal use; no code signing, no store builds | Owner decision. Linux ships as AppImage + .deb; Android as a sideloaded APK signed with a local keystore |
| D13 | Owner supplies cloud and API credentials (Dropbox/Google/Microsoft app registrations, AcoustID key, Discogs token) in Settings | Personal build; nothing embedded |
| D14 | TypeScript pinned to 6.0 | typescript-eslint 8.x supports TS < 6.1; revisit when it supports 7.x |
| D15 | Fixture generator written in Python with **mutagen (GPL-2.0+)** as the independent tag oracle | Test-time tool only, never linked or shipped; an oracle that shares no code with our tag crate catches mapping bugs our own writer would repeat |
| D16 | Monkey's Audio 3.99 Unix port (Monkey's Audio licence) built from source by xtask, pinned commit | Only available APE encoder; test-time only |
| D17 | FLAC embedded art is limited to one 16 MiB metadata block | Format limit, found by the fixtures. The M4 artwork tools must resize or refuse instead of failing mid-write |
| D18 | AAC gapless: honour the MP4 edit list *and* iTunSMPB | ffmpeg-made files carry only an edit list, iTunes-made ones only iTunSMPB. ffmpeg itself ignores the edit list's end trim, so Cadenza applies trimming itself (M1 gapless test) |
| D19 | ID3v2.3 multi-value text is read as one "/"-joined string, not split | Splitting would break "AC/DC"; the owner can opt in per field later |
| D20 | Identity hash samples the audio region: BLAKE3 over three 32 KiB windows (start, middle, end) plus the region length; for Ogg, page payloads only | Hashing whole files made the first scan of a large library disk-bound for hours. Sampling is still unchanged by tag edits and distinguishes real-world files; a full hash can be added for sync dedupe in M7 if needed |
| D21 | Album key = album artist + title + (MusicBrainz release id, else folder, with disc subfolders collapsed) | Date/label/barcode keys from the original design split albums whose tracks disagree slightly; the folder is what owners actually use to separate editions. Same-named albums by one artist in different folders stay separate and link as Other Versions |
| D22 | 32-bit integer FLAC is rejected as "unsupported" | Symphonia's FLAC decoder overflows on the side channel at 32 bits. Such files are rare (libFLAC 1.4+); shown in the scan report, not silently dropped |
| D23 | Search uses FTS5 word-prefix (`unicode61 remove_diacritics 2`, prefix 1–3) instead of trigram | Trigram missed the 50 ms budget at 200k tracks. Trade-off: no mid-word matches ("ight" doesn't find "Night"); prefix matching covers as-you-type. Ranking is skipped above 5,000 matches |
| D24 | DSD→PCM applies no +6 dB make-up gain; SACD 0 dB reference lands at −6 dBFS | Hot DSD masters exceed the reference level and would clip; ReplayGain (M2) can make up the level |
| D25 | Player state carries queue length and version, not the queue; the UI fetches id windows | A 200k-track "play all" made every state event megabytes |
| D26 | Empty sort keys sort last (stored as U+10FFFF) | "Unknown Artist" and untitled albums belong at the end of lists, and an index-friendly key avoids a computed ORDER BY |
| D27 | WavPack is vendored (5.9.0 library sources) and compiled by `cadenza-decode`'s build script on every target | The NDK has no libwavpack; one build path keeps Linux and Android on the same version and drops a system package. libopus already builds from bundled source the same way |
| D28 | Android minimum is API 26 (Android 8.0); AAudio is bound directly, not through the `ndk` crate | AAudio needs API 26 and its library is only in the NDK sysroot from 26. The API used is about 20 functions, so a hand-written binding avoids a dependency |
| D29 | The engine pipeline is f64; outputs quantise, exactly when samples are on the integer grid, else with TPDF dither | One path for bit-perfect and processed playback; 32-bit integer sources stay exact (f32 would not) |
| D30 | Bit-perfect output is tested through ALSA's `file` plugin, not `snd-aloop` | CI runners have no `snd-aloop` module; the `file` plugin goes through the same alsa-lib code and records the exact bytes the device would get (PCM, DoP and native DSD) |
| D31 | Exclusive ALSA output reserves the card over D-Bus (`org.freedesktop.ReserveDevice1`) with the `dbus` crate (MIT/Apache) | The protocol PipeWire, PulseAudio and JACK honour; `dbus` is already linked through Tauri's `tao` |
| D32 | Native DSD is used automatically; DoP only per device when the owner enables it | Drivers advertise native DSD only for DACs that take it, but nothing reveals DoP support, and a DAC without it plays DoP as full-scale noise. Native DSD words (U8, U16/U32 LE/BE) hold the oldest byte in the most significant position, as MPD writes them |
| D33 | The DSP chain runs on the output thread, after the 2 s ring; ReplayGain and crossfade run on the player thread | Settings changes are heard within ~10 ms; per-track gain and crossfades need track boundaries, which only the player thread knows |
| D34 | Output device, DoP, DSP profiles (one per output device), ReplayGain and crossfade live in `settings.json` in the data folder | They describe this machine's audio hardware, not the library, so they are not synced; writes are atomic (temp file + rename) |
| D35 | Loudness is measured with EBU R128 (`ebur128`, MIT) and stored in the library with the audio hash it was measured from | Tags always win; a measurement stays valid only while the audio is unchanged. Files are never written |
| D36 | Crossfade never applies within an album and needs the same rate and channel count on both sides | Albums stay gapless; mixing before the shared resampler keeps one resampler per stream. Other changes happen without a fade, and the Sound page says so |
| D37 | Lyrics: a sidecar `.lrc` beside the file wins, then embedded synced lyrics (ID3 SYLT converted to LRC), then embedded plain lyrics, parsed as LRC when they carry timestamps | A sidecar is how owners add or fix lyrics without touching files. LRC parsing handles repeated stamps, `[offset:]` and word stamps |
| D38 | MPRIS through `souvlaki` 0.8 (MIT, `dbus` backend); position is sent on state changes and seeks, not every tick | Media keys and desktop widgets on every Linux desktop; MPRIS clients interpolate position themselves |
| D39 | Artwork palettes are computed in the core from the 128 px thumbnail: up to four distinct colours, weighted towards saturated ones | Cheap (a few ms) and cached with the thumbnails; grey-heavy covers still give a usable gradient, and the UI falls back to calm defaults |
| D40 | Appearance (Auto/Light/Dark, Reduce Motion, Reduce Transparency) lives in `settings.json`; the reduce switches add to the desktop's preferences and never turn them off | Per machine, like the other display-adjacent settings. The main window and mini player apply changes from a `cadenza://appearance` event |
| D41 | Artist sections come from the `releasetype` tag (MusicBrainz primary + secondary types; live, soundtrack and compilation win). Untagged releases count as Albums, or Compilations when flagged. Top Songs need at least one play | Tagged libraries sort themselves; untagged ones still read sensibly. An empty Top Songs is hidden rather than filled with unplayed songs |
| D42 | Lists (Songs) and grids (Albums) are a single Tab stop with arrow keys inside; album cards are two stops (open, play), their title and artist links reachable by the context menu | Tabbing past a 200k-song list must not take 200k presses |
| D43 | Android reads music folders as files with All files access (`MANAGE_EXTERNAL_STORAGE`; `READ_EXTERNAL_STORAGE` before Android 11) | Media-only access hides `.lrc`, `.cue` and folder artwork, and the Storage Access Framework would need a second, URI-based file layer in the core. The Play Store restricts this permission, but Cadenza is sideloaded (D12) |
| D44 | The Android playback service talks to the core over JNI (`MediaBridge`: `waitState`, `command`), not Tauri plugin calls | Plugin calls run on the activity, which Android destroys while the service keeps playing. `waitState` blocks on a condition variable, so the service doesn't poll |
| D45 | The playback service keeps its foreground notification while paused, until playback stops (the Stop button) | Android 12+ forbids restarting a foreground service from the background, which would break resuming from the lock screen or headphones after a pause |
| D46 | Tag writes edit the format's own tag object in place and are verified on a copy (edited fields as intended, all others and the full audio region unchanged) before an atomic rename; refused rather than written when anything differs | Only the edited fields can change, and a write that would lose data (a lofty quirk, an unusual file) is caught before the original is touched. Found in testing: lofty drops v2.4-only frames from v2.3 tags and reorders Vorbis comments on removal; both are worked around and the verification would refuse any recurrence |
| D47 | Edits run as background batches recorded in the library (old and new values per field, tracks by uid); undo writes old values back only where the file still holds the new ones | One mechanism serves the editor, artwork and the organiser. Undo never overwrites a change made since, in Cadenza or elsewhere |
| D48 | Editing actions (find/replace, case, clean-up, tags from file names...) are pure functions in the UI over pending values; their results are reviewed as changes before saving | Nothing an action does reaches a file unseen, actions chain, and they are unit-tested without the core |
| D49 | The organiser renames within the song's music folder, names sanitised for FAT/exFAT and Windows, previewed first, and undoable; the library follows by its move detection | Libraries live on SD cards and shared drives as well as Linux filesystems. Keeping files inside their music folder means the scanner always sees both sides of a move |
| D50 | No ratings. Cadenza neither sets, shows, sorts nor searches by ratings; rating fields already in files are kept untouched like any other field | Owner decision (October 2026); the build prompt was revised to remove them. Favourites stay |
| D51 | Liquid glass: frosted panels with stronger saturation, bright rims and a sheen everywhere; on Android (Chromium WebView) they also refract what is behind them at their edges, with an SVG displacement filter in `backdrop-filter` | WebKitGTK drops any `backdrop-filter` chain that references an SVG filter (WebKit bug 245510, open as of 2026), so Linux can't refract without losing the blur. The displacement map is drawn on a canvas, in panel-relative units, so one filter fits every panel. Reduce Transparency turns it off |
| D52 | Themes are JSON files in `<data>/themes` (validated by the core: known shapes only, no `url()` or anything that could leave a declaration); built-in themes live in the UI. The look (theme per scheme, accent, background, panels, density, type, artwork size) is one JSON object in the appearance settings, normalised by the UI, and applied as inline custom properties on `<html>` | Themes are shareable files; a theme can never load anything from the network or break out of its property. One appearance event keeps the main window and mini player in step |
| D53 | The layout (sidebar, player bar, default views, song columns, Home shelves, Now Playing style, dock) and named presets live in the look, as JSON normalised by the UI; drags update it live and save it 300 ms after they stop | One place for every visual choice, so presets are just copies of it and the main window and mini player stay in step. The theme goes in a `:root` style sheet rather than inline styles, so custom CSS after it can override any token |
| D54 | The visualizer reads a tap on the output thread: while it is on screen, the thread stores a mono mix of each buffer it sends (after DSP and volume) into an 8192-sample ring of atomics; the UI asks for a 48-band spectrum 30 times a second, computed on the calling thread with `realfft` | The output thread never blocks, allocates or waits for the UI, and does nothing extra while the visualizer is closed. Showing what the device gets keeps the bars in step with what is heard. DSD sent as DSD has no samples to show |
| D55 | The sync core (`cadenza-sync`) is independent of the library and of any provider (since D64 the store is each device's own folder, kept in step device to device). Ops are keyed by audio hash (plus cue index), never paths or database ids. Each op carries the HLC of the value its device had (`seen`); a version no later op names as `seen` was lost to a concurrent edit and, if its value differs from the winner, is a conflict, so conflicts depend only on which ops have been read. Segments are CBOR (ciborium) compressed with ruzstd, a pure-Rust zstd, so the Android build needs no C zstd. The first store is a plain folder (kept in step by Syncthing, Nextcloud or a USB drive); cloud providers come behind the same three-call `Store` trait | Lets sync be built and tested end to end without cloud accounts, which the development environment can't reach; a folder is also a useful sync method in itself. Randomised 3-device tests with skewed clocks check that every device converges, including on conflicts |
| D56 | Sync in the app is driven by the merged state, not by ops as they arrive: each round applies every value whose winning version this device hasn't applied yet (tracked per song and field). So a change for a song this device doesn't have applies when the song turns up (downloaded, restored, rescanned), and a change that couldn't be applied (the tag writer busy) waits for the next round. Changes from other devices go through the normal tag writer (safe write, undo history) but are not sent back out. Listens carry an id that is the same on every device, so each is counted once. Moving files (the organiser) never syncs: where files live is each device's business. Songs whose audio is bit-identical are one song to sync | Robust to ordering, restarts and missing songs without special cases; reuses the tested write path |
| D57 | (Superseded by D64: traffic between devices is always encrypted; nothing is stored encrypted.) Encryption of the sync store is optional and chosen when a store is first used (a store already holding unencrypted data can't be converted in place). XChaCha20-Poly1305 with a key from Argon2id (64 MiB, 3 passes) over a passphrase; small objects sealed whole, songs in 1 MiB STREAM chunks; every object bound to its path; blob and artwork names replaced by keyed hashes. `library.json` (unencrypted) holds the salt, cost and a check value. The derived key is kept in the data folder, readable only by the owner (not the OS keychain: Linux desktops without a Secret Service and Android would need two other mechanisms for a personal app) | Pure Rust (RustCrypto), so the Android build needs nothing extra; the folder or server never sees titles, devices or song files |
| D58 | Liquid glass on the phone follows iOS 26: the tabs float in a glass capsule with a glass lens behind the current tab (it slides and stretches between tabs, and can be dragged along the bar), Search is a round button beside it, the player is a capsule above, and scrolling down shrinks the bar to the current tab with the player alongside. Pages run under the dock. Rims carry a light that turns with the phone's tilt (`deviceorientation`); pressing glass lights it from the finger and swells it. On Chromium each glass shape gets its own SVG lens filter fitted to its size and corner radius (a rounded-rectangle distance field; the rim squeezes what's behind it towards the edge, three times at the very edge; one displacement pass; a colour fringe from three passes was dropped as too costly while scrolling), referenced from `backdrop-filter` through `--lens` | A backdrop filter only sees what is behind the element, so the rim can't show what lies beyond the edge as real glass does; gathering from inside the bezel, without folding, gives the same bending lines. One filter per size (not one in object units) keeps the rim the same width on a capsule and a circle. The dock animates by moving its real elements (CSS transitions on position and width), not with view transitions: those animate snapshots (jagged, the glass frozen) and WebKitGTK 2.52 crashes the whole app (segfault in libwebkit2gtk) when one runs over this layout. Everything is off with Reduce Transparency; motion (lens stretch, tilt, swelling) is off with Reduce Motion |
| D59 | Rediscover (Home) is computed on the device from the owner's library and listening only (`user_data`, `play_events`, `added_at`); nothing is sent anywhere. Picks are weighted random draws (Efraimidis–Spirakis) with a seed from the owner's local day (or week, Monday-based), so they hold all day and change at the owner's midnight; the time zone comes from the UI. Mixes: Forgotten Favourites (loved or 3+ plays, none for 45 days), Deep Cuts (unplayed songs from played albums), On This Day (plays within three days of today's date in earlier years), and the current part of the day (plays in the last 120 days in the same morning/afternoon/evening/night). Albums: Album of the Day (unplayed for 90 days or never, never-played favoured), and a weekly Still Unplayed set (never played, added over 14 days ago). Mixes under six songs aren't shown. A layout remembers the shelves it has been offered (`knownShelves`), so a new shelf appears once in an old layout and hiding it sticks | Useful from the owner's own data with no account or network, and private by construction. Seeded draws make the shelves stable while browsing yet fresh daily, without storing picks; picking is a pure function of gathered rows, so it's tested without a database |
| D60 | The phone keeps the previous page mounted under the current one (a two-layer page stack keyed by history position, so React keeps each page's instance and scroll as it moves between current and underneath). Swipes move these real layers; on a tab's top page a swipe right opens Now Playing from the left. Sliders (seek, volume) are the app's own pointer-captured control, not `<input type=range>` | Back swipes reveal a page that is already rendered (no reload or artwork pop-in), at the cost of one hidden page's DOM. The range input lost its release on Android touch and couldn't hold a seek target |
| D61 | Playlists (migration 6): `playlists(id, uid, name, created_at, updated_at)` and `playlist_items(id, playlist_id, track_uid, pos, added_at)`. Items name songs by track uid (surviving moves and rescans; a song gone from the library or in the Trash is skipped when read and returns with it) and are ordered by base-36 fractional keys without trailing zeros: inserting or moving computes a key between two neighbours and touches no other row; appends step the first digit, so keys grow a digit per ~35 songs. The same song may appear twice (items, not songs, are removed and moved). Sync of playlists is not built yet; the design follows D55 (sequence ops on these keys) | Orders survive concurrent edits on two devices without renumbering, which is what playlist sync will need; until then they're local |
| D62 | On Linux, liquid glass comes from light rather than refraction: WebKitGTK (still 2.52) drops any `backdrop-filter` containing an SVG filter, so the desktop panels get pointer-lit rims, a bevel and a colour fringe. The desktop player bar floats over the page with glass panels (pages run on underneath it and scroll clear of it), so artwork passes behind it, blurred. A see-through window option (the compositor's blur over the desktop) was tried and removed at the owner's request | Glass reads as glass only with something behind it; the page's own artwork is that, where the desktop wallpaper wasn't wanted. The window is opaque again |
| D63 | Windows joins Linux and Android (owner decision, 2026-11-02). Output is WASAPI through the `wasapi` crate: shared mode at the Windows mixer's rate and channels (the player resamples, not Windows), and exclusive mode per endpoint (`wasapi:<id>`) asking for the source's rate and an integer format that carries its bits, so untouched sources are bit-perfect; both polled, to fit the blocking `Output::write`. No DSD (Windows has none without ASIO). Media keys and the system media overlay through souvlaki's SMTC backend, attached to the main window; system-wide shortcuts through the same Tauri plugin as on Linux. Liquid glass refracts on Windows, as WebView2 is Chromium. Built and packaged (NSIS installer) by a Windows CI job | The core was already portable except for two Unix-only calls (WavPack paths, which go as UTF-8 with `OPEN_FILE_UTF8`, and the scanner's inode, which is 0 on Windows so size and time decide); one more output backend is the main cost |
| D64 | Sync goes directly between the owner's devices on the same Wi-Fi (owner decision, 2026-11-02), replacing the shared folder and the WebDAV/S3 servers (D55's stores, D57's at-rest encryption). Each device keeps its own store with the same layout; a round copies what reachable paired devices have and this one lacks, then runs the unchanged replica sync against the local store. Pairing by a 12-character code (Argon2id → the library key); discovery by mDNS, with typed addresses as the fallback; requests signed and answers sealed with the key; songs streamed from the owner's music folder rather than copied into the store. Android holds a Wi-Fi multicast lock for mDNS | Keeps the tested op/merge core (D55, D56) and only replaces the transport. Copying immutable segments by name makes peers simple and order-free; the same store layout means a device that relays others' segments spreads changes even between devices that never meet. No account, no server, nothing over the internet. The cost: devices must be on the same network at the same time, and networks that isolate clients can't sync |
| D65 | Voice and Repair share one AI layer, `core/ai` (owner prompt, 2026-12-11). Providers are spoken to over their REST APIs with `ureq` + rustls on ring (no provider SDK exists for Rust; ring cross-compiles to Android and Windows without extra toolchains); desktop verifies certificates with the platform verifier, Android with the Mozilla roots. Structured output is one strict tool per request, validated against its schema on return. API keys go in the OS keychain through `keyring` where one answers (macOS, Windows, Linux Secret Service) and in a private file in the data folder otherwise (Android, keychain-less Linux), departing from D57's no-keychain choice because the prompt asks for the keychain and a key is a third party's secret. The request log and answer cache are files in the data folder | Keys never in settings or logs; the non-AI paths never depend on this crate succeeding |
| D66 | The optional wake word ("Hey Cadenza", Android) is Vosk keyword spotting with a grammar of the phrase only, so the listener cannot transcribe anything else. Chosen over a looping system `SpeechRecognizer` (which beeps, is not guaranteed on-device, and transcribes everything) and Porcupine (needs an account key; proprietary). Listens only while Cadenza is on screen (no background microphone service). On the phrase it frees the microphone and the normal push-to-talk recogniser takes the command. The 40 MB model is downloaded once from alphacephei.com rather than bundled, to keep the APK small for owners who leave it off | Off by default; a pill beside the microphone shows it is on and turns it off in one tap |
| D67 | Casting speaks the Cast v2 protocol from Rust (`core/cast`: hand-written protobuf framing, rustls without certificate checks since devices use self-signed certificates, mDNS via mdns-sd) and uses Google's Default Media Receiver, on every platform, rather than the Google Cast SDK on Android. The engine keeps the queue and drives the device through a `CastTarget` (load, pause, seek, stop, volume), and the device's status comes back as progress and end-of-track. Files the receiver plays are served as they are with byte ranges; other formats are decoded to 16-bit WAV at up to 48 kHz, seekable by byte | One code path for Android, Linux and Windows, testable without a device, and no Play Services dependency. The engine stays the single owner of the queue, so repeat, shuffle, play counts and timers behave the same while casting. Cost: no ReplayGain or DSP on the device, and a small gap between songs |
