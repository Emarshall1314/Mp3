// Typed wrappers over the shell's commands. Every call into the core goes through this module.
import { invoke as call } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AlbumDetail,
  AlbumRow,
  AlbumSort,
  ApiEvent,
  Appearance,
  CastStatus,
  Browse,
  SavedTheme,
  ArtistPage,
  ArtistRow,
  ArtistPhoto,
  DailyAlbum,
  EditBatch,
  EditStatus,
  BuildInfo,
  DspSettings,
  EqBand,
  Home,
  LetterStart,
  Playlist,
  PlaylistDetail,
  Rediscover,
  ImportedEq,
  LibraryStats,
  LoudnessStatus,
  Lyrics,
  Outputs,
  PlayerState,
  Repeat,
  ReplayGainSettings,
  Root,
  SavedSearch,
  ScanStatus,
  SearchResults,
  Settings,
  RenamePlan,
  SongSort,
  StoredArt,
  SyncConflict,
  NearbyDevice,
  PlaySource,
  Features,
  FeatureStatus,
  ImportReport,
  MixInfo,
  EditionDetail,
  Exclusion,
  MixSettings,
  SyncSettings,
  SyncStatus,
  TrackEdit,
  TrashItem,
  TrackRow,
  TrackTags,
  AiEstimate,
  AiFeature,
  AiLogEntry,
  AiOverview,
  AiProvider,
  AiSettings,
  CapabilityReport,
  ProviderSettings,
  TimerStatus,
  VoiceChoice,
  VoiceField,
  VoiceIntent,
  VoiceResult,
  VoiceSettings,
  RepairInbox,
  RepairReport,
  RepairSettings,
  IdentifyStatus,
} from './types';

let opened: Promise<void> | null = null;

/// Resolves once the core is open. On Android the page starts while the shell is still opening
/// the library; a call before then fails ("state not managed"), which used to show the default
/// look at every start. Gives up waiting after 30 s, so a core that never opens still reports
/// errors rather than hanging.
export function whenOpen(): Promise<void> {
  opened ??= (async () => {
    for (let i = 0; i < 600; i++) {
      try {
        if (await call<boolean>('ready')) return;
      } catch {
        return;
      }
      await new Promise((r) => setTimeout(r, 50));
    }
  })();
  return opened;
}

let onPlay: ((album?: number) => void) | null = null;

/// Called whenever a new queue starts from a page (an album, a list of songs), so the app can
/// remember where the music came from (swiping right in Now Playing goes back there).
export function setPlayListener(listener: (album?: number) => void) {
  onPlay = listener;
}

function played<T>(call: Promise<T>, album?: number): Promise<T> {
  onPlay?.(album);
  return call;
}

async function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  await whenOpen();
  return call<T>(command, args);
}

export const api = {
  buildInfo: () => invoke<BuildInfo>('build_info'),
  roots: () => invoke<Root[]>('roots'),
  addRoot: (path: string) => invoke<Root>('add_root', { path }),
  removeRoot: (id: number) => invoke<null>('remove_root', { id }),
  rescan: () => invoke<null>('rescan'),
  scanStatus: () => invoke<ScanStatus>('scan_status'),
  stats: () => invoke<LibraryStats>('stats'),
  songs: (sort: SongSort, desc: boolean, offset: number, limit: number) =>
    invoke<TrackRow[]>('songs', { sort, desc, offset, limit }),
  albums: (sort: AlbumSort, offset: number, limit: number) =>
    invoke<AlbumRow[]>('albums', { sort, offset, limit }),
  album: (id: number) => invoke<AlbumDetail>('album', { id }),
  artists: () => invoke<ArtistRow[]>('artists'),
  artistAlbums: (name: string) => invoke<AlbumRow[]>('artist_albums', { name }),
  browse: (genre: string | null, artist: string | null) =>
    invoke<Browse>('browse', { genre, artist }),
  artistPage: (name: string) => invoke<ArtistPage>('artist_page', { name }),
  home: () => invoke<Home>('home'),
  albumLetters: (sort: AlbumSort) => invoke<LetterStart[]>('album_letters', { sort }),
  songLetters: (sort: SongSort, desc: boolean) =>
    invoke<LetterStart[]>('song_letters', { sort, desc }),
  playlists: () => invoke<Playlist[]>('playlists'),
  playlist: (id: number) => invoke<PlaylistDetail>('playlist', { id }),
  createPlaylist: (name: string, trackIds: number[] = []) =>
    invoke<Playlist>('create_playlist', { name, trackIds }),
  renamePlaylist: (id: number, name: string) => invoke<null>('rename_playlist', { id, name }),
  deletePlaylist: (id: number) => invoke<null>('delete_playlist', { id }),
  addToPlaylist: (id: number, trackIds: number[]) =>
    invoke<null>('add_to_playlist', { id, trackIds }),
  removeFromPlaylist: (id: number, itemIds: number[]) =>
    invoke<null>('remove_from_playlist', { id, itemIds }),
  /// Moves an item to just before `before` (another item), or to the end with null.
  moveInPlaylist: (id: number, itemId: number, before: number | null) =>
    invoke<null>('move_in_playlist', { id, itemId, before }),
  /// Today's Rediscover, by the owner's clock (days start at their midnight).
  rediscover: () =>
    invoke<Rediscover>('rediscover', { offsetMin: -new Date().getTimezoneOffset() }),
  search: (query: string, limit: number) => invoke<SearchResults>('search', { query, limit }),
  savedSearches: () => invoke<SavedSearch[]>('saved_searches'),
  saveSearch: (name: string, query: string) => invoke<SavedSearch>('save_search', { name, query }),
  deleteSavedSearch: (id: number) => invoke<null>('delete_saved_search', { id }),
  playTracks: (ids: number[], start: number, shuffle = false, source: PlaySource | null = null) =>
    played(invoke<null>('play_tracks', { ids, start, shuffle, source })),
  /// Minutes east of UTC here now: listens record it, so time of day survives travel.
  setUtcOffset: () => invoke<null>('set_utc_offset', { minutes: -new Date().getTimezoneOffset() }),
  importHistory: (text: string) => invoke<ImportReport>('import_history', { text }),
  trackFeatures: (trackId: number) => invoke<Features | null>('track_features', { trackId }),
  featuresStatus: () => invoke<FeatureStatus>('features_status'),
  mixes: () => invoke<MixInfo[]>('mixes'),
  mixEdition: (id: number) => invoke<EditionDetail>('mix_edition', { id }),
  /// A fresh edition now, or an on-demand one with parameters; its id.
  makeMix: (mixId: string, params: Record<string, unknown> | null = null) =>
    invoke<number>('make_mix', { mixId, params }),
  pinEdition: (id: number, pinned: boolean) => invoke<null>('pin_edition', { id, pinned }),
  saveEditionCopy: (id: number, name: string) =>
    invoke<Playlist>('save_edition_copy', { id, name }),
  removeFromEdition: (id: number, pos: number) => invoke<null>('remove_from_edition', { id, pos }),
  neverInMix: (mixId: string, trackId: number, never: boolean) =>
    invoke<null>('never_in_mix', { mixId, trackId, never }),
  exclusions: () => invoke<Exclusion[]>('exclusions'),
  setExclusion: (exclusion: Exclusion, on: boolean) =>
    invoke<null>('set_exclusion', { exclusion, on }),
  commonThreads: (trackId: number) => invoke<[string, string][]>('common_threads', { trackId }),
  mixSettings: () => invoke<MixSettings>('mix_settings'),
  setMixSettings: (mixes: MixSettings) => invoke<null>('set_mix_settings', { mixes }),
  playEdition: (id: number, start = 0, shuffle = false) =>
    played(invoke<null>('play_edition', { id, start, shuffle })),
  playAlbum: (albumId: number, start: number, shuffle = false) =>
    played(invoke<null>('play_album', { albumId, start, shuffle }), albumId),
  playSongs: (sort: SongSort, desc: boolean, index: number, shuffle = false) =>
    played(invoke<null>('play_songs', { sort, desc, index, shuffle })),
  playNext: (ids: number[]) => invoke<null>('play_next', { ids }),
  playLater: (ids: number[]) => invoke<null>('play_later', { ids }),
  player: () => invoke<PlayerState>('player'),
  queueWindow: (offset: number, limit: number) =>
    invoke<TrackRow[]>('queue_window', { offset, limit }),
  tracks: (ids: number[]) => invoke<TrackRow[]>('tracks', { ids }),
  toggle: () => invoke<null>('toggle'),
  next: () => invoke<null>('next'),
  previous: () => invoke<null>('previous'),
  seek: (positionMs: number) => invoke<null>('seek', { positionMs: Math.round(positionMs) }),
  setVolume: (volume: number) => invoke<null>('set_volume', { volume }),
  outputs: () => invoke<Outputs>('outputs'),
  setOutput: (id: string) => invoke<null>('set_output', { id }),
  setDop: (id: string, on: boolean) => invoke<null>('set_dop', { id, on }),
  castStatus: () => invoke<CastStatus>('cast_status'),
  /// Starts looking for Cast devices; more arrive as `cast` events.
  castSearch: () => invoke<CastStatus>('cast_search'),
  castConnect: (id: string) => invoke<null>('cast_connect', { id }),
  castDisconnect: () => invoke<null>('cast_disconnect'),
  settings: () => invoke<Settings>('settings'),
  lyrics: (trackId: number) => invoke<Lyrics | null>('lyrics', { trackId }),
  artworkPalette: (hash: string) => invoke<[number, number, number][]>('artwork_palette', { hash }),
  dsp: () => invoke<DspSettings>('dsp'),
  setDsp: (settings: DspSettings) => invoke<null>('set_dsp', { settings }),
  replayGain: () => invoke<ReplayGainSettings>('replay_gain'),
  setReplayGain: (settings: ReplayGainSettings) => invoke<null>('set_replay_gain', { settings }),
  setCrossfade: (seconds: number) => invoke<null>('set_crossfade', { seconds }),
  storageAccess: () => invoke<boolean>('storage_access'),
  requestStorageAccess: () => invoke<boolean>('request_storage_access'),
  pickMusicFolder: () => invoke<string | null>('pick_music_folder'),
  toggleMiniPlayer: () => invoke<null>('toggle_mini_player'),
  trackTags: (ids: number[]) => invoke<TrackTags[]>('track_tags', { ids }),
  editTracks: (edits: TrackEdit[], description: string) =>
    invoke<number>('edit_tracks', { edits, description }),
  editStatus: () => invoke<EditStatus>('edit_status'),
  cancelEdit: () => invoke<null>('cancel_edit'),
  editHistory: (limit: number) => invoke<EditBatch[]>('edit_history', { limit }),
  undoEdit: (batch: number) => invoke<number>('undo_edit', { batch }),
  artistPhotoSearch: (name: string) => invoke<ArtistPhoto[]>('artist_photo_search', { name }),
  setArtistPhoto: (names: string[], url: string) =>
    invoke<string>('set_artist_photo', { names, url }),
  findArtistPhoto: (name: string) => invoke<boolean>('find_artist_photo', { name }),
  setArtistArt: (names: string[], hash: string, source: 'cover' | 'file') =>
    invoke<null>('set_artist_art', { names, hash, source }),
  resetArtistArt: (names: string[]) => invoke<null>('reset_artist_art', { names }),
  /// Today's album (`day`: the local date); null when Album of the Day is off or found nothing.
  albumOfTheDay: (day: string) => invoke<DailyAlbum | null>('album_of_the_day', { day }),
  anotherAlbum: (day: string, notForMe: boolean) =>
    invoke<DailyAlbum | null>('another_album', { day, notForMe }),
  discoverHistory: () => invoke<DailyAlbum[]>('discover_history'),
  setDiscover: (on: boolean) => invoke<null>('set_discover', { on }),
  importArtwork: (path: string) => invoke<StoredArt>('import_artwork', { path }),
  saveCoverToFolder: (trackId: number) => invoke<string>('save_cover_to_folder', { trackId }),
  previewOrganise: (ids: number[], pattern: string) =>
    invoke<RenamePlan[]>('preview_organise', { ids, pattern }),
  organise: (ids: number[], pattern: string) => invoke<number>('organise', { ids, pattern }),
  setTagBackups: (on: boolean) => invoke<null>('set_tag_backups', { on }),
  startupProblems: () => invoke<string[]>('startup_problems'),
  songIds: (sort: SongSort, desc: boolean) => invoke<number[]>('song_ids', { sort, desc }),
  setFavourite: (ids: number[], on: boolean) => invoke<null>('set_favourite', { ids, on }),
  trash: (ids: number[]) => invoke<TrashItem[]>('trash', { ids }),
  trashItems: () => invoke<TrashItem[]>('trash_items'),
  restore: (id: number) => invoke<null>('restore', { id }),
  purge: (id: number) => invoke<null>('purge', { id }),
  emptyTrash: () => invoke<null>('empty_trash'),
  syncStatus: () => invoke<SyncStatus>('sync_status'),
  setSyncSettings: (settings: SyncSettings) =>
    invoke<SyncStatus>('set_sync_settings', { settings }),
  /// Starts a library with this device in it; others join with its pairing code.
  syncStart: () => invoke<SyncStatus>('sync_start'),
  /// Joins the library of a device (its id from `syncNearby`, or an address) with its code.
  syncJoin: (device: string, code: string) => invoke<SyncStatus>('sync_join', { device, code }),
  syncLeave: () => invoke<SyncStatus>('sync_leave'),
  syncNearby: () => invoke<NearbyDevice[]>('sync_nearby'),
  syncNow: () => invoke<null>('sync_now'),
  continueFrom: (deviceId: string) => invoke<null>('continue_from', { deviceId }),
  remotePlayOn: (deviceId: string) => invoke<null>('remote_play_on', { deviceId }),
  remotePause: (deviceId: string) => invoke<null>('remote_pause', { deviceId }),
  remoteResume: (deviceId: string) => invoke<null>('remote_resume', { deviceId }),
  syncConflicts: () => invoke<SyncConflict[]>('sync_conflicts'),
  resolveConflict: (audioHash: string, field: string, values: string[]) =>
    invoke<null>('resolve_conflict', { audioHash, field, values }),
  setAppearance: (appearance: Appearance) => invoke<null>('set_appearance', { appearance }),
  themes: () => invoke<SavedTheme[]>('themes'),
  safeMode: () => invoke<boolean>('safe_mode'),
  setGlobalShortcuts: (bindings: [string, string][]) =>
    invoke<{ wayland: boolean; failed: [string, string][] }>('set_global_shortcuts', { bindings }),
  setVisualizer: (on: boolean) => invoke<null>('set_visualizer', { on }),
  spectrum: (bands: number) => invoke<number[]>('spectrum', { bands }),
  saveTheme: (
    id: string | null,
    theme: SavedTheme['theme'] | Omit<SavedTheme['theme'], 'format' | 'version'>,
  ) => invoke<SavedTheme>('save_theme', { id, theme }),
  importTheme: (text: string) => invoke<SavedTheme>('import_theme', { text }),
  deleteTheme: (id: string) => invoke<null>('delete_theme', { id }),
  exportTheme: (
    theme: SavedTheme['theme'] | Omit<SavedTheme['theme'], 'format' | 'version'>,
    path: string,
  ) => invoke<string>('export_theme', { theme, path }),
  loudnessStatus: () => invoke<LoudnessStatus>('loudness_status'),
  analyzeLoudness: () => invoke<null>('analyze_loudness'),
  importAutoeq: (path: string) => invoke<ImportedEq>('import_autoeq', { path }),
  eqCurve: (preampDb: number, bands: EqBand[], freqs: number[]) =>
    invoke<number[]>('eq_curve', { preampDb, bands, freqs }),
  playIndex: (index: number) => invoke<null>('play_index', { index }),
  removeFromQueue: (index: number) => invoke<null>('remove_from_queue', { index }),
  moveInQueue: (from: number, to: number) => invoke<null>('move_in_queue', { from, to }),
  clearUpcoming: () => invoke<null>('clear_upcoming'),
  setRepeat: (repeat: Repeat) => invoke<null>('set_repeat', { repeat }),
  setShuffle: (on: boolean) => invoke<null>('set_shuffle', { on }),
  /// Library Repair: reads tags and runs the checks (no network); all albums with null.
  repairScan: (albumIds: number[] | null = null) =>
    invoke<RepairReport>('repair_scan', { albumIds }),
  repairReport: () => invoke<RepairReport | null>('repair_report'),
  /// Applies the chosen findings (indexes into the report) as one edit batch; its id.
  repairApply: (madeAt: number, findings: number[]) =>
    invoke<number>('repair_apply', { madeAt, findings }),
  /// Looks the report's albums up on MusicBrainz (about 4 s an album); resumes where it stopped.
  repairIdentify: (madeAt: number) => invoke<RepairReport>('repair_identify', { madeAt }),
  repairTidy: (madeAt: number) => invoke<RepairReport>('repair_tidy', { madeAt }),
  repairGenres: (madeAt: number) => invoke<RepairReport>('repair_genres', { madeAt }),
  repairInbox: () => invoke<RepairInbox>('repair_inbox'),
  setAcoustidKey: (key: string | null) => invoke<boolean>('set_acoustid_key', { key }),
  hasAcoustidKey: () => invoke<boolean>('has_acoustid_key'),
  repairReviewInbox: () => invoke<RepairReport>('repair_review_inbox'),
  repairStop: () => invoke<null>('repair_stop'),
  /** Reads back the files of applied findings once written; records what took. */
  repairVerify: (madeAt: number) => invoke<RepairReport>('repair_verify', { madeAt }),
  /** Undoes the report's last apply and lets its findings be applied again. */
  /// Approve (written now, or once the current write finishes) or turn down one fix.
  repairDecide: (madeAt: number, finding: number, approve: boolean) =>
    invoke<RepairReport>('repair_decide', { madeAt, finding, approve }),
  /// Back to review: a turned-down fix, or an approved one not yet written.
  repairUndecide: (madeAt: number, finding: number) =>
    invoke<RepairReport>('repair_undecide', { madeAt, finding }),
  repairUndo: (madeAt: number) => invoke<number>('repair_undo', { madeAt }),
  repairStatus: () => invoke<IdentifyStatus>('repair_status'),
  repairSettings: () => invoke<RepairSettings>('repair_settings'),
  setRepairSettings: (repair: RepairSettings) => invoke<null>('set_repair_settings', { repair }),
  /// Understands what was said: the local grammar first, the AI layer if it's on.
  voiceInterpret: (transcript: string) => invoke<VoiceResult>('voice_interpret', { transcript }),
  /// Continues a command after the person picked from a list.
  voicePick: (transcript: string, intent: VoiceIntent, field: VoiceField, choice: VoiceChoice) =>
    invoke<VoiceResult>('voice_pick', { transcript, intent, field, choice }),
  voiceSettings: () => invoke<VoiceSettings>('voice_settings'),
  setVoiceSettings: (voice: VoiceSettings) => invoke<null>('set_voice_settings', { voice }),
  /// Pauses after `minutes`; null cancels.
  setSleepTimer: (minutes: number | null) => invoke<null>('set_sleep_timer', { minutes }),
  /// Stops after this song, or this album; the song it stops after.
  stopAfter: (album: boolean) => invoke<number | null>('stop_after', { album }),
  cancelStopAfter: () => invoke<null>('cancel_stop_after'),
  timers: () => invoke<TimerStatus>('timers'),
  aiOverview: () => invoke<AiOverview>('ai_overview'),
  setAiSettings: (settings: AiSettings) => invoke<AiOverview>('set_ai_settings', { settings }),
  /// Stores a key in the system keychain (null removes it). Never kept in settings or logs.
  setAiKey: (provider: AiProvider, key: string | null) =>
    invoke<AiOverview>('set_ai_key', { provider, key }),
  aiLog: () => invoke<AiLogEntry[]>('ai_log'),
  clearAiLog: () => invoke<null>('clear_ai_log'),
  clearAiCache: () => invoke<null>('clear_ai_cache'),
  aiEstimate: (feature: AiFeature, requests: number) =>
    invoke<AiEstimate>('ai_estimate', { feature, requests }),
  aiCheck: (feature: AiFeature, provider: ProviderSettings) =>
    invoke<CapabilityReport>('ai_check', { feature, provider }),
  /// Android: listens once with the system's speech recogniser (on the device where it can).
  /// Elsewhere it fails: the voice sheet offers typing instead.
  listen: () =>
    invoke<{
      text: string | null;
      alternatives?: string[];
      error?: string | null;
      onDevice?: boolean;
    }>('voice_listen'),
  stopListening: () => invoke<null>('voice_stop_listening'),
  /// Android: says a reply aloud; resolves once it has been said.
  speak: (text: string) => invoke<null>('voice_speak', { text }),
  stopSpeaking: () => invoke<null>('voice_stop_speaking'),
  /// Android: the on-device wake word on or off (asks for the microphone first).
  voiceWake: (on: boolean) => invoke<null>('voice_wake', { on }),
  voiceWakeResume: () => invoke<null>('voice_wake_resume'),
  /** Android: whether holding the power button opened Cadenza (asking clears it). */
  voiceTakeAssist: () => invoke<boolean>('voice_take_assist'),
  /** Android: whether Cadenza is the phone's digital assistant app. */
  assistantStatus: () => invoke<boolean>('assistant_status'),
  openAssistantSettings: () => invoke<null>('open_assistant_settings'),
  /** Android: the last power-button presses, step by step (for when it doesn't work). */
  assistantLog: () => invoke<string[]>('assistant_log'),
  assistantNote: (step: string) => invoke<null>('assistant_note', { step }),
  /// Android: to the background (back from Home); nothing elsewhere.
  toBackground: () => invoke<null>('to_background'),
};

export function onApiEvent(handler: (e: ApiEvent) => void): Promise<UnlistenFn> {
  return listen<ApiEvent>('cadenza://event', (msg) => handler(msg.payload));
}

/// Android has no separate windows: no mini player, no tray.
export const isAndroid = /Android/.test(navigator.userAgent);

/// Windows: no DSD to the device (WASAPI has no DSD path), so no DoP option.
export const isWindows = /Windows/.test(navigator.userAgent);

/// A system-wide shortcut was pressed: the action's id.
export function onGlobalShortcut(handler: (action: string) => void): Promise<UnlistenFn> {
  return listen<string>('cadenza://global-shortcut', (msg) => handler(msg.payload));
}

/// Saved themes changed (saved, imported or deleted in any window).
export function onThemesChanged(handler: () => void): Promise<UnlistenFn> {
  return listen('cadenza://themes', () => handler());
}

/// Appearance changes, from whichever window made them.
export function onAppearance(handler: (a: Appearance) => void): Promise<UnlistenFn> {
  return listen<Appearance>('cadenza://appearance', (msg) => handler(msg.payload));
}

/// Artwork thumbnail URL served by the shell's `cadenza` scheme. Webviews that cannot load
/// custom schemes directly (Android, Windows) reach them as http://<scheme>.localhost.
/// Thumbnail sizes, in device pixels. Requests snap up to one of these, so the core's cache
/// holds a few sizes per album instead of one for every card width (each new size is made on
/// first request, which shows as a stutter while scrolling).
const ART_SIZES = [64, 128, 192, 256, 384, 512, 768, 1024];

export function artSize(size: number, ratio = globalThis.devicePixelRatio || 1): number {
  const px = Math.ceil(size * ratio);
  return ART_SIZES.find((s) => s >= px) ?? Math.min(px, 2048);
}

export function artUrl(hash: string, size: number): string {
  const px = artSize(size);
  const base = /Android|Windows/.test(navigator.userAgent)
    ? 'http://cadenza.localhost'
    : 'cadenza://localhost';
  return `${base}/art/${hash}?s=${px}`;
}
