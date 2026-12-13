// Mirrors of the Rust types the shell sends (serde camelCase). Keep in step with cadenza-api.

export type SongSort =
  'title' | 'artist' | 'album' | 'year' | 'duration' | 'added' | 'genre' | 'plays';
export type AlbumSort = 'artist' | 'title' | 'year' | 'added';
export type Quality = 'lossy' | 'lossless' | 'hires' | 'dsd';

export interface TrackRow {
  id: number;
  uid: string;
  title: string;
  artist: string;
  album: string;
  albumartist: string;
  albumId: number | null;
  durationMs: number;
  trackNo: number | null;
  discNo: number | null;
  year: number | null;
  genre: string;
  codec: string;
  sampleRate: number;
  bitDepth: number | null;
  dsdRate: number | null;
  bitrate: number;
  quality: Quality;
  artHash: string | null;
  favourite: boolean;
  playCount: number;
}

export interface AlbumRow {
  id: number;
  title: string;
  albumartist: string;
  year: number | null;
  genre: string | null;
  trackCount: number;
  durationMs: number;
  quality: Quality | null;
  artHash: string | null;
  compilation: boolean;
  addedAt: number;
}

export interface ReleaseSection {
  kind: 'albums' | 'eps' | 'singles' | 'live' | 'compilations' | 'soundtracks' | 'other';
  albums: AlbumRow[];
}

export interface ArtistPage {
  name: string;
  artHash: string | null;
  /// Where a chosen picture came from; null when it's the latest cover.
  artSource: 'online' | 'cover' | 'file' | null;
  topSongs: TrackRow[];
  sections: ReleaseSection[];
  appearsOn: AlbumRow[];
}

export interface Home {
  recentlyPlayed: AlbumRow[];
  recentlyAdded: AlbumRow[];
  mostPlayed: AlbumRow[];
}

/// A Rediscover mix: songs picked for the day from the owner's library and listening.
/// Where a letter of the A–Z index starts in a sorted list.
export interface LetterStart {
  letter: string;
  index: number;
}

export interface Playlist {
  id: number;
  name: string;
  /// Songs that are in the library (ones gone aren't counted).
  trackCount: number;
  durationMs: number;
  /// Up to four artworks, in playlist order, for its cover.
  art: string[];
  updatedAt: number;
}

export interface PlaylistItem {
  /// The item, not the song: a song can be in a playlist twice.
  itemId: number;
  track: TrackRow;
}

export interface PlaylistDetail {
  playlist: Playlist;
  items: PlaylistItem[];
}

export interface Rediscover {
  albumOfTheDay: AlbumRow | null;
  /// Albums added a while ago and never played: a new set each week.
  unplayed: AlbumRow[];
}

export interface AlbumDetail {
  album: AlbumRow;
  date: string | null;
  label: string | null;
  discCount: number;
  tracks: TrackRow[];
  otherVersions: AlbumRow[];
}

export interface BrowseItem {
  /** Empty for albums without a genre. */
  name: string;
  albumCount: number;
}

export interface Browse {
  genres: BrowseItem[];
  artists: BrowseItem[];
  albums: AlbumRow[];
}

export interface ArtistRow {
  name: string;
  albumCount: number;
  artHash: string | null;
}

export interface SearchResults {
  songs: TrackRow[];
  songCount: number;
  songCountCapped: boolean;
  albums: AlbumRow[];
  artists: ArtistRow[];
}

export interface SavedSearch {
  id: number;
  name: string;
  query: string;
}

export interface Root {
  id: number;
  path: string;
}

export interface LibraryStats {
  tracks: number;
  albums: number;
  artists: number;
  durationMs: number;
}

export interface ScanProgress {
  phase: 'walking' | 'reading' | 'writing' | 'done';
  found: number;
  toRead: number;
  read: number;
}

export interface ScanReport {
  added: number;
  updated: number;
  moved: number;
  missing: number;
  unchanged: number;
  failed: number;
  errors: [string, string][];
  elapsedMs: number;
}

export interface ScanStatus {
  running: boolean;
  progress: ScanProgress | null;
  lastReport: ScanReport | null;
}

export type Status = 'stopped' | 'playing' | 'paused';
export type Repeat = 'off' | 'all' | 'one';

export interface StreamInfo {
  codec: string;
  lossless: boolean;
  sampleRate: number;
  bits: number | null;
  float: boolean;
  dsdRate: number | null;
  channels: number;
  output: string;
  outputRate: number;
  outputChannels: number;
  outputFormat: DeviceFormat;
  /** The output reaches the device directly, without the OS mixer. */
  exclusive: boolean;
  resampled: boolean;
  /** The device receives exactly the file's samples. */
  bitPerfect: boolean;
  /** DSP stages running on this stream, in order. */
  dsp: string[];
  /** ReplayGain applied to this track, in dB. */
  replayGainDb: number | null;
}

export type DeviceFormat =
  | { kind: 'float' }
  | { kind: 'int'; bits: number }
  /** DSD over PCM in a container with this many significant bits. */
  | { kind: 'dop'; bits: number }
  /** Native DSD: bytes per word. */
  | { kind: 'dsd'; bytes: number; bigEndian: boolean };

export interface PlayerState {
  status: Status;
  queueLength: number;
  queueVersion: number;
  index: number | null;
  trackId: number | null;
  positionMs: number;
  durationMs: number;
  volume: number;
  repeat: Repeat;
  shuffle: boolean;
  stream: StreamInfo | null;
  /** A Cast device plays instead of this device (`volume` is then the device's). */
  casting: boolean;
}

export type PlayerEvent =
  | ({ type: 'state' } & PlayerState)
  | { type: 'position'; trackId: number; positionMs: number }
  | { type: 'trackFinished'; trackId: number; playedMs: number; completed: boolean }
  | { type: 'error'; trackId: number | null; message: string };

export type ApiEvent =
  | { kind: 'player'; event: PlayerEvent }
  | { kind: 'scanProgress'; progress: ScanProgress }
  | { kind: 'scanFinished'; report: ScanReport }
  | { kind: 'remote'; from: string; action: RemoteAction }
  | { kind: 'libraryChanged' }
  | { kind: 'loudness'; status: LoudnessStatus }
  | { kind: 'features'; status: FeatureStatus }
  | { kind: 'mixesChanged' }
  | { kind: 'editProgress'; status: EditStatus }
  | { kind: 'editFinished'; report: EditReport }
  | { kind: 'sync'; status: SyncStatus }
  | { kind: 'cast'; status: CastStatus }
  | { kind: 'timers'; status: TimerStatus }
  | { kind: 'repairProgress'; status: IdentifyStatus };

/** A Chromecast, Google TV, Nest speaker or other Cast device on the network. */
export interface CastDevice {
  id: string;
  name: string;
  /** e.g. "Chromecast", "Google Nest Mini" (may be empty). */
  model: string;
}

export interface CastStatus {
  devices: CastDevice[];
  searching: boolean;
  connecting: CastDevice | null;
  connected: CastDevice | null;
  /** Why the last connection failed or ended. */
  error: string | null;
  /** How the search is going (addresses, replies heard), shown when nothing turns up. */
  details: string[];
}

export interface SyncSettings {
  deviceName: string;
  /** Let devices that don't have this device's songs copy them from it. */
  shareAudio: boolean;
  /** Copy songs this device doesn't have from devices that share them. */
  downloadAudio: boolean;
  paused: boolean;
  /** Devices' addresses typed in, for networks where devices can't find each other. */
  addresses: string[];
  /** Share AI and AcoustID keys with other devices that share theirs (over the device link). */
  shareKeys: boolean;
}

export interface SyncDevice {
  id: string;
  name: string;
  platform: string;
  lastPushMs: number;
  thisDevice: boolean;
  /** Reached in the last round. */
  online: boolean;
}

/** Another Cadenza on this network. */
export interface NearbyDevice {
  id: string;
  name: string;
  platform: string;
  address: string;
  /** Syncs with this device already. */
  paired: boolean;
  /** Syncing (here or elsewhere), so this device can join it. */
  syncing: boolean;
}

export interface SyncTransfer {
  direction: 'upload' | 'download';
  name: string;
  done: number;
  total: number;
  remaining: number;
}

export interface SyncStatus {
  settings: SyncSettings;
  deviceId: string | null;
  /** In a library, syncing with the devices paired into it. */
  paired: boolean;
  /** The code another device types to join; shown on every device in the library. */
  pairingCode: string | null;
  /** Where this device can be reached, for typing into another. */
  addresses: string[];
  port: number;
  syncing: boolean;
  lastSyncMs: number | null;
  error: string | null;
  /** Changes made here that no other device has copied yet. */
  pending: number;
  devices: SyncDevice[];
  conflicts: number;
  transfer: SyncTransfer | null;
  problems: string[];
  /** What other devices were last playing, newest first. */
  handoffs: Handoff[];
}

export interface Handoff {
  deviceId: string;
  deviceName: string;
  atMs: number;
  title: string;
  artist: string;
  positionMs: number;
  /** Songs in that queue, and how many of them this device has. */
  songs: number;
  here: number;
}

export interface SyncConflict {
  audioHash: string;
  title: string | null;
  artist: string | null;
  /** A tag field, or "favourite" or "trash". */
  field: string;
  kept: string[];
  keptDevice: string;
  keptAtMs: number;
  lost: string[];
  lostDevice: string;
  lostAtMs: number;
}

export interface TrashItem {
  id: number;
  audioHash: string;
  title: string;
  artist: string;
  album: string;
  originalPath: string;
  /** Seconds since the Unix epoch. */
  trashedAt: number;
}

/** Field values by canonical name ("title", "performer:violin", "custom:NAME"). */
export type Fields = Record<string, string[]>;

export interface TrackTags {
  trackId: number;
  path: string;
  format: string;
  fields: Fields;
  pictures: PictureInfo[];
  /** Text stored in a legacy encoding: values equal to `stored` read correctly as `decoded`. */
  legacy: { stored: string; decoded: string; encoding: string }[];
  /** Why this song's tags can't be changed, if so. */
  readOnly: string | null;
}

export interface PictureInfo {
  pictureType: number;
  mime: string;
  description: string;
  bytes: number;
  /** In the artwork cache; null for a damaged image. */
  hash: string | null;
  width: number;
  height: number;
}

export interface PictureRef {
  pictureType: number;
  hash: string;
  description: string;
}

export type PictureEdit =
  | { kind: 'replace'; pictures: PictureRef[] }
  | { kind: 'setFront'; hash: string }
  | { kind: 'removeAll' };

export interface StoredArt {
  hash: string;
  mime: string;
  width: number;
  height: number;
  bytes: number;
}

export interface RenamePlan {
  trackId: number;
  from: string;
  to: string;
  /** Only "move" entries are moved. */
  status: 'move' | 'same' | 'conflict' | 'error';
  note: string | null;
}

export interface TrackEdit {
  trackId: number;
  fields: Fields;
  pictures?: PictureEdit;
}

export interface EditStatus {
  running: boolean;
  batch: number | null;
  done: number;
  total: number;
}

export interface EditReport {
  batch: number;
  written: number;
  failed: { trackId: number; path: string; error: string }[];
  cancelled: boolean;
}

export interface EditBatch {
  id: number;
  at: number;
  description: string;
  tracks: number;
  written: number;
  failed: number;
  undoOf: number | null;
  undone: boolean;
  finished: boolean;
}

export interface BuildInfo {
  name: string;
  version: string;
  targetOs: string;
  targetArch: string;
  debug: boolean;
}

export interface OutputDevice {
  id: string;
  name: string;
  /** Opened exclusively (bit-perfect capable) rather than through the OS mixer. */
  exclusive: boolean;
}

export interface Outputs {
  devices: OutputDevice[];
  current: string;
  /** Devices with DSD over DoP turned on. */
  dop: string[];
}

export type FilterKind = 'peak' | 'lowShelf' | 'highShelf' | 'lowPass' | 'highPass';

export interface EqBand {
  kind: FilterKind;
  freq: number;
  gainDb: number;
  q: number;
}

export type CrossfeedLevel = 'default' | 'chuMoy' | 'meier';

export interface DspSettings {
  preampDb: number;
  eqEnabled: boolean;
  eq: EqBand[];
  crossfeedEnabled: boolean;
  crossfeed: CrossfeedLevel;
  convolutionEnabled: boolean;
  convolutionPath: string | null;
  limiter: boolean;
}

export type ReplayGainMode = 'off' | 'track' | 'album' | 'auto';

export interface ReplayGainSettings {
  mode: ReplayGainMode;
  preampDb: number;
  untaggedDb: number;
  preventClipping: boolean;
}

export interface Settings {
  outputDevice: string;
  dopDevices: string[];
  dsp: Record<string, DspSettings>;
  replayGain: ReplayGainSettings;
  crossfadeS: number;
  appearance: Appearance;
  tagBackups: boolean;
  /// Album of the Day (sends a few artist names to Deezer once a day).
  discover?: boolean;
}

/// A picture Deezer has for an artist.
export interface ArtistPhoto {
  name: string;
  fans: number;
  albums: number;
  exact: boolean;
  /// A small data: URL.
  preview: string;
  url: string;
}

export interface DailyAlbum {
  day: string;
  albumId: number;
  title: string;
  artist: string;
  artistId: number;
  year: number | null;
  link: string;
  coverUrl: string;
  because: string[];
  recent: boolean;
  via: string | null;
  reason: string;
  coverHash: string | null;
  attempt: number;
}

export type Theme = 'auto' | 'light' | 'dark';

export interface Appearance {
  theme: Theme;
  reduceMotion: boolean;
  reduceTransparency: boolean;
  /** Glass lens and tilt light; null: on for desktops, off for phones. */
  fullGlass?: boolean | null;
  /// The look settings (theme/look.ts `Look`); normalised by the UI.
  look: unknown;
}

/// A theme file as the core stores it.
export interface SavedTheme {
  id: string;
  theme: {
    format: 'cadenza-theme';
    version: 1;
    name: string;
    scheme: 'light' | 'dark';
    tokens: Record<string, string>;
  };
}

export interface LoudnessStatus {
  running: boolean;
  done: number;
  total: number;
}

export interface ImportedEq {
  preampDb: number;
  bands: EqBand[];
}

export interface LyricLine {
  /** Start in ms; null when the lyrics are not synced. */
  timeMs: number | null;
  text: string;
}

export interface Lyrics {
  synced: boolean;
  lines: LyricLine[];
  source: 'file' | 'embedded';
}

/** Where a queue came from, for the listens auto mixes learn from. */
export interface PlaySource {
  kind: 'album' | 'playlist' | 'mix' | 'shuffle' | 'queue';
  id: string | null;
}

export interface FeatureStatus {
  running: boolean;
  done: number;
  total: number;
}

/** A track's audio features (docs/AUTO_MIXES.md). */
export interface Features {
  audioHash: string;
  bpm: number | null;
  bpmConf: number | null;
  bpmSource: 'tag' | 'analysis' | null;
  tempoSteady: boolean | null;
  key: string | null;
  keyConf: number | null;
  keySource: 'tag' | 'analysis' | null;
  loudnessLufs: number | null;
  lra: number | null;
  onsetRate: number | null;
  brightness: number | null;
  energy: number | null;
  colourFamily: string | null;
  colourShare: number | null;
  colourL: number | null;
  colourC: number | null;
  colourH: number | null;
  originalYear: number | null;
  originalDate: string | null;
  broken: boolean;
}

export interface ImportReport {
  read: number;
  matched: number;
  added: number;
  unmatched: string[];
}

export type MixGroup = 'theme' | 'tempoEnergy' | 'timeOfDay' | 'history' | 'rediscover';

export type MixSchedule =
  | { kind: 'daily'; hour: number }
  | { kind: 'weekly'; weekday: number; hour: number }
  | { kind: 'monthly' }
  | { kind: 'window'; start: number; end: number; leadMin: number }
  | { kind: 'onDemand' };

export interface ParamDef {
  key: string;
  label: string;
  kind:
    | { type: 'number'; min: number; max: number; step: number }
    | { type: 'bool' }
    | { type: 'choice'; options: [string, string][] }
    | { type: 'text' };
  default: unknown;
}

export interface EditionSummary {
  id: number;
  mixId: string;
  period: string;
  title: string;
  subtitle: string;
  header: string | null;
  tint: string | null;
  topic: string | null;
  stillLearning: boolean;
  params: string;
  art: string[];
  durationMs: number;
  trackCount: number;
  /** Ms since the epoch. */
  createdAt: number;
  pinned: boolean;
}

export interface MixInfo {
  id: string;
  name: string;
  description: string;
  group: MixGroup;
  enabled: boolean;
  schedule: MixSchedule;
  params: ParamDef[];
  values: Record<string, unknown> | null;
  onHome: boolean;
  /** Newest first; the first is current. */
  editions: EditionSummary[];
  hidden: string | null;
}

export interface EditionTrack {
  pos: number;
  audioHash: string;
  reason: string;
  track: TrackRow | null;
}

export interface EditionDetail {
  edition: EditionSummary;
  tracks: EditionTrack[];
}

export interface Exclusion {
  kind: 'track' | 'artist' | 'album' | 'genre';
  value: string;
  scope: 'mixes' | 'shuffle';
  label: string;
}

export interface MixSettings {
  disabled: string[];
  config: Record<string, unknown> | null;
  params: Record<string, Record<string, unknown>>;
}

// ---- Voice (docs/VOICE_AND_REPAIR.md) ----

export type VoiceAction =
  | 'play'
  | 'shuffle_play'
  | 'pause'
  | 'resume'
  | 'next'
  | 'previous'
  | 'set_volume'
  | 'volume_up'
  | 'volume_down'
  | 'mute'
  | 'shuffle_on'
  | 'shuffle_off'
  | 'repeat_off'
  | 'repeat_all'
  | 'repeat_one'
  | 'favourite'
  | 'unfavourite'
  | 'rate'
  | 'play_next'
  | 'play_later'
  | 'stop_after_track'
  | 'stop_after_album'
  | 'sleep'
  | 'cancel_sleep'
  | 'whats_playing'
  | 'question'
  | 'add_to_playlist'
  | 'never_in_mixes'
  | 'start_mix'
  | 'steady_tempo'
  | 'common_thread'
  | 'play_on_device'
  | 'pause_device'
  | 'resume_device'
  | 'continue_here'
  | 'open_repair'
  | 'clarify'
  | 'unsupported';

export type VoiceKind =
  | 'album'
  | 'artist'
  | 'track'
  | 'playlist'
  | 'mix'
  | 'genre'
  | 'decade'
  | 'mood'
  | 'current_track'
  | 'current_album'
  | 'current_artist'
  | 'search'
  | 'history'
  | 'device';

/** One command; fields that don't apply are null. */
export interface VoiceIntent {
  action: VoiceAction | null;
  kind: VoiceKind | null;
  name: string | null;
  artist: string | null;
  candidate: number | null;
  number: number | null;
  minutes: number | null;
  device: string | null;
  playlist: string | null;
  mix: string | null;
  question: string | null;
  since_days: number | null;
  until_days: number | null;
  colour: string | null;
  decade: number | null;
  /** "chill", "upbeat"…, for "some chill music" (with `name` the genre, if said). */
  mood?: string | null;
  ask: string | null;
}

export interface VoiceChoice {
  kind: VoiceKind;
  id: string;
  label: string;
  detail?: string | null;
}

export type VoiceField = 'target' | 'playlist' | 'mix' | 'device';

export interface VoiceResolved {
  intent: VoiceIntent;
  target: VoiceChoice | null;
  playlist: VoiceChoice | null;
  mix: VoiceChoice | null;
  device: VoiceChoice | null;
  say: string;
}

export type VoiceOutcome =
  | ({ kind: 'run' } & VoiceResolved)
  | {
      kind: 'choose';
      intent: VoiceIntent;
      field: VoiceField;
      options: VoiceChoice[];
      prompt: string;
    }
  | { kind: 'ask'; question: string }
  | { kind: 'notFound'; message: string }
  | { kind: 'needsAi' }
  | { kind: 'unsupported'; message: string };

export interface VoiceResult {
  transcript: string;
  outcome: VoiceOutcome;
  via: 'grammar' | 'ai' | 'picker';
  /** A spoken answer, or why the AI path wasn't used. */
  answer: string | null;
  /** The songs the target stands for, in play order. */
  trackIds: number[];
}

export interface VoiceAlias {
  kind: VoiceKind;
  id: string;
  alias: string;
}

export interface VoiceSettings {
  aliases: VoiceAlias[];
  speakReplies: boolean;
  wakeWord: boolean;
}

export interface TimerStatus {
  sleepAtMs: number | null;
  stopAfterTrack: number | null;
}

// ---- AI layer ----

export type AiProvider = 'anthropic' | 'open-ai' | 'gemini' | 'open-ai-compatible' | 'ollama';
export type AiFeature = 'voice' | 'repair';
export type AiMode = 'off' | 'local' | 'cloud';

export interface ProviderSettings {
  kind: AiProvider;
  model: string;
  base_url?: string | null;
}

export interface FeatureAi {
  mode: AiMode;
  cloud: ProviderSettings | null;
  local: ProviderSettings | null;
}

export interface AiSettings {
  voice: FeatureAi;
  repair: FeatureAi;
  /** Overrides of AiConfig's numbers, by field name. */
  config: Record<string, unknown> | null;
  syncKeys: boolean;
}

export type AiRoute =
  | { kind: 'none'; reason: string }
  | { kind: 'provider'; settings: ProviderSettings; local: boolean };

export interface AiOverview {
  settings: AiSettings;
  voiceRoute: AiRoute;
  repairRoute: AiRoute;
  keys: AiProvider[];
  keyStorage: string;
  spentThisMonth: number;
  budget: number;
  config: Record<string, unknown>;
  suggested: [AiProvider, string][];
  whatIsSent: string[];
}

export interface AiLogEntry {
  at: number;
  feature: AiFeature;
  provider: AiProvider;
  model: string;
  host: string;
  local: boolean;
  summary: string;
  sent: string;
  inputTokens: number;
  outputTokens: number;
  costUsd: number;
  ok: boolean;
  error: string | null;
  cached: boolean;
}

export interface AiEstimate {
  costUsd: number;
  spentUsd: number;
  budgetUsd: number;
  withinBudget: boolean;
  priceKnown: boolean;
  local: boolean;
}

export interface ProbeResult {
  name: string;
  neededFor: string;
  ok: boolean;
  detail: string;
  millis: number;
}

export interface CapabilityReport {
  provider: string;
  model: string;
  results: ProbeResult[];
  ok: boolean;
  summary: string;
}

// ---- Library Repair ----

export type RepairConfidence = 'low' | 'medium' | 'high';

export type RepairCheck =
  | 'mojibake'
  | 'titleTrackNumber'
  | 'missingAlbumArtist'
  | 'inconsistentAlbumArtist'
  | 'featuredAlbumArtist'
  | 'missingTrackNumber'
  | 'missingTrackTotal'
  | 'duplicateTrackNumbers'
  | 'conflictingReleaseIds'
  | 'splitAlbum'
  | 'artistVariant'
  | 'compilationFlag'
  | 'genre'
  | 'missingArtwork'
  | 'smallArtwork'
  | 'differentArtwork'
  | 'identified'
  | 'textCleanup'
  | 'versionInfo'
  | 'originalYear'
  | 'sortName'
  | 'workMovement'
  | 'composerVariant';

export type RepairSource =
  | { kind: 'tag'; field: string }
  | { kind: 'encoding' }
  | { kind: 'fileName' }
  | { kind: 'library' }
  | { kind: 'styleGuide' }
  | { kind: 'musicBrainz'; release: string }
  | { kind: 'acoustId'; id: string }
  | { kind: 'coverArtArchive'; release: string }
  | { kind: 'reformatted'; field: string; model: string }
  | { kind: 'aiGenre'; model: string };

export interface RepairChange {
  trackId: number;
  field: string;
  before: string[];
  after: string[];
}

export interface RepairFinding {
  albumId: number;
  check: RepairCheck;
  confidence: RepairConfidence;
  source: RepairSource;
  reason: string;
  changes: RepairChange[];
  tracks: number[];
}

export interface RepairReport {
  madeAt: number;
  albums: number;
  tracks: number;
  findings: RepairFinding[];
  albumTitles: Record<string, string>;
  applied: number[];
  identified: number[];
  tidied: number[];
  /** Albums whose genre the AI has been asked about. */
  genresChecked: number[];
  /** What became of each applied finding, by its index (read back from the files). */
  outcomes: Record<string, RepairOutcome>;
}

/** An applied finding: being written, or what the files hold once written. */
export interface RepairOutcome {
  /** approved: waiting for the current write to finish; dismissed: turned down. */
  state: 'approved' | 'dismissed' | 'writing' | 'applied' | 'partly' | 'notApplied';
  batch: number;
  /** Songs now holding the new values, of those it changes. */
  done: number;
  total: number;
  /** Why a song didn't take: what its file holds instead, or why it can't be written. */
  note: string | null;
}

export interface IdentifyStatus {
  /** What's running: MusicBrainz lookups, or the AI tidying text or checking genres. */
  task: 'lookup' | 'tidy' | 'genres' | '';
  running: boolean;
  done: number;
  total: number;
  etaSecs: number;
  matched: number;
  close: number;
  /** Of `matched`, albums where the AI chose between close releases. */
  aiChose: number;
  error: string | null;
}

export interface RepairStyle {
  variousArtists: string;
  fillAlbumArtist: boolean;
  joinSplitAlbums: boolean;
  genres: string[];
  genreMap: Record<string, string>;
  /** Proposed genres name the specific genre ("Industrial Metal"), not the family ("Metal"). */
  specificGenres: boolean;
  minArtworkPx: number;
  preferThe: boolean;
  featuredInTitle: boolean;
  versionInTitle: boolean;
  originalYear: boolean;
  sortThe: boolean;
  classicalWorks: boolean;
  movementTitles: boolean;
  titleCase: boolean;
  caseExceptions: string[];
}

export interface RepairSettings {
  style: RepairStyle;
  /** Sure fixes are written as soon as they're found. */
  applySure: boolean;
  online: boolean;
  contact: string;
  /** Identify songs by their sound: fingerprints looked up on AcoustID (needs a key). */
  fingerprints: boolean;
  /** Check new albums after each scan; those with findings wait in the inbox. */
  checkImports: boolean;
}

export interface InboxAlbum {
  id: number;
  title: string;
  fixes: number;
  flags: number;
}

export interface RepairInbox {
  since: number;
  albums: InboxAlbum[];
}

/** What another device asked this one to do. */
export type RemoteAction =
  | { kind: 'play'; trackIds: number[]; index: number; positionMs: number }
  | { kind: 'pause' }
  | { kind: 'resume' };
