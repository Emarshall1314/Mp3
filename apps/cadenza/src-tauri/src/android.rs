//! Android: the bridge the playback service (`plugins/android`, `MediaBridge.kt`) uses to read the
//! playback state and send transport commands. It is JNI rather than plugin calls because the
//! service outlives the activity that plugin calls go through; the exports live here, in the
//! library the service calls into.

use std::sync::mpsc::Receiver;
use std::sync::{Arc, Condvar, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use cadenza_api::{Cadenza, PlayerEvent, PlayerState, Status};
use jni::JNIEnv;
use jni::objects::{JClass, JString};
use jni::sys::{JNI_FALSE, JNI_TRUE, jboolean, jint, jlong, jstring};

/// A seek shows up as a position this far from where playback should be.
const JUMP_MS: u64 = 1_500;

static APP: OnceLock<Arc<Cadenza>> = OnceLock::new();

/// The latest state as JSON, with a version that increases on every change.
static SESSION: Mutex<(u64, String)> = Mutex::new((0, String::new()));
static CHANGED: Condvar = Condvar::new();

/// Cast searches asked for and not yet picked up by Android's discovery (`CastDiscovery.kt`).
static CAST_SEARCH: Mutex<bool> = Mutex::new(false);
static CAST_ASKED: Condvar = Condvar::new();

/// The Cast sheet opened: Android's discovery looks too.
pub fn cast_search_requested() {
    *CAST_SEARCH.lock().unwrap_or_else(PoisonError::into_inner) = true;
    CAST_ASKED.notify_all();
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_cadenza_android_MediaBridge_waitCastSearch(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
    timeout_ms: jlong,
) -> jboolean {
    let asked = CAST_SEARCH.lock().unwrap_or_else(PoisonError::into_inner);
    let (mut asked, _) = CAST_ASKED
        .wait_timeout_while(
            asked,
            Duration::from_millis(timeout_ms.max(0) as u64),
            |a| !*a,
        )
        .unwrap_or_else(PoisonError::into_inner);
    if std::mem::take(&mut *asked) {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

fn text(env: &mut JNIEnv<'_>, s: &JString<'_>) -> String {
    env.get_string(s).map(String::from).unwrap_or_default()
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_cadenza_android_MediaBridge_castFound<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    id: JString<'l>,
    name: JString<'l>,
    model: JString<'l>,
    host: JString<'l>,
    port: jint,
) {
    let Some(app) = APP.get() else { return };
    let Ok(ip) = text(&mut env, &host).parse::<std::net::IpAddr>() else {
        return;
    };
    app.cast_found(cadenza_api::CastDevice {
        id: text(&mut env, &id),
        name: text(&mut env, &name),
        model: text(&mut env, &model),
        addr: std::net::SocketAddr::new(ip, port.clamp(0, 65_535) as u16),
    });
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_cadenza_android_MediaBridge_castLost<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    id: JString<'l>,
) {
    if let Some(app) = APP.get() {
        app.cast_lost(&text(&mut env, &id));
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_cadenza_android_MediaBridge_castNote<'l>(
    mut env: JNIEnv<'l>,
    _class: JClass<'l>,
    note: JString<'l>,
) {
    if let Some(app) = APP.get() {
        app.cast_note(&text(&mut env, &note));
    }
}

/// What the media session shows for the current track.
#[derive(Default)]
struct Shown {
    track_id: Option<i64>,
    title: String,
    artist: String,
    album: String,
    art: Option<String>,
}

/// Mirrors player events into the session state until the channel closes.
pub fn run(app: Arc<Cadenza>, events: Receiver<PlayerEvent>) {
    let _ = APP.set(Arc::clone(&app));
    let mut track = Shown::default();
    let mut last: Option<(PlayerState, Instant)> = None;
    for event in events {
        match event {
            PlayerEvent::State(state) => {
                publish(&app, &mut track, &state);
                last = Some((state, Instant::now()));
            }
            // Android moves the position on by itself; only a jump (a seek) needs telling.
            PlayerEvent::Position {
                track_id,
                position_ms,
            } => {
                if let Some((state, at)) = last.as_mut()
                    && state.status == Status::Playing
                    && state.track_id == Some(track_id)
                {
                    let expected = state.position_ms + at.elapsed().as_millis() as u64;
                    if expected.abs_diff(position_ms) > JUMP_MS {
                        state.position_ms = position_ms;
                        *at = Instant::now();
                        publish(&app, &mut track, state);
                    }
                }
            }
            _ => {}
        }
    }
}

fn publish(app: &Cadenza, track: &mut Shown, state: &PlayerState) {
    if track.track_id != state.track_id {
        let row = state
            .track_id
            .and_then(|id| app.tracks(&[id]).ok())
            .and_then(|rows| rows.into_iter().next());
        *track = match row {
            Some(t) => Shown {
                track_id: state.track_id,
                art: t
                    .art_hash
                    .as_deref()
                    .and_then(|h| app.artwork(h, 512).ok())
                    .map(|p| p.display().to_string()),
                title: t.title,
                artist: t.artist,
                album: t.album,
            },
            None => Shown {
                track_id: state.track_id,
                ..Shown::default()
            },
        };
    }
    let status = match state.status {
        Status::Playing => "playing",
        Status::Paused => "paused",
        Status::Stopped => "stopped",
    };
    let mut session = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
    session.0 += 1;
    session.1 = serde_json::json!({
        "version": session.0,
        "status": status,
        "title": track.title,
        "artist": track.artist,
        "album": track.album,
        "durationMs": state.duration_ms,
        "positionMs": state.position_ms,
        "artPath": track.art,
        "casting": state.casting,
        "volume": state.volume,
    })
    .to_string();
    CHANGED.notify_all();
}

// `MediaBridge` codes; keep in step with MediaBridge.kt.
const PLAY: jint = 0;
const PAUSE: jint = 1;
const TOGGLE: jint = 2;
const NEXT: jint = 3;
const PREVIOUS: jint = 4;
const STOP: jint = 5;
const SEEK: jint = 6;
/// `arg` is the volume, 0–100 (the Cast device's while casting).
const VOLUME: jint = 7;

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_cadenza_android_MediaBridge_command(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
    code: jint,
    arg: jlong,
) {
    let Some(app) = APP.get() else { return };
    match code {
        PLAY => app.play(),
        PAUSE => app.pause(),
        TOGGLE => app.toggle(),
        NEXT => app.next(),
        PREVIOUS => app.previous(),
        STOP => app.stop(),
        SEEK => app.seek(arg.max(0) as u64),
        VOLUME => app.set_volume(arg.clamp(0, 100) as f32 / 100.0),
        _ => {}
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_cadenza_android_MediaBridge_ready(
    _env: JNIEnv<'_>,
    _class: JClass<'_>,
) -> jboolean {
    if APP.get().is_some() {
        JNI_TRUE
    } else {
        JNI_FALSE
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_app_cadenza_android_MediaBridge_waitState<'l>(
    env: JNIEnv<'l>,
    _class: JClass<'l>,
    after: jlong,
    timeout_ms: jlong,
) -> jstring {
    let newer = |s: &(u64, String)| s.0 as i64 > after;
    let session = SESSION.lock().unwrap_or_else(PoisonError::into_inner);
    let (session, _) = CHANGED
        .wait_timeout_while(
            session,
            Duration::from_millis(timeout_ms.max(0) as u64),
            |s| !newer(s),
        )
        .unwrap_or_else(PoisonError::into_inner);
    if !newer(&session) {
        return std::ptr::null_mut();
    }
    let json = session.1.clone();
    drop(session);
    env.new_string(json)
        .map(|s| s.into_raw())
        .unwrap_or(std::ptr::null_mut())
}
