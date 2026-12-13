//! Tauri shell: wires `cadenza-api` to the webview. No playback or library logic lives here.
//!
//! Commands that touch the database run off the main thread (`async`), events are pushed to the
//! UI as `cadenza://event`, and artwork is served by the `cadenza` URI scheme from the
//! thumbnail cache: `cadenza://localhost/art/<hash>?s=<px>`.

use std::path::PathBuf;
use std::sync::Arc;

use cadenza_api::{
    AlbumDetail, AlbumRow, AlbumSort, ApiEvent, Appearance, ArtistPage, ArtistRow, Browse,
    BuildInfo, Cadenza, CastStatus, DspSettings, EditBatch, EditChange, EditStatus, EqBand, Home,
    ImportedEq, LetterStart, LibraryStats, LoudnessStatus, Lyrics, NearbyDevice, Outputs,
    PlaySource, PlayerState, Playlist, PlaylistDetail, Rediscover, RenamePlan, Repeat,
    ReplayGainSettings, Root, SavedSearch, SavedTheme, ScanStatus, SearchResults, Settings,
    SongSort, StoredArt, SyncConflict, SyncSettings, SyncStatus, TrackEdit, TrackRow, TrackTags,
    TrashItem,
};
use tauri::http::{Response, StatusCode, header};
use tauri::{AppHandle, Emitter, Manager, State};

#[cfg(target_os = "android")]
mod android;
#[cfg(desktop)]
mod desktop;
#[cfg(any(target_os = "linux", windows))]
mod hotkeys;
#[cfg(any(target_os = "linux", windows))]
mod mpris;

type App<'a> = State<'a, Arc<Cadenza>>;
type Res<T> = Result<T, String>;

fn e<E: std::fmt::Display>(err: E) -> String {
    err.to_string()
}

/// Whether the core is open. On Android the page starts before `setup` has finished opening the
/// library, so the UI waits for this before calling anything else.
#[tauri::command]
fn ready(app: AppHandle) -> bool {
    app.try_state::<Arc<Cadenza>>().is_some()
}

#[tauri::command]
fn build_info() -> BuildInfo {
    cadenza_api::build_info()
}

/// Registers system-wide shortcuts: (action id, key combination) pairs.
#[cfg(any(target_os = "linux", windows))]
#[tauri::command]
fn set_global_shortcuts(
    handle: AppHandle,
    bindings: Vec<(String, String)>,
) -> hotkeys::HotkeyResult {
    hotkeys::set(&handle, bindings)
}

#[cfg(not(any(target_os = "linux", windows)))]
#[tauri::command]
fn set_global_shortcuts(_bindings: Vec<(String, String)>) -> Res<()> {
    Err("System-wide shortcuts aren't available on this platform".into())
}

/// `cadenza --safe-mode`: start without the owner's custom CSS, to undo CSS that hides the way
/// back to Settings.
#[tauri::command]
fn safe_mode() -> bool {
    std::env::args().any(|a| a == "--safe-mode")
}

#[tauri::command(async)]
fn roots(app: App<'_>) -> Res<Vec<Root>> {
    app.roots().map_err(e)
}

#[tauri::command(async)]
fn add_root(app: App<'_>, path: String) -> Res<Root> {
    app.add_root(std::path::Path::new(&path)).map_err(e)
}

#[tauri::command(async)]
fn remove_root(app: App<'_>, id: i64) -> Res<()> {
    app.remove_root(id).map_err(e)
}

#[tauri::command]
fn rescan(app: App<'_>) {
    app.rescan();
}

#[tauri::command]
fn scan_status(app: App<'_>) -> ScanStatus {
    app.scan_status()
}

#[tauri::command(async)]
fn stats(app: App<'_>) -> Res<LibraryStats> {
    app.stats().map_err(e)
}

#[tauri::command(async)]
fn songs(app: App<'_>, sort: SongSort, desc: bool, offset: i64, limit: i64) -> Res<Vec<TrackRow>> {
    app.songs(sort, desc, offset, limit).map_err(e)
}

#[tauri::command(async)]
fn albums(app: App<'_>, sort: AlbumSort, offset: i64, limit: i64) -> Res<Vec<AlbumRow>> {
    app.albums(sort, offset, limit).map_err(e)
}

#[tauri::command(async)]
fn album(app: App<'_>, id: i64) -> Res<AlbumDetail> {
    app.album(id).map_err(e)
}

#[tauri::command(async)]
fn artists(app: App<'_>) -> Res<Vec<ArtistRow>> {
    app.artists().map_err(e)
}

#[tauri::command(async)]
fn browse(app: App<'_>, genre: Option<String>, artist: Option<String>) -> Res<Browse> {
    app.browse(genre.as_deref(), artist.as_deref()).map_err(e)
}

#[tauri::command(async)]
fn artist_albums(app: App<'_>, name: String) -> Res<Vec<AlbumRow>> {
    app.artist_albums(&name).map_err(e)
}

#[tauri::command(async)]
fn search(app: App<'_>, query: String, limit: i64) -> Res<SearchResults> {
    app.search(&query, limit).map_err(e)
}

#[tauri::command(async)]
fn saved_searches(app: App<'_>) -> Res<Vec<SavedSearch>> {
    app.saved_searches().map_err(e)
}

#[tauri::command(async)]
fn save_search(app: App<'_>, name: String, query: String) -> Res<SavedSearch> {
    app.save_search(&name, &query).map_err(e)
}

#[tauri::command(async)]
fn delete_saved_search(app: App<'_>, id: i64) -> Res<()> {
    app.delete_saved_search(id).map_err(e)
}

#[tauri::command(async)]
fn play_tracks(
    app: App<'_>,
    ids: Vec<i64>,
    start: usize,
    shuffle: bool,
    source: Option<PlaySource>,
) -> Res<()> {
    app.play_tracks_from(&ids, start, shuffle, source.unwrap_or_default())
        .map_err(e)
}

#[tauri::command(async)]
fn mixes(app: App<'_>) -> Res<Vec<cadenza_api::MixInfo>> {
    app.mixes().map_err(e)
}

#[tauri::command(async)]
fn mix_edition(app: App<'_>, id: i64) -> Res<cadenza_api::EditionDetail> {
    app.mix_edition(id).map_err(e)
}

#[tauri::command(async)]
fn make_mix(app: App<'_>, mix_id: String, params: Option<serde_json::Value>) -> Res<i64> {
    app.make_mix(&mix_id, params).map_err(e)
}

#[tauri::command(async)]
fn pin_edition(app: App<'_>, id: i64, pinned: bool) -> Res<()> {
    app.pin_edition(id, pinned).map_err(e)
}

#[tauri::command(async)]
fn save_edition_copy(app: App<'_>, id: i64, name: String) -> Res<Playlist> {
    app.save_edition_copy(id, &name).map_err(e)
}

#[tauri::command(async)]
fn remove_from_edition(app: App<'_>, id: i64, pos: i64) -> Res<()> {
    app.remove_from_edition(id, pos).map_err(e)
}

#[tauri::command(async)]
fn never_in_mix(app: App<'_>, mix_id: String, track_id: i64, never: bool) -> Res<()> {
    app.never_in_mix(&mix_id, track_id, never).map_err(e)
}

#[tauri::command(async)]
fn exclusions(app: App<'_>) -> Res<Vec<cadenza_api::Exclusion>> {
    app.exclusions().map_err(e)
}

#[tauri::command(async)]
fn set_exclusion(app: App<'_>, exclusion: cadenza_api::Exclusion, on: bool) -> Res<()> {
    app.set_exclusion(exclusion, on).map_err(e)
}

#[tauri::command(async)]
fn common_threads(app: App<'_>, track_id: i64) -> Res<Vec<(String, String)>> {
    app.common_threads(track_id).map_err(e)
}

#[tauri::command]
fn mix_settings(app: App<'_>) -> cadenza_api::MixSettings {
    app.mix_settings()
}

#[tauri::command(async)]
fn set_mix_settings(app: App<'_>, mixes: cadenza_api::MixSettings) -> Res<()> {
    app.set_mix_settings(mixes).map_err(e)
}

#[tauri::command(async)]
fn repair_scan(app: App<'_>, album_ids: Option<Vec<i64>>) -> Res<cadenza_api::RepairReport> {
    app.repair_scan(album_ids).map_err(e)
}

#[tauri::command]
fn repair_report(app: App<'_>) -> Option<cadenza_api::RepairReport> {
    app.repair_report()
}

#[tauri::command(async)]
fn repair_apply(app: App<'_>, made_at: u64, findings: Vec<usize>) -> Res<i64> {
    app.repair_apply(made_at, &findings).map_err(e)
}

#[tauri::command]
fn remote_play_on(app: App<'_>, device_id: String) -> Res<()> {
    app.remote_play_on(&device_id).map_err(e)
}

#[tauri::command]
fn remote_pause(app: App<'_>, device_id: String) -> Res<()> {
    app.remote_pause(&device_id).map_err(e)
}

#[tauri::command]
fn remote_resume(app: App<'_>, device_id: String) -> Res<()> {
    app.remote_resume(&device_id).map_err(e)
}

#[tauri::command]
fn set_acoustid_key(app: App<'_>, key: Option<String>) -> Res<bool> {
    app.set_acoustid_key(key.as_deref()).map_err(e)?;
    Ok(app.has_acoustid_key())
}

#[tauri::command]
fn has_acoustid_key(app: App<'_>) -> bool {
    app.has_acoustid_key()
}

#[tauri::command(async)]
fn repair_inbox(app: App<'_>) -> Res<cadenza_api::RepairInbox> {
    app.repair_inbox().map_err(e)
}

#[tauri::command(async)]
fn repair_review_inbox(app: App<'_>) -> Res<cadenza_api::RepairReport> {
    app.repair_review_inbox().map_err(e)
}

#[tauri::command(async)]
fn repair_tidy(app: App<'_>, made_at: u64) -> Res<cadenza_api::RepairReport> {
    app.repair_tidy(made_at).map_err(e)
}

#[tauri::command(async)]
fn repair_genres(app: App<'_>, made_at: u64) -> Res<cadenza_api::RepairReport> {
    app.repair_genres(made_at).map_err(e)
}

#[tauri::command(async)]
fn repair_verify(app: App<'_>, made_at: u64) -> Res<cadenza_api::RepairReport> {
    app.repair_verify(made_at).map_err(e)
}

#[tauri::command(async)]
fn artist_photo_search(app: App<'_>, name: String) -> Res<Vec<cadenza_api::ArtistPhoto>> {
    app.artist_photo_search(&name).map_err(e)
}

#[tauri::command(async)]
fn set_artist_photo(app: App<'_>, names: Vec<String>, url: String) -> Res<String> {
    app.set_artist_photo(&names, &url).map_err(e)
}

#[tauri::command(async)]
fn find_artist_photo(app: App<'_>, name: String) -> Res<bool> {
    app.find_artist_photo(&name).map_err(e)
}

#[tauri::command(async)]
fn set_artist_art(app: App<'_>, names: Vec<String>, hash: String, source: String) -> Res<()> {
    app.set_artist_art(&names, &hash, &source).map_err(e)
}

#[tauri::command(async)]
fn reset_artist_art(app: App<'_>, names: Vec<String>) -> Res<()> {
    app.reset_artist_art(&names).map_err(e)
}

#[tauri::command(async)]
fn album_of_the_day(app: App<'_>, day: String) -> Res<Option<cadenza_api::DailyAlbum>> {
    app.album_of_the_day(&day).map_err(e)
}

#[tauri::command(async)]
fn another_album(
    app: App<'_>,
    day: String,
    not_for_me: bool,
) -> Res<Option<cadenza_api::DailyAlbum>> {
    app.another_album(&day, not_for_me).map_err(e)
}

#[tauri::command(async)]
fn discover_history(app: App<'_>) -> Vec<cadenza_api::DailyAlbum> {
    app.discover_history()
}

#[tauri::command(async)]
fn set_discover(app: App<'_>, on: bool) -> Res<()> {
    app.set_discover(on).map_err(e)
}

#[tauri::command(async)]
fn repair_decide(
    app: App<'_>,
    made_at: u64,
    finding: usize,
    approve: bool,
) -> Res<cadenza_api::RepairReport> {
    app.repair_decide(made_at, finding, approve).map_err(e)
}

#[tauri::command(async)]
fn repair_undecide(app: App<'_>, made_at: u64, finding: usize) -> Res<cadenza_api::RepairReport> {
    app.repair_undecide(made_at, finding).map_err(e)
}

#[tauri::command(async)]
fn repair_undo(app: App<'_>, made_at: u64) -> Res<i64> {
    app.repair_undo(made_at).map_err(e)
}

#[tauri::command(async)]
fn repair_identify(app: App<'_>, made_at: u64) -> Res<cadenza_api::RepairReport> {
    app.repair_identify(made_at).map_err(e)
}

#[tauri::command]
fn repair_stop(app: App<'_>) {
    app.repair_stop();
}

#[tauri::command]
fn repair_status(app: App<'_>) -> cadenza_api::IdentifyStatus {
    app.repair_status()
}

#[tauri::command]
fn repair_settings(app: App<'_>) -> cadenza_api::RepairSettings {
    app.repair_settings()
}

#[tauri::command(async)]
fn set_repair_settings(app: App<'_>, repair: cadenza_api::RepairSettings) -> Res<()> {
    app.set_repair_settings(repair).map_err(e)
}

#[tauri::command(async)]
fn voice_interpret(app: App<'_>, transcript: String) -> Res<cadenza_api::VoiceResult> {
    app.voice_interpret(&transcript).map_err(e)
}

#[tauri::command(async)]
fn voice_pick(
    app: App<'_>,
    transcript: String,
    intent: cadenza_api::VoiceIntent,
    field: cadenza_api::VoiceField,
    choice: cadenza_api::VoiceChoice,
) -> Res<cadenza_api::VoiceResult> {
    app.voice_pick(&transcript, intent, field, choice)
        .map_err(e)
}

#[tauri::command]
fn voice_settings(app: App<'_>) -> cadenza_api::VoiceSettings {
    app.voice_settings()
}

#[tauri::command(async)]
fn set_voice_settings(app: App<'_>, voice: cadenza_api::VoiceSettings) -> Res<()> {
    app.set_voice_settings(voice).map_err(e)
}

#[tauri::command]
fn set_sleep_timer(app: App<'_>, minutes: Option<f64>) {
    app.set_sleep_timer(minutes);
}

#[tauri::command(async)]
fn stop_after(app: App<'_>, album: bool) -> Res<Option<i64>> {
    app.stop_after(album).map_err(e)
}

#[tauri::command]
fn cancel_stop_after(app: App<'_>) {
    app.cancel_stop_after();
}

#[tauri::command]
fn timers(app: App<'_>) -> cadenza_api::TimerStatus {
    app.timers()
}

#[tauri::command]
fn ai_overview(app: App<'_>) -> cadenza_api::AiOverview {
    app.ai_overview()
}

#[tauri::command(async)]
fn set_ai_settings(
    app: App<'_>,
    settings: cadenza_api::AiSettings,
) -> Res<cadenza_api::AiOverview> {
    app.set_ai_settings(settings).map_err(e)
}

#[tauri::command(async)]
fn set_ai_key(
    app: App<'_>,
    provider: cadenza_api::ProviderKind,
    key: Option<String>,
) -> Res<cadenza_api::AiOverview> {
    app.set_ai_key(provider, key.as_deref()).map_err(e)
}

#[tauri::command(async)]
fn ai_log(app: App<'_>) -> Vec<cadenza_api::AiLogEntry> {
    app.ai_log()
}

#[tauri::command(async)]
fn clear_ai_log(app: App<'_>) {
    app.clear_ai_log();
}

#[tauri::command(async)]
fn clear_ai_cache(app: App<'_>) {
    app.clear_ai_cache();
}

#[tauri::command]
fn ai_estimate(
    app: App<'_>,
    feature: cadenza_api::AiFeature,
    requests: u64,
) -> cadenza_api::AiEstimate {
    app.ai_estimate(feature, requests)
}

#[tauri::command(async)]
fn ai_check(
    app: App<'_>,
    feature: cadenza_api::AiFeature,
    provider: cadenza_api::ProviderSettings,
) -> cadenza_api::CapabilityReport {
    app.ai_check(feature, provider)
}

#[tauri::command(async)]
fn play_edition(app: App<'_>, id: i64, start: usize, shuffle: bool) -> Res<()> {
    app.play_edition(id, start, shuffle).map_err(e)
}

#[tauri::command]
fn set_utc_offset(app: App<'_>, minutes: i32) {
    app.set_utc_offset(minutes);
}

#[tauri::command(async)]
fn import_history(app: App<'_>, text: String) -> Res<cadenza_api::ImportReport> {
    app.import_history(&text).map_err(e)
}

#[tauri::command(async)]
fn track_features(app: App<'_>, track_id: i64) -> Res<Option<cadenza_api::Features>> {
    app.track_features(track_id).map_err(e)
}

#[tauri::command]
fn features_status(app: App<'_>) -> cadenza_api::FeatureStatus {
    app.features_status()
}

#[tauri::command(async)]
fn play_album(app: App<'_>, album_id: i64, start: usize, shuffle: bool) -> Res<()> {
    app.play_album(album_id, start, shuffle).map_err(e)
}

#[tauri::command(async)]
fn song_ids(app: App<'_>, sort: SongSort, desc: bool) -> Res<Vec<i64>> {
    app.song_ids(sort, desc).map_err(e)
}

#[tauri::command(async)]
fn play_songs(app: App<'_>, sort: SongSort, desc: bool, index: usize, shuffle: bool) -> Res<()> {
    app.play_songs(sort, desc, index, shuffle).map_err(e)
}

#[tauri::command(async)]
fn play_next(app: App<'_>, ids: Vec<i64>) -> Res<()> {
    app.play_next(&ids).map_err(e)
}

#[tauri::command(async)]
fn play_later(app: App<'_>, ids: Vec<i64>) -> Res<()> {
    app.play_later(&ids).map_err(e)
}

#[tauri::command]
fn player(app: App<'_>) -> PlayerState {
    app.player()
}

#[tauri::command(async)]
fn queue_window(app: App<'_>, offset: usize, limit: usize) -> Res<Vec<TrackRow>> {
    app.queue_window(offset, limit).map_err(e)
}

#[tauri::command(async)]
fn tracks(app: App<'_>, ids: Vec<i64>) -> Res<Vec<TrackRow>> {
    app.tracks(&ids).map_err(e)
}

#[tauri::command]
fn toggle(app: App<'_>) {
    app.toggle();
}

#[tauri::command]
fn next(app: App<'_>) {
    app.next();
}

#[tauri::command]
fn previous(app: App<'_>) {
    app.previous();
}

#[tauri::command]
fn seek(app: App<'_>, position_ms: u64) {
    app.seek(position_ms);
}

#[tauri::command]
fn set_volume(app: App<'_>, volume: f32) {
    app.set_volume(volume);
}

#[tauri::command(async)]
fn outputs(app: App<'_>) -> Outputs {
    app.outputs()
}

#[tauri::command(async)]
fn set_output(app: App<'_>, id: String) -> Res<()> {
    app.set_output(&id).map_err(e)
}

#[tauri::command]
fn cast_status(app: App<'_>) -> CastStatus {
    app.cast_status()
}

#[tauri::command(async)]
fn cast_search(app: App<'_>) -> CastStatus {
    // Android also looks with its own discovery, which hears devices some phones hide from apps.
    #[cfg(target_os = "android")]
    android::cast_search_requested();
    app.cast_search()
}

#[tauri::command(async)]
fn cast_connect(app: App<'_>, id: String) -> Res<()> {
    app.cast_connect(&id).map_err(e)
}

#[tauri::command(async)]
fn cast_disconnect(app: App<'_>) {
    app.cast_disconnect();
}

#[tauri::command(async)]
fn set_dop(app: App<'_>, id: String, on: bool) -> Res<()> {
    app.set_dop(&id, on).map_err(e)
}

#[tauri::command]
fn replay_gain(app: App<'_>) -> ReplayGainSettings {
    app.replay_gain()
}

#[tauri::command(async)]
fn set_replay_gain(app: App<'_>, settings: ReplayGainSettings) -> Res<()> {
    app.set_replay_gain(settings).map_err(e)
}

#[tauri::command]
fn settings(app: App<'_>) -> Settings {
    app.settings()
}

#[tauri::command]
fn set_visualizer(app: App<'_>, on: bool) {
    app.set_visualizer(on);
}

#[tauri::command]
fn spectrum(app: App<'_>, bands: usize) -> Vec<f32> {
    app.spectrum(bands)
}

#[tauri::command(async)]
fn set_crossfade(app: App<'_>, seconds: f64) -> Res<()> {
    app.set_crossfade(seconds).map_err(e)
}

#[tauri::command(async)]
fn track_tags(app: App<'_>, ids: Vec<i64>) -> Res<Vec<TrackTags>> {
    app.track_tags(&ids).map_err(e)
}

#[tauri::command(async)]
fn edit_tracks(app: App<'_>, edits: Vec<TrackEdit>, description: String) -> Res<i64> {
    app.edit_tracks(edits, &description).map_err(e)
}

#[tauri::command]
fn edit_status(app: App<'_>) -> EditStatus {
    app.edit_status()
}

#[tauri::command]
fn cancel_edit(app: App<'_>) {
    app.cancel_edit();
}

#[tauri::command(async)]
fn edit_history(app: App<'_>, limit: i64) -> Res<Vec<EditBatch>> {
    app.edit_history(limit).map_err(e)
}

#[tauri::command(async)]
fn edit_changes(app: App<'_>, batch: i64) -> Res<Vec<EditChange>> {
    app.edit_changes(batch).map_err(e)
}

#[tauri::command(async)]
fn undo_edit(app: App<'_>, batch: i64) -> Res<i64> {
    app.undo_edit(batch).map_err(e)
}

/// An image file into the artwork cache, for a picture edit.
#[tauri::command(async)]
fn import_artwork(app: App<'_>, path: String) -> Res<StoredArt> {
    let path = tauri_plugin_cadenza_android::local_path(&path)?;
    app.import_artwork(std::path::Path::new(&path)).map_err(e)
}

#[tauri::command(async)]
fn save_cover_to_folder(app: App<'_>, track_id: i64) -> Res<String> {
    app.save_cover_to_folder(track_id)
        .map(|p| p.display().to_string())
        .map_err(e)
}

#[tauri::command(async)]
fn preview_organise(app: App<'_>, ids: Vec<i64>, pattern: String) -> Res<Vec<RenamePlan>> {
    app.preview_organise(&ids, &pattern).map_err(e)
}

#[tauri::command(async)]
fn organise(app: App<'_>, ids: Vec<i64>, pattern: String) -> Res<i64> {
    app.organise(&ids, &pattern).map_err(e)
}

#[tauri::command]
fn startup_problems(app: App<'_>) -> Vec<String> {
    app.startup_problems()
}

#[tauri::command(async)]
fn set_tag_backups(app: App<'_>, on: bool) -> Res<()> {
    app.set_tag_backups(on).map_err(e)
}

#[tauri::command(async)]
fn set_favourite(app: App<'_>, ids: Vec<i64>, on: bool) -> Res<()> {
    app.set_favourite(&ids, on).map_err(e)
}

#[tauri::command(async)]
fn trash(app: App<'_>, ids: Vec<i64>) -> Res<Vec<TrashItem>> {
    app.trash(&ids).map_err(e)
}

#[tauri::command(async)]
fn trash_items(app: App<'_>) -> Res<Vec<TrashItem>> {
    app.trash_items().map_err(e)
}

#[tauri::command(async)]
fn restore(app: App<'_>, id: i64) -> Res<()> {
    app.restore(id).map_err(e)
}

#[tauri::command(async)]
fn purge(app: App<'_>, id: i64) -> Res<()> {
    app.purge(id).map_err(e)
}

#[tauri::command(async)]
fn empty_trash(app: App<'_>) -> Res<()> {
    app.empty_trash().map_err(e)
}

#[tauri::command]
fn sync_status(app: App<'_>) -> SyncStatus {
    app.sync_status()
}

#[tauri::command(async)]
fn set_sync_settings(app: App<'_>, settings: SyncSettings) -> Res<SyncStatus> {
    app.set_sync_settings(settings).map_err(e)
}

#[tauri::command(async)]
fn sync_start(app: App<'_>) -> Res<SyncStatus> {
    app.sync_start().map_err(e)
}

#[tauri::command(async)]
fn sync_join(app: App<'_>, device: String, code: String) -> Res<SyncStatus> {
    app.sync_join(&device, &code).map_err(e)
}

#[tauri::command(async)]
fn sync_leave(app: App<'_>) -> Res<SyncStatus> {
    app.sync_leave().map_err(e)
}

#[tauri::command]
fn sync_nearby(app: App<'_>) -> Vec<NearbyDevice> {
    app.sync_nearby()
}

#[tauri::command(async)]
fn continue_from(app: App<'_>, device_id: String) -> Res<()> {
    app.continue_from(&device_id).map_err(e)
}

#[tauri::command]
fn sync_now(app: App<'_>) {
    app.sync_now();
}

#[tauri::command(async)]
fn sync_conflicts(app: App<'_>) -> Vec<SyncConflict> {
    app.sync_conflicts()
}

#[tauri::command(async)]
fn resolve_conflict(
    app: App<'_>,
    audio_hash: String,
    field: String,
    values: Vec<String>,
) -> Res<()> {
    app.resolve_conflict(&audio_hash, &field, values).map_err(e)
}

/// Saves the appearance and tells every window (main and mini player) to apply it.
#[tauri::command(async)]
fn set_appearance(app: App<'_>, handle: AppHandle, appearance: Appearance) -> Res<()> {
    app.set_appearance(appearance.clone()).map_err(e)?;
    let _ = handle.emit("cadenza://appearance", appearance);
    Ok(())
}

#[tauri::command(async)]
fn themes(app: App<'_>) -> Vec<SavedTheme> {
    app.themes()
}

#[tauri::command(async)]
fn save_theme(
    app: App<'_>,
    handle: AppHandle,
    id: Option<String>,
    theme: serde_json::Value,
) -> Res<SavedTheme> {
    let saved = app.save_theme(id.as_deref(), &theme).map_err(e)?;
    let _ = handle.emit("cadenza://themes", ());
    Ok(saved)
}

#[tauri::command(async)]
fn import_theme(app: App<'_>, handle: AppHandle, text: String) -> Res<SavedTheme> {
    let saved = app.import_theme(&text).map_err(e)?;
    let _ = handle.emit("cadenza://themes", ());
    Ok(saved)
}

#[tauri::command(async)]
fn delete_theme(app: App<'_>, handle: AppHandle, id: String) -> Res<()> {
    app.delete_theme(&id).map_err(e)?;
    let _ = handle.emit("cadenza://themes", ());
    Ok(())
}

/// Writes a theme file to `path`: from a save dialog on Linux, in the Download folder on Android
/// (where save dialogs give content URIs, not paths).
#[tauri::command(async)]
fn export_theme(app: App<'_>, theme: serde_json::Value, path: String) -> Res<String> {
    let path = PathBuf::from(path);
    app.export_theme(&theme, &path).map_err(e)?;
    Ok(path.display().to_string())
}

#[tauri::command]
fn loudness_status(app: App<'_>) -> LoudnessStatus {
    app.loudness_status()
}

#[tauri::command]
fn analyze_loudness(app: App<'_>) {
    app.analyze_loudness();
}

#[tauri::command(async)]
fn artist_page(app: App<'_>, name: String) -> Res<ArtistPage> {
    app.artist_page(&name).map_err(e)
}

#[tauri::command(async)]
fn home(app: App<'_>) -> Res<Home> {
    app.home().map_err(e)
}

#[tauri::command(async)]
fn album_letters(app: App<'_>, sort: AlbumSort) -> Res<Vec<LetterStart>> {
    app.album_letters(sort).map_err(e)
}

#[tauri::command(async)]
fn song_letters(app: App<'_>, sort: SongSort, desc: bool) -> Res<Vec<LetterStart>> {
    app.song_letters(sort, desc).map_err(e)
}

#[tauri::command(async)]
fn playlists(app: App<'_>) -> Res<Vec<Playlist>> {
    app.playlists().map_err(e)
}

#[tauri::command(async)]
fn playlist(app: App<'_>, id: i64) -> Res<PlaylistDetail> {
    app.playlist(id).map_err(e)
}

#[tauri::command(async)]
fn create_playlist(app: App<'_>, name: String, track_ids: Vec<i64>) -> Res<Playlist> {
    app.create_playlist(&name, &track_ids).map_err(e)
}

#[tauri::command(async)]
fn rename_playlist(app: App<'_>, id: i64, name: String) -> Res<()> {
    app.rename_playlist(id, &name).map_err(e)
}

#[tauri::command(async)]
fn delete_playlist(app: App<'_>, id: i64) -> Res<()> {
    app.delete_playlist(id).map_err(e)
}

#[tauri::command(async)]
fn add_to_playlist(app: App<'_>, id: i64, track_ids: Vec<i64>) -> Res<()> {
    app.add_to_playlist(id, &track_ids).map_err(e)
}

#[tauri::command(async)]
fn remove_from_playlist(app: App<'_>, id: i64, item_ids: Vec<i64>) -> Res<()> {
    app.remove_from_playlist(id, &item_ids).map_err(e)
}

#[tauri::command(async)]
fn move_in_playlist(app: App<'_>, id: i64, item_id: i64, before: Option<i64>) -> Res<()> {
    app.move_in_playlist(id, item_id, before).map_err(e)
}

#[tauri::command(async)]
fn rediscover(app: App<'_>, offset_min: i32) -> Res<Rediscover> {
    app.rediscover(offset_min).map_err(e)
}

#[tauri::command(async)]
fn lyrics(app: App<'_>, track_id: i64) -> Res<Option<Lyrics>> {
    app.lyrics(track_id).map_err(e)
}

#[tauri::command(async)]
fn artwork_palette(app: App<'_>, hash: String) -> Res<Vec<[u8; 3]>> {
    app.artwork_palette(&hash).map_err(e)
}

/// Opens or closes the always-on-top mini player.
#[tauri::command]
fn toggle_mini_player(app: tauri::AppHandle) -> Res<()> {
    #[cfg(desktop)]
    {
        desktop::toggle_mini_player(&app).map_err(e)
    }
    #[cfg(not(desktop))]
    {
        let _ = app;
        Err("there is no mini player on this platform".into())
    }
}

/// Whether Cadenza may read music folders. Always on desktop; Android asks for file access.
#[tauri::command(async)]
fn storage_access(handle: AppHandle) -> Res<bool> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).has_access().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(true)
    }
}

/// Asks for file access (Android's settings page); true once granted.
#[tauri::command(async)]
fn request_storage_access(handle: AppHandle) -> Res<bool> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).request_access().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(true)
    }
}

/// Android's folder picker, as a path (`None` if cancelled). Desktop uses the dialog plugin.
#[tauri::command(async)]
fn pick_music_folder(handle: AppHandle) -> Res<Option<String>> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).pick_folder().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Err("use the folder dialog on this platform".into())
    }
}

#[cfg(target_os = "android")]
fn storage(handle: &AppHandle) -> State<'_, tauri_plugin_cadenza_android::Storage<tauri::Wry>> {
    handle.state()
}

/// Android: listens once with the system speech recogniser. Elsewhere there is no on-device
/// recogniser yet: the UI offers typing instead.
#[tauri::command(async)]
fn voice_listen(handle: AppHandle) -> Res<serde_json::Value> {
    #[cfg(target_os = "android")]
    {
        let heard = storage(&handle).listen().map_err(e)?;
        serde_json::to_value(heard).map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Err("no speech recogniser on this platform yet; type the command".into())
    }
}

/// Android: says a short spoken reply and returns once it has been said. Elsewhere it does
/// nothing (the UI uses the browser's speech there).
#[tauri::command(async)]
fn voice_speak(handle: AppHandle, text: String) -> Res<()> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).speak(&text).map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (handle, text);
        Ok(())
    }
}

/// Android: stops a spoken reply mid-sentence.
#[tauri::command(async)]
fn voice_stop_speaking(handle: AppHandle) -> Res<()> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).stop_speaking().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(())
    }
}

/// Android: ends listening early (push-to-talk released).
#[tauri::command(async)]
fn voice_stop_listening(handle: AppHandle) -> Res<()> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).stop_listening().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(())
    }
}

/// Android: turns the on-device wake word on or off (asks for the microphone first).
#[tauri::command(async)]
fn voice_wake(handle: AppHandle, on: bool) -> Res<()> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).wake_word(on).map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        if on {
            Err("the wake word is on Android only for now".into())
        } else {
            Ok(())
        }
    }
}

/// Android: whether holding the power button (Cadenza as the digital assistant) opened the
/// app since last asked. Always false elsewhere.
#[tauri::command(async)]
fn voice_take_assist(handle: AppHandle) -> Res<bool> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).take_assist().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(false)
    }
}

/// Android: whether Cadenza is the phone's digital assistant app.
#[tauri::command(async)]
fn assistant_status(handle: AppHandle) -> Res<bool> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).assistant_status().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(false)
    }
}

/// Android: what happened on the last assistant-button presses, step by step.
#[tauri::command(async)]
fn assistant_log(handle: AppHandle) -> Res<Vec<String>> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).assistant_log().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(Vec::new())
    }
}

/// Android: notes a step the app took on an assistant press in that log.
#[tauri::command(async)]
fn assistant_note(handle: AppHandle, step: String) -> Res<()> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).assistant_note(&step).map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = (handle, step);
        Ok(())
    }
}

/// Android: opens the settings page where the digital assistant app is chosen.
#[tauri::command(async)]
fn open_assistant_settings(handle: AppHandle) -> Res<()> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).open_assistant_settings().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(())
    }
}

/// Android: listens for the wake word again after a command.
#[tauri::command(async)]
fn voice_wake_resume(handle: AppHandle) -> Res<()> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).wake_resume().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(())
    }
}

/// Android: back from the first screen sends the app to the background (playback continues).
/// Nothing elsewhere.
#[tauri::command(async)]
fn to_background(handle: AppHandle) -> Res<()> {
    #[cfg(target_os = "android")]
    {
        storage(&handle).to_background().map_err(e)
    }
    #[cfg(not(target_os = "android"))]
    {
        let _ = handle;
        Ok(())
    }
}

/// Brings the main window to the front.
#[tauri::command]
fn show_main_window(app: tauri::AppHandle) {
    #[cfg(desktop)]
    desktop::show_main(&app);
    #[cfg(not(desktop))]
    let _ = app;
}

#[tauri::command]
fn dsp(app: App<'_>) -> DspSettings {
    app.dsp()
}

#[tauri::command(async)]
fn set_dsp(app: App<'_>, mut settings: DspSettings) -> Res<()> {
    if let Some(path) = &settings.convolution_path {
        settings.convolution_path = Some(tauri_plugin_cadenza_android::local_path(path)?);
    }
    app.set_dsp(settings).map_err(e)
}

#[tauri::command(async)]
fn import_autoeq(app: App<'_>, path: String) -> Res<ImportedEq> {
    let path = tauri_plugin_cadenza_android::local_path(&path)?;
    app.import_autoeq(std::path::Path::new(&path)).map_err(e)
}

#[tauri::command]
fn eq_curve(app: App<'_>, preamp_db: f64, bands: Vec<EqBand>, freqs: Vec<f64>) -> Vec<f64> {
    app.eq_curve(preamp_db, &bands, &freqs)
}

#[tauri::command]
fn play_index(app: App<'_>, index: usize) {
    app.play_index(index);
}

#[tauri::command]
fn remove_from_queue(app: App<'_>, index: usize) {
    app.remove_from_queue(index);
}

#[tauri::command]
fn move_in_queue(app: App<'_>, from: usize, to: usize) {
    app.move_in_queue(from, to);
}

#[tauri::command]
fn clear_upcoming(app: App<'_>) {
    app.clear_upcoming();
}

#[tauri::command]
fn set_repeat(app: App<'_>, repeat: Repeat) {
    app.set_repeat(repeat);
}

#[tauri::command]
fn set_shuffle(app: App<'_>, on: bool) {
    app.set_shuffle(on);
}

/// `/art/<hash>?s=<px>` → JPEG thumbnail from the cache (generated on first request).
fn artwork_response(app: &AppHandle, uri: &tauri::http::Uri) -> Response<Vec<u8>> {
    let not_found = || {
        Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Vec::new())
            .unwrap_or_default()
    };
    let Some(hash) = uri.path().strip_prefix("/art/") else {
        return not_found();
    };
    let size = uri
        .query()
        .and_then(|q| q.split('&').find_map(|kv| kv.strip_prefix("s=")))
        .and_then(|s| s.parse().ok())
        .unwrap_or(256);
    let Some(cadenza) = app.try_state::<Arc<Cadenza>>() else {
        return not_found();
    };
    match cadenza
        .artwork(hash, size)
        .and_then(|p| std::fs::read(p).map_err(|e| cadenza_api::Error::Other(e.to_string())))
    {
        Ok(bytes) => Response::builder()
            .header(header::CONTENT_TYPE, "image/jpeg")
            // Content-addressed: a hash never changes meaning.
            .header(header::CACHE_CONTROL, "public, max-age=31536000, immutable")
            .body(bytes)
            .unwrap_or_default(),
        Err(_) => not_found(),
    }
}

#[cfg(any(target_os = "linux", windows))]
fn global_shortcut_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri_plugin_global_shortcut::Builder::new().build()
}

/// Nothing to add where system-wide shortcuts don't exist.
#[cfg(not(any(target_os = "linux", windows)))]
fn global_shortcut_plugin() -> tauri::plugin::TauriPlugin<tauri::Wry> {
    tauri::plugin::Builder::new("cadenza-no-global-shortcut").build()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let result = tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(global_shortcut_plugin())
        .plugin(tauri_plugin_cadenza_android::init())
        .register_asynchronous_uri_scheme_protocol("cadenza", |ctx, request, responder| {
            let app = ctx.app_handle().clone();
            std::thread::spawn(move || responder.respond(artwork_response(&app, request.uri())));
        })
        .setup(|app| {
            let data_dir = app.path().app_data_dir()?;
            let handle = app.handle().clone();
            // Player events also go to the system media controls (MPRIS, Android's media session).
            let (to_media, media_events) = std::sync::mpsc::channel();
            let cadenza = Cadenza::open(&data_dir, None, move |event: ApiEvent| {
                if let ApiEvent::Player { event } = &event {
                    #[cfg(desktop)]
                    if let cadenza_api::PlayerEvent::State(state) = event {
                        desktop::update_tray(&handle, state);
                    }
                    let _ = to_media.send(event.clone());
                }
                let _ = handle.emit("cadenza://event", event);
            })?;
            // `cadenza --add-folder <path>`: add a music folder from the command line or a script.
            let args: Vec<String> = std::env::args().collect();
            for pair in args.windows(2).filter(|w| w[0] == "--add-folder") {
                if let Err(err) = cadenza.add_root(std::path::Path::new(&pair[1])) {
                    eprintln!("cadenza: cannot add {}: {err}", pair[1]);
                }
            }
            let cadenza = Arc::new(cadenza);
            // Windows: the system media controls (media keys, the volume flyout) belong to the
            // main window.
            #[cfg(any(target_os = "linux", windows))]
            {
                #[cfg(windows)]
                let hwnd = app
                    .get_webview_window("main")
                    .and_then(|w| w.hwnd().ok())
                    .map(|h| h.0 as usize);
                #[cfg(not(windows))]
                let hwnd = None;
                let (app_ref, handle) = (Arc::clone(&cadenza), app.handle().clone());
                std::thread::Builder::new()
                    .name("cadenza-mpris".into())
                    .spawn(move || mpris::run(app_ref, handle, media_events, hwnd))?;
            }
            // Android: the playback service's media session (lock screen, notification).
            #[cfg(target_os = "android")]
            {
                let app_ref = Arc::clone(&cadenza);
                std::thread::Builder::new()
                    .name("cadenza-session".into())
                    .spawn(move || android::run(app_ref, media_events))?;
            }
            #[cfg(not(any(target_os = "linux", target_os = "android", windows)))]
            drop(media_events);
            app.manage(cadenza);
            #[cfg(desktop)]
            if let Err(err) = desktop::setup_tray(app.handle()) {
                eprintln!("cadenza: no tray icon: {err}");
            }
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            ready,
            build_info,
            roots,
            add_root,
            remove_root,
            rescan,
            scan_status,
            stats,
            songs,
            albums,
            album,
            artists,
            artist_albums,
            search,
            saved_searches,
            save_search,
            delete_saved_search,
            play_tracks,
            set_utc_offset,
            mixes,
            mix_edition,
            make_mix,
            voice_interpret,
            repair_scan,
            repair_report,
            repair_apply,
            repair_settings,
            repair_identify,
            repair_tidy,
            repair_genres,
            repair_verify,
            repair_undo,
            repair_decide,
            repair_undecide,
            artist_photo_search,
            song_ids,
            set_artist_photo,
            find_artist_photo,
            set_artist_art,
            reset_artist_art,
            album_of_the_day,
            another_album,
            discover_history,
            set_discover,
            repair_inbox,
            set_acoustid_key,
            remote_play_on,
            remote_pause,
            remote_resume,
            has_acoustid_key,
            repair_review_inbox,
            repair_stop,
            repair_status,
            set_repair_settings,
            voice_listen,
            voice_stop_listening,
            voice_speak,
            voice_stop_speaking,
            voice_wake,
            voice_wake_resume,
            voice_take_assist,
            assistant_status,
            assistant_log,
            assistant_note,
            open_assistant_settings,
            voice_pick,
            voice_settings,
            set_voice_settings,
            set_sleep_timer,
            stop_after,
            cancel_stop_after,
            timers,
            ai_overview,
            set_ai_settings,
            set_ai_key,
            ai_log,
            clear_ai_log,
            clear_ai_cache,
            ai_estimate,
            ai_check,
            pin_edition,
            save_edition_copy,
            remove_from_edition,
            never_in_mix,
            exclusions,
            set_exclusion,
            common_threads,
            mix_settings,
            set_mix_settings,
            play_edition,
            import_history,
            track_features,
            features_status,
            set_utc_offset,
            import_history,
            track_features,
            features_status,
            play_album,
            play_songs,
            play_next,
            play_later,
            player,
            queue_window,
            tracks,
            toggle,
            next,
            previous,
            seek,
            set_volume,
            play_index,
            remove_from_queue,
            move_in_queue,
            clear_upcoming,
            set_repeat,
            set_shuffle,
            outputs,
            set_output,
            cast_status,
            cast_search,
            cast_connect,
            cast_disconnect,
            set_dop,
            artist_page,
            browse,
            home,
            rediscover,
            album_letters,
            song_letters,
            playlists,
            playlist,
            create_playlist,
            rename_playlist,
            delete_playlist,
            add_to_playlist,
            remove_from_playlist,
            move_in_playlist,
            lyrics,
            artwork_palette,
            toggle_mini_player,
            show_main_window,
            to_background,
            dsp,
            set_dsp,
            replay_gain,
            set_replay_gain,
            loudness_status,
            settings,
            set_crossfade,
            set_visualizer,
            spectrum,
            set_appearance,
            safe_mode,
            set_global_shortcuts,
            themes,
            save_theme,
            import_theme,
            delete_theme,
            export_theme,
            track_tags,
            edit_tracks,
            edit_status,
            cancel_edit,
            edit_history,
            edit_changes,
            undo_edit,
            set_tag_backups,
            startup_problems,
            set_favourite,
            trash,
            trash_items,
            restore,
            purge,
            empty_trash,
            sync_status,
            set_sync_settings,
            sync_start,
            sync_join,
            sync_leave,
            sync_nearby,
            continue_from,
            sync_now,
            sync_conflicts,
            resolve_conflict,
            preview_organise,
            organise,
            import_artwork,
            save_cover_to_folder,
            storage_access,
            request_storage_access,
            pick_music_folder,
            analyze_loudness,
            import_autoeq,
            eq_curve,
        ])
        .run(tauri::generate_context!());
    if let Err(err) = result {
        eprintln!("cadenza: failed to start: {err}");
        std::process::exit(1);
    }
}
