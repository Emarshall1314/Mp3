package app.cadenza.android

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.drawable.Icon
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaMetadata
import android.media.VolumeProvider
import android.net.wifi.WifiManager
import android.media.session.MediaSession
import android.media.session.PlaybackState
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.SystemClock
import android.util.Log
import org.json.JSONObject
import kotlin.concurrent.thread

/**
 * Keeps Cadenza playing with the screen off and shows its media controls: a foreground service
 * with a media session (lock screen, notification shade, Bluetooth and headset buttons).
 *
 * The core plays the audio; this service only mirrors its state, read with
 * [MediaBridge.waitState], and sends button presses back with [MediaBridge.command]. It starts
 * when playback starts and stops when playback stops.
 *
 * It also holds audio focus while playing: a call or another app's playback pauses Cadenza, a
 * call ending resumes it, and unplugging headphones pauses it.
 *
 * While a Cast device plays instead, the phone makes no sound, so it holds no audio focus; the
 * volume buttons change the device's volume, and a Wi-Fi lock keeps the phone reachable for the
 * device fetching the music.
 */
class PlaybackService : Service() {
    companion object {
        private const val TAG = "CadenzaPlayback"
        private const val CHANNEL = "playback"
        private const val NOTIFICATION_ID = 1
        private const val ACTION_TOGGLE = "app.cadenza.TOGGLE"
        private const val ACTION_NEXT = "app.cadenza.NEXT"
        private const val ACTION_PREVIOUS = "app.cadenza.PREVIOUS"
        private const val ACTION_STOP = "app.cadenza.STOP"

        @Volatile
        private var running = false

        /**
         * True while voice listens. The recogniser takes transient focus; the app lowers its own
         * volume instead of pausing, and must not resume afterwards over a spoken "pause".
         */
        @Volatile
        @JvmStatic
        var listening = false
        private var watcher: Thread? = null

        /** Starts the service whenever playback starts. Called once the app's UI has loaded. */
        @Synchronized
        fun watch(context: Context) {
            if (watcher != null) return
            watcher = thread(isDaemon = true, name = "cadenza-session-watch") {
                var version = 0L
                while (true) {
                    val json = MediaBridge.waitState(version, 60_000) ?: continue
                    val state = JSONObject(json)
                    version = state.getLong("version")
                    if (state.getString("status") == "playing" && !running) {
                        try {
                            context.startForegroundService(Intent(context, PlaybackService::class.java))
                        } catch (e: Exception) {
                            // Android 12+ refuses when playback started while Cadenza was in the
                            // background; it continues, without the screen-off guarantee.
                            Log.w(TAG, "cannot start the playback service", e)
                        }
                    }
                }
            }
        }
    }

    private val main = Handler(Looper.getMainLooper())
    private lateinit var session: MediaSession

    @Volatile
    private var alive = true
    private var artPath: String? = null
    private var art: Bitmap? = null

    private var playing = false
    private var focus: AudioFocusRequest? = null
    private var resumeOnGain = false
    private var noisyRegistered = false
    private var remoteVolume: VolumeProvider? = null
    private var wifiLock: WifiManager.WifiLock? = null
    private val noisy = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            if (intent.action == AudioManager.ACTION_AUDIO_BECOMING_NOISY) {
                MediaBridge.command(MediaBridge.PAUSE, 0)
            }
        }
    }

    override fun onCreate() {
        super.onCreate()
        running = true
        getSystemService(NotificationManager::class.java).createNotificationChannel(
            NotificationChannel(CHANNEL, "Playback", NotificationManager.IMPORTANCE_LOW).apply {
                description = "What's playing, with playback controls"
                setShowBadge(false)
            }
        )
        // Android requires startForeground within seconds of startForegroundService, even if the
        // service then stops at once.
        val first = notification(null, playing = true)
        if (Build.VERSION.SDK_INT >= 29) {
            startForeground(NOTIFICATION_ID, first, ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK)
        } else {
            startForeground(NOTIFICATION_ID, first)
        }
        // A fresh process (Android restarted it for a stale notification button) has no core.
        val ready = try {
            MediaBridge.ready()
        } catch (_: UnsatisfiedLinkError) {
            false
        }
        if (!ready) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return
        }
        session = MediaSession(this, "Cadenza").apply {
            setCallback(object : MediaSession.Callback() {
                override fun onPlay() = MediaBridge.command(MediaBridge.PLAY, 0)
                override fun onPause() = MediaBridge.command(MediaBridge.PAUSE, 0)
                override fun onSkipToNext() = MediaBridge.command(MediaBridge.NEXT, 0)
                override fun onSkipToPrevious() = MediaBridge.command(MediaBridge.PREVIOUS, 0)
                override fun onStop() = MediaBridge.command(MediaBridge.STOP, 0)
                override fun onSeekTo(pos: Long) = MediaBridge.command(MediaBridge.SEEK, pos)
            })
            isActive = true
        }
        thread(isDaemon = true, name = "cadenza-session") {
            var version = 0L
            while (alive) {
                val json = MediaBridge.waitState(version, 1_000) ?: continue
                val state = JSONObject(json)
                version = state.getLong("version")
                main.post { if (alive) show(state) }
            }
        }
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!::session.isInitialized) return START_NOT_STICKY
        when (intent?.action) {
            ACTION_TOGGLE -> MediaBridge.command(MediaBridge.TOGGLE, 0)
            ACTION_NEXT -> MediaBridge.command(MediaBridge.NEXT, 0)
            ACTION_PREVIOUS -> MediaBridge.command(MediaBridge.PREVIOUS, 0)
            ACTION_STOP -> MediaBridge.command(MediaBridge.STOP, 0)
        }
        // If Android kills the process, it doesn't restart the service: there'd be no core.
        return START_NOT_STICKY
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onDestroy() {
        alive = false
        running = false
        holdFocus(false)
        holdWifi(false)
        focus?.let { getSystemService(AudioManager::class.java).abandonAudioFocusRequest(it) }
        if (::session.isInitialized) session.release()
        super.onDestroy()
    }

    private fun show(state: JSONObject) {
        val status = state.getString("status")
        if (status == "stopped") {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return
        }
        val playing = status == "playing"
        this.playing = playing
        val casting = state.optBoolean("casting")
        if (casting) {
            releaseFocus()
        } else {
            holdFocus(playing)
        }
        holdWifi(casting)
        castVolume(casting, state.optDouble("volume", 1.0))
        val path = state.optString("artPath").ifEmpty { null }
        if (path != artPath) {
            artPath = path
            art = path?.let { BitmapFactory.decodeFile(it) }
        }
        session.setMetadata(
            MediaMetadata.Builder()
                .putString(MediaMetadata.METADATA_KEY_TITLE, state.optString("title"))
                .putString(MediaMetadata.METADATA_KEY_ARTIST, state.optString("artist"))
                .putString(MediaMetadata.METADATA_KEY_ALBUM, state.optString("album"))
                .putLong(MediaMetadata.METADATA_KEY_DURATION, state.optLong("durationMs"))
                .putBitmap(MediaMetadata.METADATA_KEY_ALBUM_ART, art)
                .build()
        )
        session.setPlaybackState(
            PlaybackState.Builder()
                .setActions(
                    PlaybackState.ACTION_PLAY or PlaybackState.ACTION_PAUSE or
                        PlaybackState.ACTION_PLAY_PAUSE or PlaybackState.ACTION_SKIP_TO_NEXT or
                        PlaybackState.ACTION_SKIP_TO_PREVIOUS or PlaybackState.ACTION_SEEK_TO or
                        PlaybackState.ACTION_STOP
                )
                // The system moves the position on from here while playing.
                .setState(
                    if (playing) PlaybackState.STATE_PLAYING else PlaybackState.STATE_PAUSED,
                    state.optLong("positionMs"),
                    if (playing) 1f else 0f,
                    SystemClock.elapsedRealtime()
                )
                .build()
        )
        getSystemService(NotificationManager::class.java)
            .notify(NOTIFICATION_ID, notification(state, playing))
    }

    /** Asks for audio focus when playback starts, and listens for headphones being unplugged. */
    private fun holdFocus(playing: Boolean) {
        val audio = getSystemService(AudioManager::class.java)
        if (playing && focus == null) {
            val request = AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN)
                .setAudioAttributes(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build()
                )
                .setOnAudioFocusChangeListener({ onFocusChange(it) }, main)
                .build()
            if (audio.requestAudioFocus(request) == AudioManager.AUDIOFOCUS_REQUEST_GRANTED) {
                focus = request
            }
        }
        if (playing && !noisyRegistered) {
            val filter = IntentFilter(AudioManager.ACTION_AUDIO_BECOMING_NOISY)
            if (Build.VERSION.SDK_INT >= 33) {
                registerReceiver(noisy, filter, Context.RECEIVER_NOT_EXPORTED)
            } else {
                registerReceiver(noisy, filter)
            }
            noisyRegistered = true
        } else if (!playing && noisyRegistered) {
            unregisterReceiver(noisy)
            noisyRegistered = false
        }
    }

    /** Lets go of audio focus and the headphones listener (casting: the phone is silent). */
    private fun releaseFocus() {
        focus?.let { getSystemService(AudioManager::class.java).abandonAudioFocusRequest(it) }
        focus = null
        resumeOnGain = false
        holdFocus(false)
    }

    /** Keeps Wi-Fi awake while casting: the Cast device fetches every song from the phone. */
    @Suppress("DEPRECATION")
    private fun holdWifi(on: Boolean) {
        if (on && wifiLock == null) {
            val wifi = applicationContext.getSystemService(WifiManager::class.java)
            wifiLock = wifi?.createWifiLock(WifiManager.WIFI_MODE_FULL_HIGH_PERF, "cadenza-cast")
                ?.apply {
                    setReferenceCounted(false)
                    acquire()
                }
        } else if (!on) {
            wifiLock?.let { if (it.isHeld) it.release() }
            wifiLock = null
        }
    }

    /** While casting, the volume buttons and the system volume panel move the device's volume. */
    private fun castVolume(casting: Boolean, volume: Double) {
        val steps = 20
        val level = (volume * steps).toInt().coerceIn(0, steps)
        if (!casting) {
            if (remoteVolume != null) {
                session.setPlaybackToLocal(
                    AudioAttributes.Builder()
                        .setUsage(AudioAttributes.USAGE_MEDIA)
                        .setContentType(AudioAttributes.CONTENT_TYPE_MUSIC)
                        .build()
                )
                remoteVolume = null
            }
            return
        }
        val provider = remoteVolume
        if (provider != null) {
            if (provider.currentVolume != level) provider.currentVolume = level
            return
        }
        val created = object : VolumeProvider(VolumeProvider.VOLUME_CONTROL_ABSOLUTE, steps, level) {
            override fun onSetVolumeTo(volume: Int) {
                val v = volume.coerceIn(0, steps)
                currentVolume = v
                MediaBridge.command(MediaBridge.VOLUME, (v * 100L) / steps)
            }

            override fun onAdjustVolume(direction: Int) {
                onSetVolumeTo(currentVolume + direction)
            }
        }
        remoteVolume = created
        session.setPlaybackToRemote(created)
    }

    private fun onFocusChange(change: Int) {
        when (change) {
            // Another app plays: stop for good, and give focus back.
            AudioManager.AUDIOFOCUS_LOSS -> {
                resumeOnGain = false
                MediaBridge.command(MediaBridge.PAUSE, 0)
                focus?.let { getSystemService(AudioManager::class.java).abandonAudioFocusRequest(it) }
                focus = null
            }
            // A call or an alarm: pause, and resume when it ends if we were playing.
            AudioManager.AUDIOFOCUS_LOSS_TRANSIENT -> {
                if (listening) {
                    resumeOnGain = false
                } else {
                    resumeOnGain = playing
                    MediaBridge.command(MediaBridge.PAUSE, 0)
                }
            }
            AudioManager.AUDIOFOCUS_GAIN -> {
                if (resumeOnGain) MediaBridge.command(MediaBridge.PLAY, 0)
                resumeOnGain = false
            }
            // Navigation prompts and the like: Android lowers our volume itself.
        }
    }

    private fun notification(state: JSONObject?, playing: Boolean): Notification {
        val open = packageManager.getLaunchIntentForPackage(packageName)?.let {
            PendingIntent.getActivity(this, 0, it, PendingIntent.FLAG_IMMUTABLE)
        }
        val builder = Notification.Builder(this, CHANNEL)
            .setSmallIcon(R.drawable.ic_cadenza_note)
            .setContentTitle(state?.optString("title") ?: "Cadenza")
            .setContentText(state?.optString("artist") ?: "")
            .setLargeIcon(art)
            .setContentIntent(open)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .setOnlyAlertOnce(true)
            .addAction(action(android.R.drawable.ic_media_previous, "Previous", ACTION_PREVIOUS, 1))
            .addAction(
                if (playing) {
                    action(android.R.drawable.ic_media_pause, "Pause", ACTION_TOGGLE, 2)
                } else {
                    action(android.R.drawable.ic_media_play, "Play", ACTION_TOGGLE, 2)
                }
            )
            .addAction(action(android.R.drawable.ic_media_next, "Next", ACTION_NEXT, 3))
            .addAction(action(android.R.drawable.ic_menu_close_clear_cancel, "Stop", ACTION_STOP, 4))
        if (::session.isInitialized) {
            builder.setStyle(
                Notification.MediaStyle()
                    .setMediaSession(session.sessionToken)
                    .setShowActionsInCompactView(0, 1, 2)
            )
        }
        return builder.build()
    }

    private fun action(icon: Int, title: String, action: String, code: Int): Notification.Action {
        val intent = Intent(this, PlaybackService::class.java).setAction(action)
        val pending = PendingIntent.getService(
            this, code, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT
        )
        return Notification.Action.Builder(Icon.createWithResource(this, icon), title, pending).build()
    }
}
