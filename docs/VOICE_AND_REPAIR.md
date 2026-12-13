# Voice control and Library Repair

Design for the two features in `docs/spec/voice-and-repair-prompt.pdf`, sharing one AI layer.
Status per step is in `docs/PROGRESS.md`; what to click is in `docs/demos/VOICE.md` and
`docs/demos/REPAIR.md`.

## What exists to reuse

| Prompt asks for | In the codebase | Reuse |
|---|---|---|
| Command system behind menus and shortcuts | `ui/src/shortcuts.ts` (actions with ids), `ui/src/actions.ts` (song menus), every action ends in an `api.*` call | Voice runs the same `api.*` calls from one executor in the UI, so the result and the toast are the same as clicking |
| Undo | Toasts with an Undo button (`store.toast(msg, action)`); tag edits are batches with `undo_edit` | Voice confirmations are toasts with Undo; Repair applies one edit batch per run, reverted with `undo_edit` |
| Remote control and handoff | `continue_from(device)` pulls playback from another device over sync (D64). Remote commands (play a queue, pause, resume) go to a paired device over the same encrypted link | "Continue from my phone" uses handoff. "Play this on the desktop" / "pause the desktop" send a remote command (voice step 3, built) |
| Batch tag editor (preview, undo, safe writes, history) | `core/api/src/edit.rs`: `TrackEdit`, safe writes (temp file and rename), edit batches with history and undo, sync of edits | Repair builds `TrackEdit`s and applies them as one batch |
| MusicBrainz and AcoustID lookup | None: only MusicBrainz ids read from tags (`musicbrainz_albumid`, release group) | Repair adds both clients (`core/repair`) |
| Artwork tools | `ArtworkEditor`, `PictureEdit` in `edit.rs`, art cache and colours in the library | Repair's artwork changes are `PictureEdit`s in the same batch |
| Library health checks | None yet (planned for M8 in `docs/ROADMAP.md`) | Repair's scan is the health check: deterministic checks over albums |
| Mixes engine | `core/mixes`, `Cadenza::make_mix`, `common_threads`, steady tempo generator | "Start Wind Down", "steady tempo 170 for 30 minutes", "Common Thread from this song" call these |
| Settings | `core/api/src/settings.rs`, one JSON file | AI settings (modes, providers, models, budget, prices) live there; keys never do |
| Keychain storage | None: D57 kept the sync key in a private file to avoid keychains | API keys go in the OS keychain where one exists (D65), else a private file |
| Sleep timer, stop after | None | Added to the player for voice step 2 |

## Architecture

```
            ┌─────────────── UI (React) ───────────────┐
 mic button │ VoiceBar: listening, transcript, result, │  Repair view: scan, report,
 shortcut   │ Undo, pickers; executor → api.* calls    │  review, apply, inbox
            └──────────┬───────────────────────────────┘
       Android plugin  │ invoke
  SpeechRecognizer ────┤
   (on device)         ▼
            ┌──────── core/api (Cadenza) ──────────────┐
            │ voice_interpret, voice_pick, voice_facts  │
            │ repair_scan/identify/propose/apply        │
            │ ai_settings, ai_set_key, ai_log, ai_check │
            └──┬──────────────┬───────────────┬─────────┘
               ▼              ▼               ▼
         core/voice      core/repair       core/ai
         grammar,        checks, MB/AID    modes, adapters,
         matcher,        clients, match,   log, budget, cache,
         schema,         propose, style    keys, capability
         resolve         guide             check
```

- `core/ai` knows nothing about music. Callers give it a system prompt, the user content, one
  tool schema, and a one-line summary of what is sent; it returns a validated JSON value.
- `core/voice` is pure: transcript in, `Outcome` out. It never touches audio, files or the
  network. The api glue builds its `Context` (names from the library) and runs the AI request.
- `core/repair` is pure apart from its HTTP clients, which take a transport so tests replay
  recorded responses.

## Shared AI layer (`core/ai`)

- **Modes per feature**: Off, Local only, Cloud allowed (default). Cloud allowed falls back to the
  local provider until a key exists (`FeatureAi::route`). Everything without AI works in every mode.
- **The settings page asks questions rather than showing modes** (`ui/src/ai/setup.ts`): *Use AI?*
  (No AI / Use AI), then *Where should it run?* (On this device: Ollama or LM Studio at localhost,
  desktop only, since no model ships inside the app; Local AI on my network: a server type and the
  computer's address; Cloud: a service, its key and a model), then which features use it. The
  answers become the per-feature modes above: No AI and unticked features are Off, the first two
  places are Local only, Cloud is Cloud allowed. The log, What Leaves This Device and every number
  sit under Advanced. A status line says "AI is on" or lists what's still needed.
- **OpenAI-compatible quirks**: a cloud OpenAI-compatible service needs its address (DeepSeek is
  listed by name with it filled in). If a server refuses the forced tool choice, the request is
  retried once with `tool_choice: "auto"`, and a JSON object in the text answer is accepted.
- **Providers**: one adapter interface (`adapters::build` / `adapters::parse`) over Anthropic
  (Messages API), OpenAI (chat completions), Google Gemini (generateContent), any
  OpenAI-compatible server, and Ollama (its OpenAI-compatible endpoint). LM Studio is
  OpenAI-compatible at its local address. Model names and addresses are settings; `AiConfig`
  only suggests a starting model.
- **Structured output**: every request carries exactly one tool whose schema is strict-compatible
  (all properties required, nullable when optional, no extras). Anthropic: strict tool with
  `tool_choice: auto` (forcing a tool is rejected by current models; the system prompt requires
  it and prose counts as no answer), plus the server-side refusal fallback. OpenAI: forced
  function with `strict: true`. Gemini: function calling in `ANY` mode with the schema converted
  to its OpenAPI subset. Every answer is validated against the schema before use.
- **Capability check**: when a model is picked, a few probe requests (from each feature) run on
  it and are validated; settings shows which feature needs it can't meet.
- **On-device model**: none bundled yet. Local servers (Ollama, LM Studio) serve as "local". When
  the chosen model can't handle a request (invalid or no structured answer), the app says so
  instead of guessing.
- **Minimal data**: see "What leaves the device" below.
- **Request log**: `<data>/ai-log.jsonl`, every request with time, feature, provider, host,
  model, the summary, the exact user content sent, tokens, cost and outcome. Never the key.
  Settings shows it with a plain-language summary per feature.
- **Cost**: per-model prices in `AiConfig.prices` (editable), unknown models priced at a
  conservative fallback so the cap still means something. A monthly cap (default $5) blocks
  cloud requests once reached. Repair shows an estimate before runs over 20 albums. Answers are
  cached by (feature, provider, model, schema, prompt, content), so an album isn't paid for twice.
- **Keys**: OS keychain (macOS Keychain, Windows Credential Manager, Linux Secret Service) via
  `keyring`; Android and keychain-less Linux use a private file in the data folder. Sharing keys
  with other devices is opt-in (Settings → Sync, off by default; `core/api/src/keys.rs`): a device
  that shares answers `GET /secrets` with its AI and AcoustID keys, sealed with the library key,
  and takes keys it lacks (or older ones) from devices that share theirs, straight into its own
  key store. Keys never enter the sync folder. Removing a key removes it on that device only.

All numbers are in `core/ai/src/config.rs` (`AiConfig`), overridable from settings.

## Voice

### Listening
- **On phones it's a conversation, not a sheet**: waves and live words while listening; a brief
  spoken reply when done, nothing left on screen; "which one?" asked aloud and answered by voice
  (kind words, positions, artist names, years; `matchChoice`), with the choices filling the screen, large and numbered, to tap as a fallback.
  Spoken requests always get a spoken answer; the Speak Replies setting covers typed ones.
- Push-to-talk: mic button in the player bar and Now Playing, and on phones a large round one
  always in the dock beside the player, above Search (`PhoneVoiceButton`); on desktop a global shortcut (hold
  to talk or tap to toggle).
- Speech to text on the device: Android's `SpeechRecognizer` with `EXTRA_PREFER_OFFLINE` in the
  system language, through the app's Android plugin. (Desktop speech to text — whisper.cpp — is
  out of scope for now, per the owner: "just build it for android for now". Desktop can type a
  command into the same box.)
- Ducking: playback volume drops while listening and is restored after; the signal path shows a
  "Voice ducking" stage while it lasts.
- Wake word (step 3, built; D66): "Hey Cadenza", Android only, off by default (Settings → Voice).
  Vosk keyword spotting on the phone with a grammar of the phrase alone, so it cannot transcribe
  anything else; nothing it hears is kept or sent. Only while Cadenza is on screen. On the phrase
  it frees the microphone and push-to-talk's recogniser takes the command, then it listens again.
  While on, a pill beside every microphone button says "Hey Cadenza"; one tap turns it off. The
  40 MB model downloads once the first time it is turned on (progress shows in the pill).

### Understanding
1. **Grammar** (`core/voice/src/grammar.rs`): transport, volume, shuffle, repeat, favourite, rate,
   queue, stop-after, sleep, what's playing, questions, add to playlist, never in mixes, start a
   mix, steady tempo, Common Thread, devices, Repair. Instant and offline.
2. **Matching** (`matcher.rs`): names folded (no accents or case, symbols spelled out —
   "Ke$ha" → "kesha", "P!nk" → "pink", "&" → "and" — spoken numbers and Roman numerals as digits,
   spelled-out letters joined), then scored by Jaro–Winkler on the words and on the joined
   letters, a sound-alike key, and word coverage. Aliases (sort names, MusicBrainz aliases once
   Repair has fetched them, spoken aliases the owner adds) count as names. A match is taken without
   asking only when it's ≥ 0.90 and 0.05 ahead of the next and isn't the same name and artist.
3. **AI path** (`ai.rs`): when the grammar doesn't understand or a name isn't found, the
   transcript and up to 8 candidate names go to the AI layer, which fills in the same schema.
4. **Resolve** (`resolve.rs`): ids for names, a picker for close matches ("Which Live?"), the
   confirmation sentence, or a message.

### Command schema

One flat object (`core/voice/src/schema.rs`, `intent_schema()`), every field present, null when
unused:

| Field | Meaning |
|---|---|
| `action` | play, shuffle_play, pause, resume, next, previous, set_volume, volume_up, volume_down, mute, shuffle_on/off, repeat_off/all/one, favourite, unfavourite, rate, play_next, play_later, stop_after_track, stop_after_album, sleep, cancel_sleep, whats_playing, question, add_to_playlist, never_in_mixes, start_mix, steady_tempo, common_thread, play_on_device, pause_device, resume_device, continue_here, open_repair, clarify, unsupported |
| `kind` | album, artist, track, playlist, mix, genre, decade, mood, current_track, current_album, current_artist, search, history, device |
| `name`, `artist` | the thing as meant; artist narrows albums and tracks |
| `candidate` | index of the chosen candidate (names then come from it exactly) |
| `number` | volume 0–100, stars 1–5, tempo BPM |
| `minutes` | sleep timer, mix length |
| `device`, `playlist`, `mix` | names for those actions |
| `question` | producer, composer, year, format, label, genre, album, artist, other |
| `since_days`, `until_days`, `colour` | history requests: a window in days ago and an artwork colour family; the app runs the query on its own database |
| `decade` | "90s jazz": 1990 with `name` "jazz" |
| `mood` | "some chill music", "music to study to": chill, upbeat, energetic, sad, focus, sleep, party or workout, with `name` the genre if said ("chill jazz") |
| `ask` | the clarifying question, or the reason for unsupported |

Matching settles almost everything without asking (`settle` in `core/voice/src/resolve.rs`):
a clear leader plays; among near-ties (within 0.03) the artist beats the album beats the song,
then the one played at least twice as often (and three or more times); only a tie between
things of the same kind that nothing separates asks, listing just the tied. A best match
under 0.84 is not found rather than offered.

Loose requests (a decade, a genre, a mood) play about an hour, not every matching song
(`core/voice/src/station.rs`): at most two songs per album and three per artist while there's
variety, no skits under a minute, never the same artist twice running, different each time.
"Some X" is a style before a name: "some rock and roll" is the Rock genre (also when the library
only has "Rock"), not a song called "Rock n Roll"; "some Radiohead" still finds the artist.
A mood is what the analysis measured (`core/voice/src/mood.rs`): energy, tempo and key. There is
no measure of happy or sad, so "sad" is the quieter songs in minor keys and "upbeat" the
livelier ones in major keys; songs not yet analysed can't fit a mood, and while too few are
analysed voice says so instead of guessing. Titles that start with a mood word stay titles
("play Happy", "play Born to Run").

Ratings: Cadenza has favourites, not stars (D50). "Rate this five stars" favourites (4–5),
1–2 stars removes the favourite, 3 says so.

### Feedback and safety
- Every result shows the transcript and the action ("Playing OK Computer by Radiohead") in a
  toast with Undo, announced to screen readers (`aria-live`). Spoken replies are optional
  (hands-free mode) through the platform's speech synthesis.
- Undo restores what the action changed: the queue and position for play/queue actions, the
  previous volume/shuffle/repeat, the favourite flag, the playlist item, the exclusion.
- Voice never edits tags in bulk: "fix my tags" opens Repair. Nothing voice can do deletes files
  or playlists; anything destructive added later goes through the on-screen confirmation.

## Library Repair

### Pipeline
1. **Scan** (no network): deterministic checks per album — missing or inconsistent album artist
   (an album that looks like it's by a featured artist), split albums (same title and album
   artist split by year, disc or artist credit), merged releases (duplicate track numbers,
   conflicting MusicBrainz ids), missing track/disc numbers and totals, titles carrying track
   numbers or version info ("01 - Song (Remastered 2011) [Bonus]"), "The" and accent variants of
   the same artist across the library, compilation flags vs. many track artists, genres outside the
   genre list, mis-encoded text (UTF-8 read as Latin-1: "BjÃ¶rk"), missing or small artwork.
2. **Identify**: AcoustID fingerprints (Chromaprint computed on the device from decoded audio;
   audio is never uploaded — only the fingerprint and duration go to AcoustID) and MusicBrainz
   search by tags, then a score per candidate release from track count, durations (± 3 s), titles,
   and existing ids. A clear winner is taken; when candidates are close, the AI compares them
   against the files' evidence and picks one or abstains.
3. **Propose**: field-level changes from the matched release and the style guide. The AI may tidy
   text the sources don't settle (capitalisation, where "feat." goes), choosing only between
   sourced values or reformatting existing text.
4. **Review**: a report grouped by album: before → after, the source (MusicBrainz release id,
   AcoustID, existing tag, style guide), confidence (high/medium/low) and a one-line reason.
   Sure (high-confidence) fixes are approved automatically as soon as any check finds them
   (scan or MusicBrainz) and written without review (`approve_sure`, setting `applySure`, on by
   default; the old opt-in `autoApply` is ignored). Every other fix has
   **Approve** and **Disapprove**: either takes it off the list at once and the rest move up.
   Approved fixes are written straight away, or, if a write is in progress, together as soon
   as it finishes (`repair_decide`; the waiting state is kept in the report, so it survives a
   restart). Disapproved ones are never written; they're listed under Disapproved, with Undo in
   the moment and Back to Review later (`repair_undecide`).
5. **Apply**: one edit batch through `edit.rs` (safe writes, history, sync); "Undo Last Write"
   undoes the batch. A fix that didn't fully apply has Try Again (approve again) and Disapprove.
6. **Check back**: once the batch is written, each applied finding's files are read back and
   the finding is recorded as applied, partly applied (n of m songs) or not applied, with what
   the file holds instead or why it can't be written. Findings move between the report's lists
   accordingly (To Review, Applied, Didn't Apply, Disapproved, Notes); a fully applied finding is never
   written twice, a partly applied one can be tried again.

### Rules
- **Grounding**: every factual value (dates, credits, track lists, ids) comes from a source record
  or an existing tag, and the report names it. No source: the value stays and is flagged.
- **AI choices**: the AI picks only by index among the candidates it was shown (a pick outside
  them is ignored), so its values are the release's. Its "high" counts only when the scores agree
  (its pick is the best-scored candidate); otherwise the finding is medium. It may abstain.
- **Track totals** are never guessed from the files (half of a split album looks complete); they
  come with a matched release.
- **Ids**: the recording id is written to `musicbrainz_trackid`, as Picard does.
- **Tidying is checked**: an AI tidy-up is kept for a song only if it has the same words as the
  tags it replaces (case, spacing, punctuation and the form of "feat." aside); it is never above
  medium confidence.
- **Online is opt-in**: MusicBrainz lookups are off until turned on in Library Repair.
- **Sure fixes apply automatically**: on by default (can be turned off); only high-confidence
  changes apply; medium and low wait for Approve or Disapprove.
- **Artwork**: front cover from the Cover Art Archive for the matched release, checked against the
  current artwork by perceptual hash (a different picture is flagged, not applied). Never generated
  or upscaled; if nothing better exists, flagged.
- **Rate limits**: MusicBrainz one request per second, AcoustID three per second; runs are
  resumable (progress saved per album) and show an estimated time.
- **Audio untouched**: only tags and pictures are written.

### Style guide
"The" handling and sort names; capitalisation (title case with exceptions, or as released);
featured artists in the artist field or the title; version info in its own field or the title; a
genre list with a mapping; genres as broad families or specific genres; original year or
release year; classical work/movement/composer;
fill a missing album artist; join albums split by inconsistent years.

Classical (built): "Symphony No. 5…: I. Allegro con brio" titles fill WORK, MOVEMENT and
MOVEMENTNAME when two or more songs on the album share the work (medium confidence, from the
title tag); the title can then hold only the movement. Composers are never guessed from other songs
in the library (an early "one spelling per composer" check, removed 2026-12-13, took whole
credit lists from one album for another). MusicBrainz lookups ask for recording → work →
composer relationships, so a match grounds COMPOSER, COMPOSERSORT and MUSICBRAINZ_WORKID.

### Genres (built)
A genre that doesn't fit the music ("Rock" on Rammstein, "Pop" on a film score) gets a proposed
genre, from three sources in order of trust:
- **MusicBrainz** (with a match): a release group typed "Soundtrack" is Soundtrack (sure);
  otherwise the genres MusicBrainz users voted for the album (weighted 0.6) and its artist (0.4)
  are folded into broad families (Metal, Rock, Punk, Pop, Hip-Hop, R&B, Electronic, Jazz, Blues,
  Classical, Soundtrack, Country, Folk, Reggae, Latin, Gospel, World: "industrial metal" and
  "neue deutsche härte" are Metal, "pop rock" Rock, "synth-pop" Pop). The winning family needs a
  third of the weight and half again the runner-up's; sure when it has three times the
  runner-up's and ten or more votes, otherwise likely. Close candidates count only when they all
  agree. The lookup asks for `genres` with the release, so it costs no extra request.
- **The album title** (no network): "Original Motion Picture Score", "Original Soundtrack",
  "OST", "Original Cast Recording" → Soundtrack (likely).
- **Check Genres with AI** (opt-in button): albums nothing else placed go to the Repair AI, 50 a
  request, as album title, artist and current genre only. It answers one family from the list or
  Unknown; Unknown and anything off the list are dropped. Always likely, never pre-ticked.

A song whose genre is already in the proposed family is left alone ("Industrial Metal" is never
flattened to "Metal"), and so is an album where most songs already fit. The new genre is spelled
as the owner's genre list spells that family (no proposal if the list has none), else as the
library already spells it ("Hip Hop" over "Hip-Hop" if that's what's used), else the family's
name; with **specific genres** on, MusicBrainz's most-voted genre in the family ("Industrial
Metal").

### When it runs
On demand for a selection or the whole library; optionally on new imports, which land in a
"Needs review" inbox.

## What leaves the device

| Feature | Destination | Exactly what is sent |
|---|---|---|
| Voice, AI path | The chosen AI provider (cloud only in Cloud mode) | The transcript text, whether something is playing (yes/no), and up to 8 candidate names (kind, name, artist). No audio, no history, no file paths |
| Voice, history requests | Nothing extra | The model returns a query (days ago, colour); the app runs it against the local database |
| Repair, identify (opt-in) | AcoustID (`api.acoustid.org`) | For three songs an album: the Chromaprint fingerprint (first two minutes) and the duration. The AcoustID key the owner saved |
| Repair, identify | MusicBrainz (`musicbrainz.org`) | Search terms from one album's tags (album, artist, track count) and release ids; a user agent naming the app |
| Repair, artwork | Cover Art Archive (`coverartarchive.org`) | The MusicBrainz release id |
| Repair, AI | The chosen AI provider | One album at a time: tags, file names (not paths), durations, folder name, and the candidate releases' track lists |
| Repair, AI genres (button) | The chosen AI provider | Up to 50 albums a request: album title, album artist and current genre. No songs, paths or other tags |
| Voice, other devices | Only the paired device named | Play: the queue as content hashes, the song's place and position. Pause / resume: nothing else. Over the encrypted sync link, never the internet |
| Wake word (first use only) | alphacephei.com | Nothing: a plain download of the public speech model |
| Keys, shared (opt-in) | Only the owner's paired devices that also share keys | The AI and AcoustID keys and when each was set, sealed with the library key, over the local network |
| Keys | Only the provider they belong to | In the request header; never logged |

## Recorded responses

Tests never use the network. Responses are replayed from files: `recorded-*` were captured from
the real service (with keys removed), `synthetic-*` are hand-written in the service's documented
format until a recording exists. This environment blocks musicbrainz.org, api.acoustid.org and
coverartarchive.org, and has no AI keys, so the first fixtures are synthetic.

The recorder (built): `cargo xtask record-fixtures --ai anthropic=claude-opus-5-5,gemini=<model>
--keys <Cadenza data folder>` runs every voice and repair capability probe against each provider
and saves the answers as `recorded-ai-<provider>-<feature>.json`; it also searches MusicBrainz for
a few well-known albums (`--mb "Album|Artist;…"`, one classical for composer relationships) and
saves each looked-up release as `recorded-mb-release-<id>.json`. Keys are read from the data
folder's key store (or added by a network proxy) and never written to a recording. The replay
tests (`core/api/tests/recorded.rs`) run in CI: every recorded provider's answers must pass the
same probes, and every recorded release must parse, match an album built from it with sloppy
tags, and propose its own values.

## Test plans

- **AI layer** (`core/ai`): request shapes for every provider; parsing answers, refusals, prose,
  truncation and errors from each; routing (cloud falls back to local without a key); the log
  never holds a key; budget cap blocks before sending; cache answers without sending; schema
  validation rejects bad answers.
- **Voice** (`core/voice/tests`): the phrase table (`phrases.txt`, 80+ synthesised transcripts with
  expected outcomes, including tricky names: Sigur Rós, Björk/"byork", AC/DC/"a c d c", Ke$ha,
  P!nk, blink-182 said as "one eighty two", Led Zeppelin IV said as "four", "nineteen eighty
  four", two albums called Live). The AI path with answers in Anthropic, Gemini and OpenAI formats:
  loose history requests, candidate choice, clarifying questions; and what is sent.
- **Repair** (`core/repair/tests`): a fixture library of generated audio (sine sweeps, no music)
  with deliberately broken tags covering every check; recorded MusicBrainz, AcoustID and AI
  responses (AI from at least two providers); proposals checked against an answer key. Gate: at
  high confidence, ≥ 99% of proposed changes correct, and no ungrounded factual value.
- **End to end** (`core/api/tests`): interpret → execute → undo for voice; scan → identify →
  propose → apply → revert for Repair, with the edit batch and history checked.
