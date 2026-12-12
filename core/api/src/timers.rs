//! The sleep timer and "stop after": playback pauses at a time, or when a given song ends.
//! They run here rather than in the UI so they work with the window closed or the phone locked.

use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use cadenza_engine::Remote;
use serde::Serialize;

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TimerStatus {
    /// Unix milliseconds when playback pauses.
    pub sleep_at_ms: Option<u64>,
    /// The song after which playback stops.
    pub stop_after_track: Option<i64>,
}

#[derive(Debug, Default)]
struct State {
    sleep_at_ms: Option<u64>,
    stop_after_track: Option<i64>,
    remote: Option<Remote>,
}

#[derive(Debug, Default)]
pub struct Timers {
    state: Mutex<State>,
    wake: Condvar,
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

impl Timers {
    /// Starts the sleep-timer thread; `remote` pauses the player.
    pub fn start(self: &Arc<Self>, remote: Remote, changed: impl Fn() + Send + 'static) {
        self.lock().remote = Some(remote);
        let me = Arc::clone(self);
        std::thread::Builder::new()
            .name("sleep-timer".into())
            .spawn(move || {
                let mut st = me.lock();
                loop {
                    match st.sleep_at_ms {
                        Some(at) if at <= now_ms() => {
                            st.sleep_at_ms = None;
                            if let Some(r) = &st.remote {
                                r.pause();
                            }
                            drop(st);
                            changed();
                            st = me.lock();
                        }
                        Some(at) => {
                            let wait = Duration::from_millis(at - now_ms());
                            st = me
                                .wake
                                .wait_timeout(st, wait)
                                .unwrap_or_else(PoisonError::into_inner)
                                .0;
                        }
                        None => {
                            st = me.wake.wait(st).unwrap_or_else(PoisonError::into_inner);
                        }
                    }
                }
            })
            .ok();
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn status(&self) -> TimerStatus {
        let st = self.lock();
        TimerStatus {
            sleep_at_ms: st.sleep_at_ms,
            stop_after_track: st.stop_after_track,
        }
    }

    /// Pauses after `minutes`, or cancels with `None`.
    pub fn set_sleep(&self, minutes: Option<f64>) {
        self.lock().sleep_at_ms = minutes
            .filter(|m| *m > 0.0)
            .map(|m| now_ms() + (m * 60_000.0) as u64);
        self.wake.notify_all();
    }

    pub fn set_stop_after(&self, track: Option<i64>) {
        self.lock().stop_after_track = track;
    }

    /// Called when a song finishes. Returns true when playback was stopped for it.
    pub fn track_finished(&self, track_id: i64) -> bool {
        let mut st = self.lock();
        if st.stop_after_track != Some(track_id) {
            return false;
        }
        st.stop_after_track = None;
        if let Some(r) = &st.remote {
            // The next song has already started (gapless): pause it at its start.
            r.pause();
            r.seek(0);
        }
        true
    }
}
