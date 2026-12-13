# Progress

## Status (2026-11-02)

**Sync now works over Wi-Fi, device to device** (D64; it replaced the shared folder and the
WebDAV/S3 servers at the owner's request). Devices on the same network find each other, pair with a
12-character code, and copy each other's changes directly, encrypted. No server, no account.
- What syncs: tag edits, artwork, favourites, listens and the Trash.
- Concurrent edits are kept as conflicts to review.
- Songs can be copied between devices, straight from one device's music folder to the other's.
- A device can carry on listening where another stopped.

Not done yet:
- Downloading only some albums, with a storage cap (the phone needs this most; M7).
- Remote control from the app's screens (voice can already play, pause and resume another device).
- Syncing while the app is closed: devices sync while Cadenza is open on both.

Two kinds of test so far:
- **Real devices:** none yet. Try it with `docs/demos/M6.md`.
- **Automated:** devices on one machine paired over loopback (edits, conflicts, listens, the
  Trash, artwork, copying songs, handoff, wrong codes and strangers refused), and the protocol on
  its own (signing, sealing, streaming songs). Two copies of the real app found each other by
  mDNS and paired on a virtual display.

**Windows has started** (D63): see the Windows section below.

**M5 (Customisation) is done for Linux**: themes, the theme editor, liquid glass, layouts and
presets, the dockable panel (with the tag editor), the column browser, grouping, the visualizer,
remappable and system-wide shortcuts, and custom CSS. The phone's own layout options are in M7. **M4 (Tag editing) is done for Linux except online lookup**, on top of M1–M3. Online lookup
(MusicBrainz, Cover Art Archive, Discogs, AcoustID) waits for network access to those services
from the development environment, so it can be built against the real services rather than
guessed responses. `cargo xtask ci` passes. M3 was checked in the real app on a virtual display; the tray icon and
media keys need a real desktop session to see, so check them on the owner's machine with
`docs/demos/M3.md`. None of the M2 output work has run on real audio hardware yet (see
`docs/demos/M2.md`). The Android spike is built and waiting for the owner's phone: see
`docs/demos/Android.md`.

### Done
- **M0 bootstrap**:
  - Monorepo.
  - Lints.
  - Tauri 2 shell.
  - Design tokens.
  - `cargo xtask`.
  - A fixture generator with 150 synthetic files and an independent self-check.
  - CI with a Linux job and an Android APK job. Both are green.
- **`cadenza-tags`**: read path for:
  - ID3v2.3/2.4
  - Vorbis comments (FLAC/Ogg/Opus)
  - MP4
  - APEv2 (WavPack/Monkey's Audio)
  - DSF/DFF ID3
  
  It also gives:
  - A unified field map, with multi-value support, `performer:role` and `custom:NAME`.
  - Legacy-encoding detection for Latin-1 tags that are really CP1251, Shift-JIS and so on.
  - Embedded pictures and cue sheets.
  - Audio properties.
- **`cadenza-decode`**:
  - Symphonia for FLAC, ALAC, WAV, AIFF, MP3, AAC and Vorbis.
  - libopus, libwavpack (int, float and DSD) and Monkey's Audio.
  - Own DSF/DFF readers and DSD→PCM conversion.
  - Gapless trimming: LAME/Xing, the MP4 edit list plus iTunSMPB, and Opus pre-skip.
  - Sample-accurate seeking.
  
  Tests check bit-exact lossless decoding against the generator's PCM, exact lossy lengths, gapless
  alignment across track boundaries and seeks.
- **`cadenza-library`**:
  - SQLite in WAL mode, with a single writer thread and a reader pool.
  - An incremental parallel scanner with an audio-region identity hash and move detection.
  - Missing files are kept and marked, not deleted.
  - A filesystem watcher (2 s debounce, plus a 30-minute verify sweep).
  - Album grouping that handles editions and disc folders.
  - An artwork cache of originals plus JPEG thumbnails, with truncated-image checks.
  - Cue sheets.
  - FTS5 search with advanced syntax (`artist:`, `year:>2000`, `format:flac`, `bits:24`, …) and
    saved searches.
  - Play counts.
- **`cadenza-engine`**:
  - A queue with play next/later, move, remove, shuffle and repeat.
  - Same-format tracks chain gaplessly.
  - A format change drains, then reopens the output.
  - Seek; a volume ramp.
  - rubato resampling and ITU downmix for the shared output.
  - ALSA `default` shared output.
  - A capture backend for tests.
- **`cadenza-api`** and the Tauri commands:
  - One façade for the library, scanner, watcher and engine.
  - Coalesced background scans.
  - Events to the UI.
  - A `cadenza://` artwork URI scheme.
  - `--add-folder <path>`.
- **UI v1**:
  - Sidebar with search.
  - Recently Added, Albums (virtualised grid, size slider, sort), Artists, Songs (virtualised,
    sortable columns, Shuffle All), album page (discs, Other Versions), search results with saved
    searches, Music Folders (add, remove, rescan, last scan report).
  - Player bar (scrubber, volume, shuffle/repeat, quality badge).
  - Queue panel.
  - Context menus (Play / Shuffle / Play Next / Play Later / Go to Album / Go to Artist).
  - Light and dark.
- **Performance** (synthetic 200k-track library, `cargo xtask bench`):

  | Operation | Result | Budget |
  |---|---|---|
  | Incremental rescan, nothing changed | 1.25 s | seconds |
  | Search, worst case | 42.7 ms | 50 ms |
  | Deep page, Songs sorted at offset 190k | 8.7 ms | — |
  | Library open | 25 ms | — |
- Demo script: `docs/demos/M1.md`.

### M2: Hi-res engine
- **f64 pipeline** (D29). Outputs quantise samples that lie on the integer grid exactly (bit-perfect),
  and TPDF-dither everything else.
- **Outputs**:
  - System Default (shared, float, through PipeWire/PulseAudio).
  - Every ALSA playback device as exclusive `hw:CARD=<id>,DEV=<n>`. The source rate is followed, ALSA
    resampling is off, and the integer format carries the source's depth (16/24/32-bit).
  - Exclusive opens reserve the card over D-Bus so the sound server lets go (D31).
  - Outputs can be switched while playing; playback continues at the same position.
  - The output menu is in the player bar; the choice is saved per machine (D34).
- **DSD out**:
  - Native DSD (DSD_U8, U16/U32 LE/BE) when the driver offers it.
  - DoP v1.1 when enabled for the device (D32).
  - Otherwise DSD→PCM conversion, remembered per output so DSD albums stay gapless.
- **DSP chain** on the output thread, heard at once (D33):
  - Preamp.
  - Graphic (10-band) or parametric EQ: RBJ biquads, presets, AutoEq `ParametricEQ.txt` import, and a
    response curve computed by the core.
  - Crossfeed: three strengths, bs2b-style.
  - Convolution: partitioned FFT, impulse responses up to 10 s, resampled to the output rate.
  - Limiter: −0.3 dBFS ceiling, 1.5 ms lookahead.
  - One DSP profile per output device.
- **ReplayGain**:
  - Read from tags in every container; Opus R128 tags are converted.
  - Tracks without tags are measured with EBU R128 in the background, album by album (D35).
  - Track, Album and Auto modes, with a preamp, a level for untagged tracks, and clipping prevention.
- **Crossfade**: 0–12 s with equal-power curves. Never within an album, nor across a rate or channel
  change (D36).
- **Signal path panel**: click the quality badge. It shows each stage from file to device, a
  Bit-perfect badge, or the reasons it isn't.
- **Tests**:
  - Bit-perfect at 16/24/32-bit through the capture backend and through ALSA's `file` plugin.
  - DoP markers and payload; native DSD word order; volume never touching DSD.
  - Gapless DSD on a non-DSD output; output switching mid-track.
  - EQ, crossfeed and limiter responses; convolution against direct convolution and with a real IR
    file.
  - ReplayGain modes, Auto's album detection and clipping prevention; R128 measurement end to end.
  - Crossfade sample-exact; WavPack's lossless flag.
- **Fixes found along the way**:
  - WavPack files were reported as lossy (wrong `MODE_LOSSLESS` constant).
  - The resampler's final flush only counted the last of several chained tracks.
- Demo script: `docs/demos/M2.md`.

### M3: Design polish
- **Home** (the start page): Recently Played, Recently Added and Most Played shelves. Shelves with
  nothing in them are hidden.
- **Artist page**: artwork header, Play/Shuffle, Top Songs by play count, releases grouped as
  Albums, EPs, Singles, Live, Compilations and Soundtracks (from the release-type tag, D41), and
  Appears On. Album pages gain a "More by" shelf.
- **Now Playing**: full screen, opened from the player bar artwork.
  - Large artwork over a slowly drifting gradient made from the artwork's colours (D39).
  - The artwork springs smaller while paused.
  - A lyrics or queue panel beside it.
- **Lyrics** from a `.lrc` beside the file or embedded tags (D37). Synced lyrics follow playback
  with the current line centred, and clicking a line seeks to it.
- **Desktop integration**:
  - MPRIS: media keys and the desktop's media widget show and control playback (D38).
  - A tray icon with the current track and transport.
  - An always-on-top mini player window.
- **Appearance** (Settings): Auto/Light/Dark theme, Reduce Motion and Reduce Transparency (D40).
  The translucent sidebar, player bar, queue and menus turn solid with Reduce Transparency.
- **Motion**: spring curves for view, panel and menu entrances and button presses. Reduce Motion
  makes them instant and stops the Now Playing background.
- **Keyboard**:
  - Shortcuts for playback, seeking, volume, search, navigation, lyrics, queue, mini player and
    Settings, listed in Settings.
  - Arrow keys in the Songs list, album grids and menus; one Tab stop per list (D42).
  - Shift+F10 or the Menu key opens the focused item's actions.
  - Now Playing keeps focus inside until closed. Menus and popovers return focus when closed.
- **Fixes found along the way**:
  - Changes made while the app was closed were only noticed by the 30-minute sweep; the library
    now rescans on start.
  - The artist list stretched to half the window.
  - With a forced dark theme, drop-down menus drew light on light.
  - The mini player button showed on Android, where there is no mini player.
- **Tests**: LRC parsing, lyric sources, palettes, artist pages and Home queries (library),
  appearance saved across restarts (api), keyboard shortcuts (UI).
- Demo script: `docs/demos/M3.md`.

### Android spike
- **Built by CI, not yet run on a phone.** This environment can't download the Android SDK, so the
  Kotlin half is compiled only by CI; the Rust half is also type-checked here.
- **File access and the music folder** (D43): adding a folder asks for All files access, then
  opens the system folder picker. Files picked for Sound (impulse responses, AutoEq) are mapped
  from Android's `content://` links to paths on the phone.
- **Playback service** (D44, D45):
  - Playback continues with the screen off.
  - Lock screen, notification, Bluetooth and headset controls.
  - Calls pause playback and it resumes afterwards; another app playing pauses it.
  - Unplugging headphones pauses.
- **Signed builds**: CI signs with the owner's key (`ANDROID_KEYSTORE` secrets set 2026-10-22), so
  new builds install over old ones.
- The mini player and tray are desktop only, and their buttons don't show on Android.
- Phone test: `docs/demos/Android.md`.

### M4: Tag editing
- **Safe writing** (`cadenza-tags`, D46): every tag format Cadenza reads can be written: ID3v2.3/2.4
  (MP3, WAV, AIFF, and the ID3 tag inside DSF/DFF), Vorbis comments (FLAC, Ogg, Opus), MP4 atoms
  and APEv2.
  - Only the edited fields change; frames, comments and atoms Cadenza doesn't know survive.
  - The edited copy must read back as intended, with every other field and the audio (a full
    BLAKE3 of the audio region) unchanged, before it is fsynced and renamed over the original.
  - Read-only files, unwritable fields and bad values are refused up front.
- **Edits through the library** (D47): background batches with progress, Stop, per-file errors, an
  incremental scan afterwards (same track ids), and history with undo that leaves alone anything
  changed since. Optional backups of each file before it changes.
- **Song Info** (Get Info…, Ctrl+I for the playing song): Details, Credits, Sorting, Lyrics,
  Artwork, All Tags (every field, custom ones included), and File.
  - Several songs at once: differing fields show Mixed and stay untouched unless changed.
  - Table: per-song cells with keyboard movement, paste from a spreadsheet, Fill Down, Number
    Tracks.
  - Actions (D48): find and replace (text or regular expressions), case (title case with
    exceptions), clean-up, tags from file names, copy, split and join, clear, fix legacy
    encodings.
  - Changes: every pending change, old to new, with Revert, before anything is written.
- **Artwork**: add, retype, describe and remove pictures; one cover for many songs; save the cover
  to the folder. Undo restores old artwork from the artwork cache.
- **File organiser** (D49): rename and move files from a tag pattern, previewed first; names safe
  for Windows and Android SD cards; play counts follow the files; undoable.
- **Fixes found along the way**:
  - An MP3 with a date frame that isn't an ID3 timestamp ("Spring 1999") couldn't be read at all.
  - lofty drops ID3v2.4-only frames from v2.3 tags; those fields go to TXXX frames there.
  - lofty's Vorbis comment removal reordered other fields' values.
- **Tests**:
  - All 13 tag formats round-trip an edit and its undo.
  - Every field at once in every format.
  - Unknown data survives; pictures replace and clear.
  - Refused edits leave files byte-identical.
  - A process killed at each stage of a write leaves the old or the new file.
  - API: edits, conflicts on undo, artwork, the organiser with play counts.
  - UI: every action.
- Demo script: `docs/demos/M4.md`.

### M5: Customisation
The owner's revised build prompt is in `docs/spec/build-prompt.pdf`: no ratings anywhere (D50),
and M5 adds an accent colour picker, reorderable grid, tab and list options, gradients and liquid
glass.
- **Themes** (D52): eight built-in themes (Default Light and Dark, OLED Black, High Contrast,
  Paper, Midnight, Forest, Sunset), all meeting WCAG AA. A theme for light and one for dark.
  - Theme editor: every token, the whole app previewing as it changes, contrast warnings, and
    colours that aren't colours refused.
  - The owner's themes are JSON files the core checks (no `url()`, nothing that could escape its
    declaration). Import and export; on Android exports go to the Download folder.
- **Look**: accent colour (theme, ten presets, any colour, or from the playing artwork, kept
  readable); background solid, gradient or tinted by the artwork; panels frosted, liquid or solid,
  with blur and transparency; corner rounding; density (song rows follow it); font (theme, system,
  serif, rounded, monospace or any installed font); text size; artwork size (album pages and Now
  Playing).
- **Liquid glass** (D51): rims, sheen and stronger saturation on Linux; on Android the panels also
  bend what's behind them at their edges. WebKitGTK can't draw SVG filters in `backdrop-filter`
  (WebKit bug 245510), which is why Linux has no bending. The bending was checked in Chromium,
  the engine of Android's WebView, not yet on the phone.
- **Layout** (D53): sidebar order, hidden items, width (drag its edge) and icons-only; player bar
  at the top or bottom, three sizes, chosen controls in a chosen order; grid or list for Albums,
  Recently Added and Artists; song list columns shown, hidden, reordered and resized (drag
  headings and edges); Home shelves chosen and ordered; Now Playing styles (artwork, lyrics
  first, minimal).
- **Dockable panel**: Queue, Lyrics, Info (credits and file) and Signal Path in one panel docked
  right, left or at the bottom, resizable, or floating, moved by its header. Song Info can be
  docked there too (its Tags tab), so tags can be edited beside the song list.
- **Column browser**: a third Albums view: genres, album artists, albums, and the album's songs.
- **Grouping**: the song list grouped by album, artist or genre. Sorting by album now keeps
  same-titled albums by different artists apart (migration 4).
- **Visualizer** (D54): a Now Playing style with a 48-band spectrum of what the device is
  playing, read from a lock-free tap on the output thread only while it's on screen. Off while
  Reduce Motion is on, and blank for DSD sent as DSD.
- **Layout presets**: Listening, Tagging and Minimal, plus saved ones, from the toolbar's layout
  button or Ctrl+Shift+L.
- **Shortcuts**: every shortcut can be remapped; a combination used elsewhere moves to the new
  action. New optional actions: shuffle, repeat, Now Playing, info and signal path panels.
- **System-wide shortcuts** (Linux, X11): playback keys that work while another app has focus,
  through `tauri-plugin-global-shortcut` (MIT/Apache). None are set at first. Wayland doesn't let
  apps take keys, which Settings says, pointing to `playerctl` in the desktop's keyboard settings.
- **Fixed**: theme Export couldn't open its save dialog (the permission was missing).
- **Custom CSS** (desktop): applied after the theme, so it can override any token or style.
  `cadenza --safe-mode` starts without it, and Ctrl+Alt+Shift+S turns it off at once. Images
  and fonts can't come from the web (the page's content security policy).
- **Removed**: the leftover rating display, sort and search (D50).
- **Tests**: theme engine (colours, contrast of every built-in theme, look normalisation, accent
  from artwork), theme file validation and storage (core), layout normalisation and presets,
  remapped shortcuts.
- Demo script: `docs/demos/M5.md`.

### M6: Sync
- **M6 sync core** (`cadenza-sync`, D55):
  - Hybrid logical clocks, which order changes across devices whose clocks disagree.
  - Ops for tag fields, favourites, the trash and plays, keyed by audio hash.
  - Log segments (CBOR, zstd), one immutable file per push.
  - A folder store that ignores other sync tools' temporary files and writes atomically.
  - Merging: last writer wins per field; edits lost to a concurrent edit are kept as conflicts;
    plays only add up. A gap in another device's log waits for the missing segment.
  - Tests: randomised offline edits on three devices with skewed clocks always converge (state,
    conflicts, and what each device applied), plus restart and gap tests.
- **M6 sync in the app** (D56):
  - The **Sync** page:
    - Where to sync: a folder, or a server (WebDAV such as Nextcloud, or S3-compatible such as
      Backblaze B2).
    - This device's name, pause, and status with transfer progress.
    - Devices, conflicts to resolve (either value can win), and Continue Listening.
  - Applying changes from other devices:
    - Tag edits are written through the normal safe tag writer and appear in the undo history.
    - They are never sent back out.
    - A change for a song this device doesn't have yet applies when the song turns up.
  - Favourites: in every song's menu, and a heart in the player bar.
  - The **Trash**:
    - Files are kept 30 days, with Restore and Delete Now.
    - Trashing and restoring follow on other devices; deleting now only affects this device.
  - **Sharing songs** (optional, per device):
    - Copies this device's songs to the sync place.
    - Downloads ones other devices shared into the first music folder.
    - Downloads resume where they stopped, and a partial download is never seen as a song.
  - **Continue Listening:** pausing publishes the queue and position. Another device can carry on
    with the songs it has.
  - **Encryption** (D57), optional:
    - Chosen when a folder or server is first used.
    - The sync place sees no titles, device names or song files.
    - A device can't join without the passphrase.
  - **Servers:**
    - OpenDAL (Apache-2.0), with retries, timeouts and an optional bandwidth cap.
    - Checking a server fails in seconds rather than retrying for minutes.
    - The password is kept in an owner-only file in the data folder.
  - **Fixtures:** every library fixture song now has its own audio, as in a real library.
  - **Tests:**
    - Two and three simulated devices, covering every item above.
    - An encrypted folder checked for readable content.
    - (Replaced by Wi-Fi sync, D64.) WebDAV and S3 stores tested against local servers (wsgidav, moto) that `cargo xtask`
      starts, including encrypted and interrupted transfers.
    - A regression test for calls from an app's async runtime.
- Demo script: `docs/demos/M6.md`, with a second-device helper (`cargo run -p cadenza-api
  --example sync_device`).

### M7: Mobile (in progress)
- **Settings that survive:** a settings file that partly fails to load keeps every value that
  reads; the unreadable file is kept as `settings.json.unreadable`, and the app says so when it
  starts. Whether this fixes the Android reset needs the phone (Known issues).
- **Phone layout** (any window narrower than 700 px, so it can be tried on the desktop):
  - Tabs along the bottom. Which tabs and their order are set in Settings → Layout → Phone
    (Library is always one; at most 5).
  - **Library** page: Recently Added, Artists, Albums, Songs, Saved Searches, then the rest of
    the app (Music Folders, Sync, Trash, Sound, Settings).
  - **Search** tab with its own search box.
  - A mini player above the tabs in three styles (floating, bar, minimal). Tap it or swipe it up
    for Now Playing; drag Now Playing's handle down to close it.
  - Song lists show title over artist and time, with taller rows; a tap plays.
  - Album and artist pages stack; Now Playing fits the screen, and lyrics or the queue take it
    over when open.
  - Long-press opens a song's menu on touch screens.
  - Checked in the real app at 412×860 on a virtual display. Not checked: long-press (needs a
    touch screen) and anything on a real phone.
- **Liquid glass on the phone, after iOS 26** (D58; with Panels set to Liquid Glass):
  - The tabs float in a glass capsule; a glass lens behind the current tab slides to the next
    one, stretching like a drop as it goes, and can be dragged along the bar to pick a tab.
  - Search is a round glass button beside the bar (when Search is one of the tabs).
  - The player is a glass capsule above the bar. Scrolling down shrinks the bar to the current
    tab and brings the player in beside it; scrolling up or changing page opens it again.
  - Pages run under the glass, which is clearer than the desktop's panels; the top of the page
    blurs away under the status bar.
  - Rims catch a light that turns as the phone tilts; pressing glass lights it from the finger
    and it swells a little. The back button is a glass circle.
  - Android only: each glass shape refracts through a lens fitted to its size and corners, with a
    colour fringe. Checked in Chromium (the engine of Android's WebView) on a test page, not on
    the phone. Linux keeps the rest without the bending (D51).
  - Linux only: the morph when the bar shrinks is left out, because it crashes WebKitGTK.
  - Tests: the lens field (neutral middle, direction at edges and corners, never folds).
  - Checked in the real app at phone size: capsule, lens, search button, player, shrinking on
    scroll, press glow. Not checked: tilt and dragging the lens with a finger (touch screen).
- **Polish from the owner's first look at the phone build:**
  - Lists of choices (sort, grouping, presets, fonts…) open the app's own glass menu with a tick
    on the current choice, not Android's grey system picker. Every `<select>` is gone.
  - Album grids fill the width with even margins (2 or 3 columns on a phone, from the size
    slider; the desktop's columns grow to fit too); the artist page's grid likewise. Shelves
    snap card by card.
  - One rounded look on the phone: capsule controls, rounder cards, inputs and rows; switches
    are capsules with liquid glass on the desktop too.
  - Now Playing on a phone: the title and progress bar run the width of the screen; play/pause
    in a large glass button (with its own lens on Android); lyrics and queue as glass buttons
    under the controls, opening in a rounded glass card; the cover shrinks on short screens so
    nothing is cut off.
  - The artwork-tinted background and Now Playing's colours fade over 1.8 s when the song
    changes (registered colour properties), and no longer flash grey while the new colours
    load.
  - Smoother scrolling: one refraction pass instead of three (the colour fringe is gone), a
    plain fade rather than a blur under the status bar, and artwork requested in a few fixed
    sizes so thumbnails are made once and reused rather than for every card width.
  - The glass behind the player and tabs is frostier, so the page behind doesn't fight the
    text on it.
  - Tests: artwork sizes snap to the cached sizes; calls wait for the core to open.
  - Checked in the real app at phone size. Smoothness needs the phone.
- **Motion and swipes (owner's second look):**
  - No flash of the default artwork between songs: the previous song stays until the next
    song's details arrive, and a picture stays until its replacement has loaded (then fades
    in). A failed picture is tried once more before the placeholder shows.
  - The dock's shrink on scroll is real elements moving (the capsule narrows to a circle, the
    tab row slides so the current icon sits in it, the player glides alongside), so it is smooth
    and the glass stays live; it now animates on Linux too. View transitions are gone.
  - The tab lens reaches to the new tab and then lets go of the old one, always inside the bar;
    dragging it swells it only within the bar.
  - More give: every segmented control has a sliding, stretching highlight; buttons, cards and
    rows squish slightly under a finger and spring back; the mini player stretches as it's
    pulled up; Now Playing follows the finger when dragged down.
  - **Swipe right to go back** on any page (the page follows the finger). In Now Playing,
    swiping right goes to where the music was started from (the album or page), with the
    history it had then, so swiping again goes back to the grid or list it was chosen from.
  - Pictures and links aren't natively draggable any more (a drag swallowed the rest of a swipe).
  - Search results: the albums row is no longer squashed.
  - Tests: swipe direction and completion rules; where music came from.
  - Checked in the real app with mouse drags (the same pointer events as touch).
- **Rediscover on Home** (D59; the owner chose this from the recommendation options):
  - Album of the Day: an album not played for three months, or never (those favoured); Play
    from the card.
  - Mixes, new each day: Forgotten Favourites, Deep Cuts, On This Day, and Your Mornings /
    Afternoons / Evenings / Late Nights. Each has a cover (four artworks under a colour wash,
    with its title) and a page with Play, Shuffle and its songs.
  - Still Unplayed · this week: albums added a while ago and never played, a new set each week.
  - Everything comes from this device's library and listening; nothing is sent anywhere. Parts
    with too little to show are left out, and a new library says how the shelf fills up.
  - A shelf of its own in Settings → Layout → Home; added at the top of existing layouts once.
  - Tests: weighted, seeded picks; each mix's rules; dates and the owner's time zone; a real
    scanned library over time; the shelf migration.
  - Checked in the real app at phone size (the test library only has recent listening, so it
    showed the time-of-day mix).
- **Android's back button and gesture** now step back through the app: a menu or Song Info
  closes first, then Now Playing, then the page before, then Home; from Home the app goes to
  the background (Android's `moveTaskToBack`, a new command in the Android plugin) with the
  music still playing, instead of closing. Tests: the order of what back does. Needs the
  phone; the Kotlin half builds in CI only.
- **Owner's third round:**
  - **Seeking fixed:** the position and volume bars are the app's own slider (pointer capture,
    so a drag keeps following off the bar; the position holds where it was let go until
    playback catches up, instead of snapping back). The web view's range input lost the release
    on Android touch. Held, the bar thickens (no thumb in Now Playing on a phone, as on iOS).
  - **Group by works on the phone:** grouped songs get a heading above each group (the desktop
    keeps its group column); it was forced off on phones before.
  - **Grid only** for Albums, Recently Added and Artists: the list and column views are gone
    (the core's column browser query stays, unused by the UI).
  - **Card size:** a small − / + capsule with dots instead of the big slider. A phone steps
    through 4, 3, 2 or 1 columns; the desktop through six card sizes. On a phone, pinching the
    grid changes it too; the grid settles into the new size.
  - **Dock:** the player rises before the tabs widen and narrows before it drops, so it never
    crosses Search; its up-and-down move is a transform, and while the dock rearranges its glass
    is plain blur (the refraction redrawn every frame was what made it stutter).
  - **Swipes:** the page before is kept alive under the current one (a page stack), so swiping
    back reveals it already there, sliding in from the left and brightening, with the moving
    page casting a shadow. Swiping right in Now Playing puts the album underneath at once, so
    it's there as Now Playing slides off. On a tab's top page, swiping right brings Now Playing
    in from the left under the finger, closing the loop Now Playing → album → albums → Now
    Playing.
  - **Artists A–Z:** a slim index down the right edge (libraries with more than 12 artists). It
    opens into a glass strip when touched or hovered, letters near the finger swell like the
    macOS dock, and the letter let go on narrows the grid to those artists ("The Beatles" is
    under T and B; digits under #); a chip clears it. An artist's page shows everything.
  - Tests: artist letters and the swell; layout without views. The slider has no unit test;
    it was checked by hand in the app.
  - Checked in the real app at phone and desktop size, with mouse drags. Touch-only parts
    (pinch, the index under a thumb) need the phone.
- **Playlists** (D61; my pick after round three):
  - Make, rename and delete playlists (deleting has Undo); add songs or whole albums from any
    song or album menu (Add to Playlist…, then a playlist or New Playlist…); save a Rediscover
    mix as a playlist.
  - A playlist's page: its cover (four artworks), Play, Shuffle, and its songs; tap a song to
    play from it, ✕ to remove it, drag the grip to move it (arrow keys on the grip too).
  - Playlists in the Library page, the desktop sidebar (added once to saved layouts) and as a
    phone tab option. Songs' icon is now a note, Playlists' the list.
  - A small dialog for names (the first text prompt in the app), glass with liquid glass on.
  - Not yet: syncing playlists between devices, smart playlists, importing M3U.
  - Tests: position keys (between, before, after, a thousand appends, no trailing zero); a real
    library through create, add (with duplicates), move up and down, remove one duplicate,
    rename, empty name, delete; the sidebar migration.
  - Checked in the real app at phone size: made one from an album's menu, added another album,
    reordered by dragging.
- **Owner's fourth round** (from a screen recording of the phone):
  - **Dock:** it flipped back and forth during a scroll. Now it needs a clear 48 px run one way
    and won't flip again until its animation is done (tested); the plain-blur swap during the
    move is gone (the glass stays liquid throughout); labels wait for the bar to widen.
  - **Scroll physics:** the tabs, player and Search bubble are damped springs the page drags
    with its speed (each with its own stiffness): they lean a few pixels with a brisk scroll and
    spring back with a slight overshoot (tested).
  - **The Search bubble moves:** it squashes and settles as the bar changes, and on the Search
    page it grows into the search field across the dock while the bar shrinks to a circle and
    the player steps aside (as in iOS 26); the page's own field hides.
  - **Letter island:** scrubbing an A–Z index shows the letter big in a round liquid glass lens at
    the top of the screen (growing out of a capsule like the Dynamic Island), where a finger
    can't cover it.
  - **A–Z in every Library list:** Albums (by artist or title) and Songs (by title, artist,
    album, or grouped by album, artist or genre) jump live as the finger slides, using where
    each letter starts in the core's own order (sort keys, so "The Beatles" is under B; tested);
    Artists keeps narrowing. Shown for lists long enough to need it.
  - **Settings:** a list of sections in rounded groups with coloured icons (Appearance, Layout,
    Keyboard, Custom CSS, Sound, Music Folders, Sync, Trash, About), each its own page; settings
    in rounded cards; switches instead of checkboxes (the knob stretches while held); bigger
    slider knobs; labels above controls on a phone. The Phone group shows only where the phone
    layout is in use, and the desktop-only groups only on the desktop.
  - **Now Playing** always opens on the artwork (lyrics and the queue are a tap away; the
    lyrics shortcut still opens on the lyrics).
  - **Landscape:** Android keeps the phone layout (and its liquid glass) in any orientation; Now
    Playing puts the cover beside the controls; the dock is centred and at most 520 px wide.
  - **Save Search** asks for a name in the app's own (glass) dialog: the web view's prompt
    doesn't show on Android.
  - **Linux liquid glass, again:** WebKitGTK 2.52 still drops a backdrop filter that includes an
    SVG displacement map (re-tested: the blur disappears), so in-page refraction stays
    Android-only. Instead: the desktop's rims light from the mouse pointer, the panels have a
    bevel and a faint colour fringe.
  - **The player bar is glass over the page** (desktop, glass panels, player at the bottom):
    pages run on under it, so album covers and artist pictures scroll by behind it, blurred,
    and each page's end scrolls clear of it. A see-through window option (the desktop showing
    through the app) came and went the same day; the owner wanted the artwork behind the bar
    instead. The virtual display here doesn't render backdrop blur, so the blur itself is
    untested here.
  - A spacing token used in several places (`--space-5`) didn't exist, so those margins were
    silently zero; it does now.
  - Checked in the real app at phone size, sideways (with a temporary always-phone build) and on
    the desktop. Touch and the phone's smoothness need the phone.
- Demo script: `docs/demos/M7.md`.

### Windows (started 2026-11-02, D63)
- Builds and packages on Windows: a CI job checks it (clippy, unit tests) and produces an
  installer (`cadenza-windows` artifact, an unsigned NSIS `.exe`, so Windows SmartScreen asks
  before running it the first time).
- **Sound:** WASAPI. "System Default" goes through the Windows mixer; every playback device is
  also listed for exclusive (bit-perfect) use. No DSD on Windows.
- **Media keys**, the Windows media overlay and lock screen through the System Media Transport
  Controls; system-wide shortcuts as on Linux; the tray icon and mini player as on Linux.
- Liquid glass refracts on Windows (its web view is Chromium, like Android's).
- Two Unix-only bits made portable: WavPack file names, and the scanner's quick "unchanged file"
  check (no inode on Windows; size and time decide).
- Untested on a real Windows machine: nothing here runs Windows. Try `docs/demos/Windows.md`.

### Auto Mixes (started 2026-12-12; design in `docs/AUTO_MIXES.md`)
Build order: data → engine → existing playlists onto the engine → the twelve mixes.

**Step 1, data — done:**
- **Listens** record the UTC offset when they start (the UI reports it at start and every 15
  minutes), the device (a stable id in `<data>/device-id`), where they were played from (album,
  playlist, mix, shuffle, queue) and whether they were skipped (stopped under 30 s or before half
  way). They sync with those fields; older listens and older devices still count.
- **History import**: Spotify's extended streaming history (JSON) or a CSV of artist, title, album
  and time (Last.fm exports), matched by artist and title ignoring case, accents and punctuation.
  Importing twice adds nothing. (The button comes with the Mixes settings in step 2.)
- **Feature table** (`track_features`, one row per audio, indexed): BPM and key from tags (which
  win) or from analysis with a confidence; whether the tempo is steady; R128 loudness and loudness
  range; onset rate; brightness; the energy score; the cover's dominant colour family and share;
  the original release year and date kept apart from the release's own.
- **Analysis** runs in the background after scans, in-house Rust on `realfft` and `ebur128`: tempo
  by onset autocorrelation, key by chroma against Krumhansl–Kessler profiles, onsets, spectral
  centroid. **Licences:** Essentia (AGPL-3.0), aubio, libKeyFinder (GPL-3.0) and the Queen Mary
  Vamp plugins (GPL-2.0) were considered and rejected for their licences; nothing GPL or AGPL is
  used. A file that can't be decoded is flagged and left out of mixes.
- **Artwork colours**: dominant colours in OKLCH with shares, borders and small text ignored, and
  ten colour families as OKLCH ranges.
- **Energy** formula in one place (`core/mixes/src/energy.rs`); every number in
  `core/mixes/src/config.rs`.
- Song Info shows what's known: tempo, key, energy, loudness range, cover colour, first release.
- Tests: analysis on synthetic click tracks and chords (fast tempos may read at half time; the
  Steady Tempo half/double-time option covers that), colour extraction on generated covers, and
  end to end on the fixtures (features filled, tags winning, listens' detail, history import).
- Wherever the prompt says "rated", favourites stand in: ratings were removed (D50).

**Step 2, the engine — done:**
- `cadenza-mixes` holds the engine: the generator interface (id, name, description, parameters
  with defaults, schedule, candidates with scores and one-line reasons, ordering, titles), seeded
  editions per (mix, period), and the rules every mix shares: exclusions ("skip when shuffling",
  never in mixes by song, artist, album or genre, "never in this mix" feedback, files that can't be
  decoded), variety (no artist twice within four, at most three per artist and two per album),
  25 tracks or 90 minutes, avoiding the last two editions, the 12-track minimum. Ordering helpers:
  musical flow (tempo with half/double time, Camelot key distance, energy), album runs kept
  together, an energy curve, a colour gradient, artist spacing.
- Editions are stored in the library (migration 8, items by audio hash); each mix keeps its last
  four plus pinned ones. A background thread makes due editions every ten minutes (time-of-day
  mixes an hour before their window); generation reads one snapshot and never touches files.
- Sync: editions, pins and "never in this mix" are ops; for each (mix, period) the edition made
  first wins on every device. Offline, each device makes its own.
- UI: **Your Mixes** on Home (cards with a mosaic, subtitle, when updated; time-based mixes during
  their window), **Mixes** in the sidebar and Library (every mix by group, past editions, why a
  mix is hidden or when it comes), the **mix page** (a reason beside each track; Play, Shuffle,
  Refresh, Pin, Save a Copy, Tune; remove a track or "never suggest" it), a **Tune** sheet,
  **Settings → Mixes** (each mix on or off, the time windows, what's kept out, importing listening
  history), and on songs **Common Thread…**, **Never in Mixes**, **Skip When Shuffling** (which
  shuffle now honours), and **Career Retrospective** on artist pages.

**Step 3, the existing automated playlists — done:** Rediscover's mixes are generators now
(Forgotten Favourites, Deep Cuts; its On This Day and time-of-day mixes are replaced by On This
Day, Mornings and Late Night). Rediscover keeps Album of the Day and Still Unplayed.

**Step 4, the twelve mixes — built, tested on synthetic history:** Common Thread (three a day),
Career Retrospective, Colour Mix, Steady Tempo, Wind Down, Mornings, Late Night, On This Day, This
Time Last Year, Rising, Fading, Comfort Rotation, Unfinished Business, The Backlog. Tested against
a synthetic library with three years of listening across three devices and three time zones
(selection and ordering rules of each; all mixes in well under the 20 s budget), end to end on
the fixtures (editions made, pinned, refreshed, saved, feedback, exclusions, playing as a mix
source) and between two paired devices (the first-made edition kept, pins syncing).
- Known gaps: the fixture library is too small for most theme and tempo mixes, so those were
  seen working only on the synthetic library; the phone layout shows the same pages, untested on
  a phone.

### Voice and Repair (started 2026-12-12; design in `docs/VOICE_AND_REPAIR.md`)

Prompt: `docs/spec/voice-and-repair-prompt.pdf`. Build order: AI layer → voice basics → voice
with AI → Repair without AI → Repair with AI.

**Step 1, AI layer — done except key sync.**
- [x] `core/ai`: per-feature modes (Off / Local only / Cloud allowed, falling back to local until
      a key exists), provider adapters for Anthropic, OpenAI, Gemini, OpenAI-compatible and Ollama
      with one strict tool per request, schema validation of answers, the request log
      (`ai-log.jsonl`), monthly budget cap and estimates from editable prices, cached answers,
      keys in the OS keychain or a private file (D65), the capability check runner. 12 tests.
- [x] Command schema (`core/voice/src/schema.rs`), with the voice probes for the capability check.
- [x] Settings → AI page (modes, providers, models, keys in a password field, budget, every
      number including prices, what leaves the device, request log with what was sent, saved
      answers), API and Tauri commands, capability check button.
- [x] Key sharing between devices (opt-in, Settings → Sync): `/secrets` on the device link,
      sealed; only between devices that both opt in; newest key wins; never in the sync folder.
      Test: `keys_are_shared_only_between_devices_that_opt_in`.

**Step 2, voice basics — built; waiting on the owner's phone test.**
- [x] `core/voice`: local grammar, library matching (accents, symbols, spoken numbers, Roman
      numerals, spelled-out letters, sound-alikes, aliases), resolution with pickers and
      confirmations, the AI request and answer reading. Phrase table: 82 synthesised transcripts
      including tricky names, all passing; AI path tested with answers in Anthropic, Gemini and
      OpenAI formats (synthetic until recorded).
- [x] Android speech to text: `listen` / `stopListening` in the plugin with the system
      recogniser (on-device recogniser on Android 12+ when available, otherwise offline preferred),
      RECORD_AUDIO asked on first use, partial results shown while speaking; the playback service
      doesn't pause for the recogniser's focus, and doesn't resume over a spoken "pause".
- [x] Voice sheet: mic button in the player bar and Now Playing, `Ctrl+Shift+V` (also as a
      system-wide shortcut), typing on every platform; music ducks to 25% while listening and
      comes back before the command runs; pickers for ambiguous names; the result in the toast
      with Undo; replies announced (aria-live) and optionally spoken.
- [x] Executor (`ui/src/voice/execute.ts`): every action through the UI's own calls, each with
      undo (queue, song and position restored after a play; inserted songs removed; favourites,
      volume, shuffle, repeat, playlists, exclusions, timers put back). 10 tests. The core now
      resolves every target to its songs (`trackIds`).
- [x] Sleep timer and stop after this song / album in the core (`timers` event).
- [x] Settings → Voice: speak replies, other names (aliases) for artists, albums, playlists, mixes.
- [ ] Owner test on the phone: `docs/demos/VOICE.md`.

**Step 3, devices and the wake word — built; waiting on the owner's phone test.**
- [x] Remote commands over sync: `remote/<target>/<time>-<sender>.json` in the sender's store, then
      a poke so the target runs a sync round at once. The target pulls its own `remote/` folder
      from peers and acts on commands under two minutes old, once each (`ApiEvent::Remote`).
      Commands older than a day are deleted.
- [x] "Play this on the desktop" sends the queue (as content hashes), song and position, then
      pauses here; Undo pauses it there and resumes here. "Pause / resume the desktop", each with
      Undo. Test: `one_device_controls_another` (two devices over loopback).
- [x] Wake word "Hey Cadenza" (Android, off by default; D66): Vosk keyword spotting limited to the
      phrase (`WakeWord.kt`), only while the app is on screen, handing over to push-to-talk's
      recogniser; Settings → Voice switch; a pill beside the microphone shows it and turns it off
      in one tap. The model downloads on first use. Compiles in CI's APK build; untested on a phone
      (no device here): `docs/demos/VOICE.md`.
- Not yet: speech recognition on the desktop (typing works there).

**Step 4, Repair without AI — in progress.**
- [x] `core/repair`: the deterministic checks (broken characters, track numbers in titles, missing
      / mixed / featured album artists, compilations, track numbers from file names, repeated
      track numbers, conflicting release ids, albums split by year, artist spellings across the
      library, genres against the style guide, missing and small artwork), run in sequence so
      fixes compose, each with source, confidence and reason. Answer-key test over broken and
      deceptively clean albums (99 Luftballons, 1979, 7 Seconds, Motörhead, The The, Simon &
      Garfunkel): every high- and medium-confidence change matches the key, nothing missed, no
      change on clean albums. Track totals are not guessed (half of a split album looks
      complete); they come with a matched release.
- [x] API: `repair_scan`, `repair_report` (kept on disk), `repair_apply` as one edit batch
      ("Library Repair: N changes"), revert through the edit history, settings (style guide,
      auto-apply of sure fixes, off by default). End-to-end test: break, scan, apply, revert.
- [x] UI: Library Repair page (Settings → Library Repair, or "open repair" by voice): findings by
      album with before → after, source and confidence; sure fixes pre-ticked; Apply; Revert.
- [x] MusicBrainz: search by album title, artist and track count; candidate releases looked up
      with recordings; each scored against the files (track count, lengths ± 3 s, titles, album
      title, artist, an existing release id); a clear winner proposes its values (titles,
      artists, album artist and sort name, numbers and totals, dates, label, catalogue number,
      barcode, MusicBrainz ids), close calls are flagged without changes. One request a second,
      progress events, stop and resume (per album, kept on disk). Opt-in: off until turned on in
      Library Repair. Tested against synthetic MusicBrainz answers (this environment can't reach
      musicbrainz.org) and end to end through apply. Found on the way: the tag writer follows
      Picard, so the recording id is written as `musicbrainz_trackid`.
- [x] AcoustID: opt-in under the MusicBrainz switch. Three songs an album (first, middle,
      last) are fingerprinted on the device with Chromaprint (rusty-chromaprint, MIT; the first
      two minutes, as `fpcalc` does) and looked up on AcoustID with only the key, fingerprint
      and length. Releases most of those songs are on join the MusicBrainz candidates, and a
      fingerprint match stands in for name evidence (track count and lengths must still fit),
      so an untagged album can be matched. The AcoustID key is kept in the keychain. Tested
      with synthetic AcoustID answers and end to end with generated songs (api.acoustid.org is
      unreachable here, and recording real answers needs a key).

**Step 5, Repair with AI — built; recorded responses pending.**
- [x] Close calls: when several MusicBrainz releases fit about as well, the Repair AI (if one is
      set up) gets the album's tags that tell releases apart, file names, lengths and the folder
      name (no paths, no comments or lyrics) and the candidates' track lists, and picks one or
      abstains through the `release_choice` tool. It can only pick a candidate, so every value
      still comes from MusicBrainz. Its "high" stands only when the scores agree (its pick is
      the best-scored); otherwise the finding is medium and not pre-ticked. No AI, an abstention,
      a failed request or a pick outside the list leaves the flag as before. Tested with answers
      in Anthropic, Gemini and OpenAI formats (synthetic until recorded) and end to end.
- [x] Capability check for Repair: two probes (pick the release with the bonus track; abstain
      on identical pressings).
- [x] Text cleanup: stray spaces are fixed without AI (sure). **Tidy Text with AI** sends
      albums whose text looks untidy (all capitals, all lower case, "ft"/"featuring") to the
      Repair AI as title / artist / album values only, and keeps a song's edits only if they
      keep its words (case, spacing, punctuation and the form of "feat." may change; a featured
      credit may move between artist and title). Always "Likely", never pre-ticked or
      auto-applied; the source names the model. Tested with Anthropic- and Gemini-format answers
      (one adding "(Remastered)", dropped) and end to end; the capability check gained a tidy
      probe.
- [x] Style guide editor in Library Repair: Various Artists name, fill album artist, join split
      albums, prefer "The", featured artists in the title, smallest cover size, the genre list
      and genre mapping.
- [x] Cover Art Archive: after a match (sure or chosen by AI), the release's front cover (the
      1200 px version) is fetched and compared with the album's own by a difference hash. No
      artwork: proposed as likely. The same picture, smaller than the style guide's minimum:
      replaced (sure). A different picture: flagged, nothing changed. Never generated or
      upscaled. The image goes into the artwork cache at lookup time and is written as the front
      cover on apply. Tested end to end with generated pictures (the archive itself is
      unreachable here).
- [x] Import inbox: with **Check new albums after each library scan** on (off by default),
      albums added since the last check are scanned without the network after each library
      scan; those with findings wait under **Needs Review** on the Library Repair page, and a
      toast says how many. Turning it on doesn't put the existing library in the inbox.
      **Review N New Albums** makes a report of just those. Tested end to end.
- [x] More of the style guide: version info in the title (brackets; "Song - Live" becomes
      "Song (Live)") or in its own field (`subtitle`, newly readable and writable in every tag
      format, as Picard maps it); the original year instead of the edition's (from the files'
      original date, sure, or from MusicBrainz's first release date on a match); sort names
      with "The" moved to the end; title case with words kept as written, or as released, for
      the AI tidy-up. Answer-key test for these choices ("01 - Village Green (Remastered 2018)
      [Bonus]" becomes title "Village Green", version "Remastered 2018, Bonus").
- [x] Classical conventions in the style guide: "Work: I. Movement" titles fill work, movement
      and movement name (only where two songs on the album share the work; never a lone colon
      title); optional movement-only titles (the "one spelling per composer" check here was removed on
      2026-12-13, see below). A MusicBrainz match also brings the
      composer, composer sort name and work id from the performed work's relationships. Tests:
      `classical_conventions`, and the composer in `a_clear_match_proposes_sourced_values`.
- [x] The recorder, `cargo xtask record-fixtures`, and replay tests for whatever it records
      (`core/api/tests/recorded.rs`).
- [x] Recorded MusicBrainz releases (Kind of Blue, OK Computer, The Four Seasons): parse, match
      from sloppy tags and propose their own values, composers included. MusicBrainz's "busy"
      (503) answers are retried with backoff, in the recorder and in the app.
- [ ] Recorded AI answers: need AI keys (Anthropic plus one other provider) here, or the
      recorder run on the owner's computer.

### Genre repair (2026-12-12, owner's report: "Pretty much all the genres are wrong. Rammstein was under rock instead of metal")
- [x] Library Repair proposes genres that fit the music, not just spellings from the genre list.
      MusicBrainz lookups now ask for genres (no extra request): a "Soundtrack" release group is
      Soundtrack (sure); otherwise album and artist genre votes are folded into broad families
      (likely, or sure on a landslide). Recorded answers: Mutter (Rammstein) → Metal from
      "industrial metal" / "neue deutsche härte" votes; Spider-Man: Original Motion Picture
      Score (Danny Elfman) → Soundtrack.
- [x] Offline: albums titled "Original Motion Picture Score/Soundtrack", "OST" and the like are
      proposed as Soundtrack in the plain scan.
- [x] **Check Genres with AI**: albums nothing else placed, 50 a request (title, artist, current
      genre only); one family or Unknown; always likely, never pre-ticked. Tested end to end with
      a synthetic Anthropic answer.
- [x] Genres already in the right family are kept ("Industrial Metal" stays); the new one is
      spelled the genre list's or library's way. Style guide: **specific genres** names the
      most-voted MusicBrainz genre instead ("Industrial Metal").

### Library Repair page, reorganised (2026-12-13, owner's report: "convoluted and confusing… unclear if anything is happening… unclear what the changes were and whether or not they were applied")
- [x] Applied findings are checked against the files once written (`repair_verify`): applied,
      partly applied (n of m songs) or not applied, with the file's actual value or why it can't
      be written. Several findings changing one field in one apply are judged by the final value.
      A fully applied finding isn't written twice; **Undo Last Apply** (`repair_undo`) undoes the
      batch and returns its findings to review. Tested end to end, including a song changed back
      before the check (partly applied, the note names the file and its value) and every field
      of a MusicBrainz match read back.
- [x] The page: one status line for whatever is running (scan, MusicBrainz, AI tidy, AI genres,
      writing, checking) with Stop where it can stop, and how the last step ended; the AI steps
      now report progress too. Findings in four lists (To Review, Applied, Didn't Apply, Notes)
      with counts; a sticky bar with the selection and Apply / Undo; "Find more fixes" buttons
      that show when they're done; settings (online lookups, automation, style guide) behind a
      Settings button. Checked in a browser preview at desktop and phone widths.

### Phone speed and the AI settings page (2026-12-12, owner's report: "CHUGGING on my A54")
- [x] Playback position no longer redraws the app: the 250 ms position events update only a
      small `position` slice of the store; only the progress bars, lyrics and seek shortcuts read
      it. The 60-per-second position timer is gone (lyrics tick at 100 ms; everything else uses
      the engine's own events).
- [x] "Full effects" in Appearance (refraction lens, tilt light, Now Playing's drifting colours),
      on by default on desktops and off by default on phones. The liquid glass look itself stays.
- [x] The AI settings page as three questions: *Use AI?* → *Where should it run?* (On this
      device, Local AI on my network, Cloud) → which model/service, its key inline, and which
      features use it. The log, what is sent and every number moved under Advanced. "On this
      device" means Ollama or LM Studio on the same computer; on phones it's greyed out with the
      reason, since no model ships inside the app. Tests: `ui/src/ai/setup.test.ts`.
- [x] DeepSeek as a named cloud service (address `https://api.deepseek.com`, model
      `deepseek-flash` filled in). An OpenAI-compatible cloud service without an address now says
      so instead of quietly sending to LM Studio's local address. When a server refuses a forced
      tool call (DeepSeek's thinking mode), the request is sent again with `tool_choice: "auto"`,
      and JSON written as text is accepted. The page says plainly whether AI is on, or what is
      still needed; a pasted key saves when you leave the field. Test:
      `openai_compatible_service_without_forced_tool_choice`.
- [x] A large voice button always in the phone dock, on the player's row (above Search in the
      liquid layout; beside the player in the plain one), so voice is one tap from every page.
- [x] Voice on phones as a spoken conversation (`ui/src/voice/Assistant.tsx`, `choose.ts`): glowing
      waves that follow the microphone level and the words as they're heard, no card. Done
      requests close at once with a brief spoken reply ("Got it", "Volume 40%", "Sorry, I didn't
      catch that") through Android's own text-to-speech. When a name could mean several things it
      asks "Which one: the album, or the song?" aloud and listens for the answer ("the album",
      "the second one", "the Amy Winehouse one"); the choices fill the screen, large and numbered, to read at a glance or tap.
      Listening ends 0.35 s after the recogniser hears the end of speech, or 0.9 s after the words
      stop changing, rather than at the recogniser's own (seconds-long) silence timeout. Tests:
      `ui/src/voice/choose.test.ts`.
- [x] Voice, from the owner's first try: "play 2pac" (heard as "Tupac") offered Diabolic, Deep,
      Tobey… Digits inside names now sound as words ("2pac" is "tupac"), and a short sound key
      that is only part of another no longer counts as close. The waves follow the words arriving
      when the recogniser reports no microphone level (on-device ones don't). The spoken question
      is short ("Which one?") when the full one would be long, so you can answer at once, and a
      tap counts even mid-sentence. Replies sound more like a person ("Here's Kind of Blue by
      Miles Davis.", "Sure.") in the best installed on-device voice. Test:
      `names_with_digits_and_short_sound_alikes`.
- [x] "Play …" while music played answered "Already playing": listening ended at the pause after
      "play", and a bare "play" means resume. It now waits longer when the words so far end on
      "play", "the", "by" and the like, and a bare "play" with music on asks "What would you like
      to hear?". The choices are read out while it already listens, so an answer counts mid-list
      (the question's own words coming back through the microphone are ignored: `isEcho`).
- [x] Now Playing has shuffle (left of previous) and repeat (right of next; off → all → one, with
      the "1" icon for one), dimmed until switched on. A "…" button beside the title, and holding
      (or right-clicking) the artwork, open the song's menu led by *Go to Album* and *Go to
      Artist* (the album artist, plus the song's own artist when it's a different single name),
      followed by the usual song actions; choosing one closes Now Playing first. Menus taller than
      the screen now stay on it and scroll (they were measured mid pop-in animation, at 94%).
- [x] "Play 50 Cent" offered Kanye West and eminem: an album artist took its alternative name
      from the sort tag of a song by someone else on the album (and "50 Cent" sorts first).
      Album artists now use the album's own sort name, and a sort name only counts if it is
      the same name rearranged ("Beatles, The"). Test: `only_a_rearranged_name_counts_as_a_sort_name`.
- [x] No more beeps around listening. They are the phone's speech recogniser's, and it can't
      be told not to play them, so Cadenza mutes notification and system sounds while the mic
      is open, and media only for the moments the beeps play (the mic opening, closing, "didn't
      catch that"). The spoken question waits for media to come back, and the mic now opens
      before it's asked. A stream you had muted yourself is left alone; nothing stays muted if
      the app closes mid-listen.
- [x] "Play a random album by D12" (also "any album by…", "an album from…", "a random D12
      album", "a random song by…") plays one of that artist's albums or songs at random. It was
      read as a name, "a random album", and came closest to the genre R&B. Tests: the phrase
      table, `a_random_album_is_one_of_theirs_and_varies`.
- [x] Styles and feelings, not just names. "Play some rock and roll" was offered two songs called
      "Rock n Roll": "some X" now means a genre first (with other ways of saying it: rock and
      roll → Rock, r and b → R&B, a genre named inside the request), then a name. Feelings and
      activities ("play me some chill music", "something upbeat", "some chill jazz", "music to
      study to", "songs for the gym", sad, sleep, party) become a temporary queue from what the
      analysis measured (energy, tempo, key); the AI path knows the new `mood` field too.
      Tests: `moods_and_genres_from_what_was_said`, the phrase table, the API voice test.
- [x] A decade, genre or mood plays about an hour, picked across albums and artists (two songs
      per album, three per artist, no skits, no artist twice running), instead of queueing all
      1,290 songs from the 2000s. Tests: `about_an_hour_from_many_albums_and_artists`,
      `skits_are_left_out_and_small_pools_still_fill`.
- [x] Rarely a list. Matching now settles almost everything itself: a clear leader plays; among
      near-ties the artist wins over the album over a song (so "Back in Black" plays the album,
      not its title song), then the one played far more. It asks only when the tied things are
      the same kind and nothing separates them (two albums called "Live" by different bands,
      played about as much), and then lists just those. A best match too weak to trust is "not
      found" (and goes to the AI path when set up) instead of a list of near-misses.
- [x] Answering over the spoken choices stops the voice at once. Stopping depended on knowing
      it was still talking, and the phone reported a long list finished after 8 seconds while
      still reading it; now any answer or tap stops speech, and a reply isn't counted finished
      while the phone is still speaking it.
- [x] Hold the power button to talk (Android). Cadenza registers as a digital assistant app
      (`AssistActivity`, the `ASSIST` and `VOICE_COMMAND` intents); chosen in Android's default
      apps, holding the power button (or the assistant gesture) opens Cadenza already listening,
      from a cold start too. Voice settings show whether it's set up and open the right page.
      Samsung phones also need Side button → Press and hold → Digital assistant, which older One
      UI versions don't offer (only Bixby or the power menu).
- [x] …and it now starts listening when Cadenza was already open. Android only brought the
      running app to the front, without the request; the request is now also left for the plugin
      to take whenever Cadenza comes to the front.
- [x] Still didn't listen, and did nothing over other apps (Calendar): Samsung's side button
      expects a real assistant. Cadenza is now one the standard way, a voice interaction service
      (`CadenzaVoiceService.kt`) whose session opens Cadenza listening over any app, like
      Gemini. Android requires an assistant to name a speech recognition service too; Cadenza's
      passes each request on to the phone's own recogniser unchanged, so other apps' voice
      input keeps working. The app also takes a waiting request whenever it comes on screen.
      Choose Cadenza again as the Digital assistant app after updating.
- [x] …then the button did nothing at all. The session asked Android to start Cadenza's main
      screen as an assistant activity, which it can't be (it keeps a single task of its own).
      The session now starts a see-through trampoline (`AssistActivity`) as its assistant
      activity, which is always allowed while it shows; the trampoline, being on screen, brings
      Cadenza to the front and only then hides the session (or after 4 s at most). Each step
      of a press is logged on the phone: Settings → Voice → "What happened on the last
      presses", so where it stops shows what's wrong. Untested on a phone.
- [x] …opened Cadenza but didn't listen. The "listen" event was sent once, possibly before the
      page had woken; it's now sent again every 0.7 s until the page takes the request (7 s at
      most), and the page notes "page heard the button" in the log.
- [x] **The cause** (from the owner's press log: "told to listen", then "asked the page again"
      until "the page never took the request"): the app never granted the webview permission to
      subscribe to the Android plugin's events (`registerListener`), so every
      `addPluginListener` was refused. The voice setup stopped at its first one, before the
      assistant listener and its start-up check. The plugin now declares the permission and the
      app's capability grants it. This also un-breaks the wake word's "heard" event and the live
      transcript and mic level while listening.

### Artist pictures, choosing several, Album of the Day (2026-12-13)
Design: `docs/DISCOVER.md`; demo: `docs/demos/DISCOVER.md`.
- [x] **Artist pictures**: found online (Deezer search, same name first, with follower counts),
      one of their covers, or your own image; or back to the latest cover. Several artists at
      once: each gets its same-named Deezer artist's picture, with progress; misses are listed.
      Stored per artist in the library (migration 9, `artist_art`); files untouched.
- [x] **Choosing several** in Songs, Albums and Artists (Ctrl/⌘-click, Shift-click, Ctrl/⌘-A, or
      **Select** for touch), with a bar: Edit Info… on all their songs at once (the multi-song
      editor), Play, Play Next, Add to Playlist…, Favourite, Move to Trash; artists also Change
      Picture…. Artist pages gained **Picture…** and **Edit Info…**; artists a right-click menu.
- [x] **Album of the Day** on Home (opt-in): seeds from recent plays and the library, Deezer's
      related artists scored across seeds, a weighted daily draw, one day in four a step further
      out; the most followed studio album not in the library and never suggested before; why,
      Another, Not for Me, Listen on Deezer, earlier days.
- Tests on Deezer answers recorded 2026-12-13 (`core/repair/tests/discover.rs`, and end to end
  in `core/api/tests/discover.rs`). Seen in a browser preview at desktop and phone widths; not
  yet on the phone or desktop app.
- Not yet: artist pictures don't sync between devices; Album of the Day can't play the album
  (it isn't in the library), only open it on deezer.com.

### Library Repair: Approve / Disapprove (2026-12-13)
- [x] Fixes that aren't sure (Likely, Check) have **Approve** and **Disapprove** instead of a tick
      box. Either takes the fix off the list at once and the rest move up. Approved: written
      now, or with any others approved meanwhile as soon as the write in progress finishes.
      Disapproved: never written, kept under a new **Disapproved** list (Undo in the message,
      Back to Review there). Sure fixes are still ticked and applied together.
- Test: `approve_and_disapprove_one_by_one` (`core/api/tests/repair.rs`): a disapproved fix
  leaves the files alone and comes back with Undo; a fix approved while another is being
  written waits, then is written and checked. Seen in a browser preview; not on a device.

### Library Repair on phones; sure fixes automatic; Album of the Day on YouTube (2026-12-13, owner's report: "a rats nest of half boxes half circles… half the ui is on top of each other or goes off the screen")
- **Sure fixes apply automatically** (`RepairSettings.apply_sure`, on by default; the old
  opt-in `autoApply` is dropped): any check that finds a sure fix (the scan, and each album of a
  MusicBrainz lookup) approves it and writes it through the same path as Approve
  (`approve_sure` → `write_approved`). Test: `sure_fixes_apply_on_their_own`; the other repair
  tests turn it off to apply fixes themselves.
- **No tick boxes**: every fix in To Review has Approve and Disapprove; in Didn't Apply, Try
  Again and Disapprove. The sticky bottom bar (tick counts, Apply N Fixes) is gone; Undo Last
  Write is a link in the status card.
- **One shape language**: cards (status, Find More Fixes, each album) and pills (buttons, list
  tabs, which wrap instead of squeezing into a segmented control). Confidence is coloured text,
  not a badge; counts are plain numbers in the tab. On a phone: one column, Find More Fixes
  full width, Approve/Disapprove sharing the width under the text, and room at the bottom for
  the tabs and microphone button. Checked at 390×844 for anything past the right edge (none).
- **Album of the Day**: Listen on Deezer and Another are gone; **Listen on YouTube** (a YouTube
  search for the album; the opener now allows only `https://www.youtube.com/*`) and **Not for
  Me** remain, and wrap rather than run off the screen. Earlier days open on YouTube too.

### Composers only from MusicBrainz (2026-12-13, owner's report: "it might be taking composers from one album and trying to apply them to another incorrectly")
- The owner was right. The local "Composer spelling" check took any composer tag that ended a
  longer credit elsewhere in the library as its short form, so "A. Young" on one Eminem song
  became the whole "Drake, Shawn Carter, … & A. Young" list from another album. The check is
  removed, along with its style option ("one spelling per composer"). Composers, composer sort
  names and work ids now come only from a MusicBrainz match (the recording's performed work and
  that work's composer credits), for every kind of music.
- Suggestions of the old check still undecided in a saved report are moved to Disapproved
  when the app starts ("Composers now come only from MusicBrainz"); ones already written stay
  in the edit history, where Undo can take them back. Test: `saved_composer_guesses_are_set_aside`;
  `classical_conventions` now checks no composer is guessed.

### Phone screens that ran off the edge; artist search shows only that artist (2026-12-13, owner's screenshots: the picture dialog cut off, "why does it recommend pictures from different artists", the selection bar, the repair page, AI settings)
- **Artist picture search**: Deezer's search also answers the artists its users play alongside
  (2Pac, DMX, The Game for "50 Cent"). Now only artists with the searched name are offered
  (most followed first, for same-named artists); only if none has the name are the closest
  three offered, under "No artist is called … These have similar names; check before choosing."
  Tests use recorded Deezer answers for "50 Cent" and a misspelt "Rammstien". Each choice is
  its picture and name only (no fan or album counts).
- **Dialogs on a phone** are sheets up from the bottom, the screen's width. The cause of the cut
  off picture dialog: `width: 100%` inside the centring grid sized to its content, so wide
  content pushed it past the edge. Tabs share the width, the search button is an icon, the
  pictures are two columns, the footer button is full width.
- **Choosing several on a phone**: the bar is a card with the count, Select All and Done on one
  line, then up to four equal buttons, icon over label (Edit Info, the view's own action, Play,
  More); the rest (Play Next, Add to Playlist, Favourite, Move to Trash) are under More.
- **Text boxes on a phone** all look alike: inputs without a `type` (Model, Address…) had no
  phone styling, and password and number boxes kept the browser's 3-D border. One rule now
  covers every text box and list box.
- **Library Repair**: cards rounded like the phone's settings cards (they followed the theme's
  corner size, square beside round buttons); Stop, Undo Last Write and Dismiss are buttons, not
  indented links.
- Not done: more photos per artist. Wikidata links many artists to their Deezer id and has a
  photo for them (on Wikimedia Commons), but this development environment can't reach the
  image server or get past Wikimedia's rate limit to test it.

### One look for every settings-like page (2026-12-13, owner: "The ui HAS to be wholly cohesive")
- Sync and Music Folders now use the same cards as Settings and Sound: This Device, Join a
  Device, Start Syncing, This Library, Status, Continue Listening, Devices, Conflicts; Folders,
  Last Scan, Tag Changes. Before, they were bare text under large headings. Their cards line up
  with the page's text.
- Every card title is the same small capitals heading: the AI page's "Where Should It Run?" and
  "Which Service?" (they were a third style), Sound's Equalizer and Convolution (beside their
  switches), and Library Repair's cards. "Use It For" matches the other questions.
- File paths are in the normal font and wrap, not typewriter text. Convolution with no file says
  "No impulse response chosen" instead of the browser's "No file chosen".
- Checked at phone width (390 px) with liquid glass: no page scrolls sideways.

### Chromecast (2026-12-13, owner: "i need you to implement chromecast")
- A Cast button in the player bar and in Now Playing opens "Play on": this phone or computer, and
  every Chromecast, Google TV and Nest speaker on the Wi-Fi. Picking one moves the current song
  there at the same position; Now Playing says where it's playing. Picking this device again
  brings it back, paused.
- One implementation for Android, Linux and Windows (`core/cast`, D67): mDNS discovery, the Cast
  protocol over TLS, Google's Default Media Receiver, and a small HTTP server the device fetches
  music and artwork from (a random token in every URL, only the songs sent to it).
- The queue, repeat, shuffle, play counts and the sleep timer stay in the engine, which drives the
  device instead of its output (`CastTarget`). Pausing, seeking and skipping on the TV or from
  Google Home show up in the app.
- MP3, AAC, Ogg, FLAC and WAV up to 96 kHz go as the file. ALAC, WavPack, APE, DSD, CUE tracks
  and higher rates are decoded and sent as 16-bit WAV, with byte ranges so seeking works. A file
  the device refuses is retried as WAV once, then skipped.
- Android while casting: no audio focus taken (the phone is silent), the volume buttons and the
  notification control the device, and a Wi-Fi lock keeps the phone reachable with the screen off.
- Owner's first try (Galaxy A54, Google TV Streamer): the TV wasn't found. The core's mDNS
  browse finds a Cast device fine on Linux, so on Android the sheet now also uses Android's own
  discovery (NsdManager, `CastDiscovery.kt`), and after 8 s with nothing it lists what the search
  heard (this device's address, replies per method, Android's discovery state) to report back.
- Not done: ReplayGain and the DSP chain don't apply on a Cast device (it decodes itself);
  crossfade and gapless across songs are the device's own (a short gap between songs).

### Next
1. **Owner tests**:
   - `docs/demos/Android.md` on the phone (decides whether Tauri stays the Android approach).
   - `docs/demos/M2.md` against a USB DAC.
   - `docs/demos/M3.md` on the desktop (tray, media keys).
   - `docs/demos/M4.md` on a copy of some music.
   - `docs/demos/M5.md` on the desktop, and liquid glass on the phone.
2. **Online lookup** (MusicBrainz, Cover Art Archive, Discogs, AcoustID) once the development
   environment may reach musicbrainz.org, coverartarchive.org (and archive.org), api.discogs.com
   and api.acoustid.org.
3. **M7: Mobile** (in progress): see the M7 section of `docs/ROADMAP.md`. The Android settings
   reset is fixed on the phone (owner's build, October 2026).
   - **Home recommendations:** Rediscover is built (option 3). Possible later: daily genre/era
     mixes, "because you played" from listening together, an opt-in online source for music the
     owner doesn't have yet.
4. **Sync on real devices:** run `docs/demos/M6.md` with the laptop and the phone on the home
   Wi-Fi, and fix whatever it finds before more sync features are built.
5. **The rest of M6, after that test**:
   - Remote control.
   - Syncing edits made in other tagging programs.
   - Partial mirrors (pin albums, a storage cap) come with M7.
6. **Windows:** run `docs/demos/Windows.md` on a Windows PC.

## Known limitations
These are shown or absent in the UI, never faked:
- **Sync**:
  - Only while devices are on the same network with Cadenza open on both. Networks that keep
    devices apart (guest Wi-Fi, "client isolation") can't sync, even with an address typed in.
  - Only edits made in Cadenza sync. Changes made by other taggers are picked up by each device's
    scan but not sent to the others.
  - Bit-identical copies of a song are one song to sync.
  - Moving files (the organiser) never syncs: where files live is each device's business.
  - A song is copied only from a device on the network now that offers it; it waits otherwise.
  - Devices' clocks must be within five minutes of each other (requests are time-stamped).
- **Untested on hardware.** Exclusive output, device reservation, DoP and native DSD have only run
  against ALSA's `null` and `file` devices (see Status).
- **Untested on a real desktop.** MPRIS was checked over D-Bus (`busctl`), not with media keys. The
  tray icon needs a StatusNotifier host (KDE, or GNOME with the AppIndicator extension); desktops
  without one show no icon, and the mini player and player bar still work.
- **Mini player** opens at the window manager's chosen spot each time; its position isn't saved.
- **Lyrics**: plain lyrics can be edited in Song Info; synced lyrics belong in a .lrc file beside
  the song (they aren't written into tags), and there is no online lookup.
- **Tag writing**:
  - ID3v2.3 has no place for a full original date (only its year, TORY) or for several values in
    one field (they are joined with "/", as other taggers write them).
  - A date frame another tagger wrote in a form Cadenza can't read is dropped when that file is
    edited.
  - Songs from a cue sheet (one file, many songs) are edited in the .cue file, not by Cadenza.
  - Undoing an artwork change needs the old images in Cadenza's artwork cache (they are put
    there when Song Info opens or a picture is changed).
- **Online lookup** (MusicBrainz, Discogs, AcoustID) isn't built yet (see Next).
- **Blur** behind glass panels needs WebKit's compositing; it wasn't visible on the test
  display, so check it on the desktop (`docs/demos/M5.md`). Panels stay readable without it.
- **Custom CSS** isn't offered on Android (the build prompt makes it a desktop feature).
- **Android**:
  - USB DACs play through Android's mixer; the bit-perfect USB path (API 34) isn't built.
  - If playback starts while Cadenza is in the background, Android 12+ may refuse the playback
    service; playing continues, without the screen-off guarantee.
  - Folders on cloud drives can't be added (they have no file path).
- **Device list.** It is read when the output menu opens; plugging in a DAC while the menu is open
  doesn't update it. A device that disappears mid-playback stops playback with an error.
- **Volume** is software only. Below 100% it ends bit-perfect playback, which the signal path says.
  Hardware mixer volume is not used yet.
- **Native DSD** is used whenever ALSA offers it. Its word layout (oldest byte most significant)
  follows MPD and is unverified on a real DAC.
- **Crossfade** skips tracks whose rate or channel count differ from the current one (D36).
- **EQ presets** are built in only; saving your own isn't there yet.
- **DSD** converted to PCM is 6 dB quieter than the DSD reference level (D24).
- **Not yet built:**
  - Online tag lookup.
  - Saved action presets (the case exceptions and the organiser pattern are remembered).
  - Favourites (the library has room for them; nothing sets them).
  - Syncing playlists (playlists themselves are built, M7).
  - Android's USB bit-perfect path (API 34 mixer attributes).
  - An allocator guard on the output thread.
  - A seek-latency benchmark.

  None of these have dead buttons.
- **32-bit integer FLAC** is reported as unsupported in the scan report (D22).
- **Search** matches word prefixes, not text in the middle of words (D23).

## Known issues / blockers
- **Android: the theme and look edits reset to defaults after closing the app** (owner report,
  October 2026). **Cause found; fix waiting to be confirmed on the phone.**
  - The startup message the M7 build added showed it: "state not managed for field `app` on
    command `settings`". On Android the page starts while the app is still opening the library,
    so the first calls (the saved look, Home's shelves) failed and the default look was shown.
    The saved look was never lost: nothing saves the look until it is changed. Linux opens the
    window only after the library is open, so it never happened there. Tag edits are read later,
    which is why they survived. My earlier note that Android starts exactly as Linux was wrong.
  - **Fix:** a `ready` command, and every call from the page waits until the core is open
    (`whenOpen` in `ui/src/api.ts`; gives up after 30 s). Tested with a core that opens after the
    page starts. Not reproducible on Linux, so the phone has the final word.
  - Also done earlier in M7: a settings file that partly fails to load keeps every value that
    reads, and the unreadable file is kept as `settings.json.unreadable`.
- **Android SDK/NDK cannot be downloaded in this environment.** The network policy denies
  `dl.google.com`, so Android builds happen in CI only.
  - CI signs the APK with the `ANDROID_KEYSTORE` / `ANDROID_KEYSTORE_PASSWORD` repository
    secrets (now set). Without them it would use a throwaway key.
  - The spike needs the owner's phone to run against the criteria in ARCHITECTURE §11.
- Fixture warnings are expected: ffmpeg decodes AAC without applying the edit list's end trim
  (D18). They are warnings, not failures, because ffmpeg isn't the system under test.

## Decisions
See ARCHITECTURE.md §13. Added during M0: D14–D19. Added during M1: D20–D28. Added during M2:
D29–D36. Added during M3: D37–D42. Added for Android: D43–D45. Added during M4: D46–D49. Added during M5: D50–D54.
