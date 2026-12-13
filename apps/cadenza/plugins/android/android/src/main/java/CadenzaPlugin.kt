package app.cadenza.android

import android.Manifest
import android.app.Activity
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.media.AudioManager
import android.net.Uri
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.Environment
import android.provider.DocumentsContract
import android.provider.Settings
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.speech.tts.TextToSpeech
import android.speech.tts.UtteranceProgressListener
import android.os.Handler
import android.os.Looper
import android.webkit.WebView
import androidx.activity.result.ActivityResult
import androidx.appcompat.app.AppCompatActivity
import app.tauri.annotation.ActivityCallback
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.Permission
import app.tauri.annotation.PermissionCallback
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSArray
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin

/**
 * Storage access, the folder picker and voice listening, called by the shell
 * (`plugins/android/src`).
 */
@TauriPlugin(
    permissions = [
        Permission(strings = [Manifest.permission.READ_EXTERNAL_STORAGE], alias = "storage"),
        Permission(strings = [Manifest.permission.RECORD_AUDIO], alias = "microphone"),
    ]
)
class CadenzaPlugin(private val activity: Activity) : Plugin(activity) {

    override fun load(webView: WebView) {
        super.load(webView)
        // Ready before the first reply, so "Got it" isn't late.
        ensureTts()
        // The playback notification needs this from Android 13; without it playback still
        // continues, only the notification is hidden.
        if (Build.VERSION.SDK_INT >= 33 &&
            activity.checkSelfPermission(Manifest.permission.POST_NOTIFICATIONS) !=
            PackageManager.PERMISSION_GRANTED
        ) {
            activity.requestPermissions(arrayOf(Manifest.permission.POST_NOTIFICATIONS), 7301)
        }
        PlaybackService.watch(activity.applicationContext)
        CastDiscovery.watch(activity.applicationContext)
        // Opened by holding the power button (Cadenza as the digital assistant).
        noteAssist(activity.intent)
        // Android drops multicast packets unless an app holds this lock, and mDNS (finding the
        // other devices to sync with) is multicast. Held while the app runs.
        val wifi = activity.applicationContext.getSystemService(Context.WIFI_SERVICE) as? WifiManager
        multicast = wifi?.createMulticastLock("cadenza-sync")?.apply {
            setReferenceCounted(false)
            acquire()
        }
    }

    private var multicast: WifiManager.MulticastLock? = null

    private fun hasAccess(): Boolean =
        if (Build.VERSION.SDK_INT >= 30) {
            Environment.isExternalStorageManager()
        } else {
            activity.checkSelfPermission(Manifest.permission.READ_EXTERNAL_STORAGE) ==
                PackageManager.PERMISSION_GRANTED
        }

    private fun resolveAccess(invoke: Invoke) =
        invoke.resolve(JSObject().put("granted", hasAccess()))

    @Command
    fun storageAccess(invoke: Invoke) = resolveAccess(invoke)

    /** Android 11+: the "All files access" settings page; before that, the permission prompt. */
    @Command
    fun requestStorageAccess(invoke: Invoke) {
        if (hasAccess()) return resolveAccess(invoke)
        if (Build.VERSION.SDK_INT >= 30) {
            val intent = Intent(
                Settings.ACTION_MANAGE_APP_ALL_FILES_ACCESS_PERMISSION,
                Uri.parse("package:${activity.packageName}")
            )
            startActivityForResult(invoke, intent, "accessResult")
        } else {
            requestPermissionForAlias("storage", invoke, "permissionResult")
        }
    }

    @ActivityCallback
    fun accessResult(invoke: Invoke, @Suppress("UNUSED_PARAMETER") result: ActivityResult) =
        resolveAccess(invoke)

    @PermissionCallback
    fun permissionResult(invoke: Invoke) = resolveAccess(invoke)

    private var recognizer: SpeechRecognizer? = null
    private val main = Handler(Looper.getMainLooper())

    /**
     * The speech recogniser's own beeps (when the mic opens, when it closes, and the "didn't
     * catch that" tone) can't be turned off, so the streams they play on are muted around them.
     * Notification and system sounds stay muted for the whole listen. Media is muted only for
     * the moments a beep plays, since the (ducked) music and the spoken question play on it
     * too; speech waits for media to come back. A stream the owner had muted is left alone.
     */
    private val audio: AudioManager by lazy { activity.getSystemService(AudioManager::class.java) }
    private val mutedByUs = mutableSetOf<Int>()
    private val unmuteMedia = Runnable {
        unmute(AudioManager.STREAM_MUSIC)
        val next = pendingSpeech
        pendingSpeech = null
        next?.second?.invoke()
    }

    /** Speech waiting for media to come back: its id, and what starts it. */
    private var pendingSpeech: Pair<String, () -> Unit>? = null
    /** What is being said now, and since when (a question just begun is restarted, not muted). */
    private var nowSaying: Triple<String, () -> Unit, Long>? = null
    /** An utterance stopped only to be restarted, so its stop doesn't count as finished. */
    private var restarting: String? = null
    private val unmuteAll = Runnable {
        mutedByUs.toList().forEach { unmute(it) }
    }

    private fun mute(stream: Int) {
        if (stream in mutedByUs) return
        try {
            if (audio.isStreamMute(stream)) return
            audio.adjustStreamVolume(stream, AudioManager.ADJUST_MUTE, 0)
            mutedByUs.add(stream)
        } catch (_: Exception) {
            // Do Not Disturb can refuse changes to notification sounds; then the beep plays.
        }
    }

    private fun unmute(stream: Int) {
        if (!mutedByUs.remove(stream)) return
        try {
            audio.adjustStreamVolume(stream, AudioManager.ADJUST_UNMUTE, 0)
        } catch (_: Exception) {}
    }

    /** Mutes media for the next [ms] (a beep is about to play). */
    private fun muteMediaFor(ms: Long) {
        main.removeCallbacks(unmuteMedia)
        mute(AudioManager.STREAM_MUSIC)
        main.postDelayed(unmuteMedia, ms)
    }

    private fun hushBeeps() {
        main.removeCallbacks(unmuteAll)
        mute(AudioManager.STREAM_NOTIFICATION)
        mute(AudioManager.STREAM_SYSTEM)
        // A question that has only just begun ("Which one…") starts again once the opening
        // beep is past, rather than being muted halfway through.
        val saying = nowSaying
        val engine = tts
        if (saying != null && engine != null && engine.isSpeaking &&
            System.currentTimeMillis() - saying.third < 1500
        ) {
            restarting = saying.first
            engine.stop()
            pendingSpeech = saying.first to saying.second
        }
        // The opening beep: until the recogniser is ready (then a moment more).
        muteMediaFor(2500)
    }

    /** After the recogniser is gone: long enough for its closing beep to have played. */
    private fun unhushBeeps() {
        muteMediaFor(450)
        main.removeCallbacks(unmuteAll)
        main.postDelayed(unmuteAll, 450)
    }

    /** The system's text-to-speech, for the assistant's short spoken replies. */
    private var tts: TextToSpeech? = null
    private var ttsReady = false
    private val ttsWaiting = HashMap<String, Invoke>()

    private fun ensureTts() {
        if (tts != null) return
        tts = TextToSpeech(activity.applicationContext) { status ->
            ttsReady = status == TextToSpeech.SUCCESS
            if (ttsReady) tts?.let(::chooseVoice)
        }.apply {
            setOnUtteranceProgressListener(object : UtteranceProgressListener() {
                override fun onStart(id: String?) {}
                override fun onDone(id: String?) = settle(id)
                @Deprecated("Deprecated in Java")
                override fun onError(id: String?) = settle(id)
                override fun onStop(id: String?, interrupted: Boolean) {
                    if (id != null && id == restarting) restarting = null else settle(id)
                }
            })
        }
    }

    /**
     * The most natural installed voice for the phone's language: the highest quality, on the
     * device (no waiting on the network), the phone's own accent first. A touch quicker than the
     * default rate, as people speak.
     */
    private fun chooseVoice(engine: TextToSpeech) {
        val here = java.util.Locale.getDefault()
        val best = runCatching { engine.voices }.getOrNull().orEmpty()
            .filter {
                it.locale.language == here.language &&
                    !it.isNetworkConnectionRequired &&
                    !it.features.contains(TextToSpeech.Engine.KEY_FEATURE_NOT_INSTALLED)
            }
            .sortedWith(
                compareByDescending<android.speech.tts.Voice> { it.locale.country == here.country }
                    .thenByDescending { it.quality }
                    .thenBy { it.latency }
            )
            .firstOrNull()
        if (best != null) engine.voice = best
        engine.setSpeechRate(1.06f)
        engine.setPitch(1.0f)
    }

    private fun settle(id: String?) {
        val waiting = synchronized(ttsWaiting) { ttsWaiting.remove(id ?: return) }
        waiting?.resolve()
    }

    @InvokeArg
    class SpeakArgs {
        var text: String = ""
    }

    /**
     * Says a short reply ("Got it", "Which one?") and resolves when it has been said, so the
     * assistant can listen for the answer straight after. Resolves at once if speech isn't
     * available.
     */
    @Command
    fun speak(invoke: Invoke) {
        val text = invoke.parseArgs(SpeakArgs::class.java).text
        ensureTts()
        val engine = tts
        if (text.isBlank() || engine == null || !ttsReady) return invoke.resolve()
        val id = "say-${System.nanoTime()}"
        synchronized(ttsWaiting) { ttsWaiting[id] = invoke }
        lateinit var go: () -> Unit
        go = {
            nowSaying = Triple(id, go, System.currentTimeMillis())
            if (engine.speak(text, TextToSpeech.QUEUE_FLUSH, null, id) != TextToSpeech.SUCCESS) settle(id)
        }
        main.post {
            // Media is muted while a recogniser beep plays; speak once it's back.
            if (AudioManager.STREAM_MUSIC in mutedByUs) {
                pendingSpeech?.let { settle(it.first) }
                pendingSpeech = id to go
            } else {
                go()
            }
        }
        // Never leave the conversation hanging on a silent engine, but don't call a long list
        // finished while it's still being read (the app stops it when an answer comes).
        lateinit var fallback: Runnable
        fallback = Runnable {
            if (engine.isSpeaking && nowSaying?.first == id) main.postDelayed(fallback, 2000)
            else settle(id)
        }
        main.postDelayed(fallback, 12000)
    }

    /** The optional wake word (off until the owner turns it on); see [WakeWord]. */
    private val wake: WakeWord by lazy {
        WakeWord(
            activity.applicationContext,
            onHeard = { trigger("wakeWord", JSObject()) },
            onState = { state, done, total, error ->
                trigger(
                    "wakeState",
                    JSObject().put("state", state).put("done", done).put("total", total)
                        .put("error", error)
                )
            },
        )
    }

    @InvokeArg
    class WakeArgs {
        var on: Boolean = false
    }

    /** Turns the wake word on or off (asking for the microphone first). */
    @Command
    fun wakeWord(invoke: Invoke) {
        val on = invoke.parseArgs(WakeArgs::class.java).on
        if (on && !micGranted()) return requestPermissionForAlias("microphone", invoke, "wakeMicResult")
        activity.runOnUiThread { wake.setEnabled(on) }
        invoke.resolve(JSObject().put("on", on))
    }

    @PermissionCallback
    fun wakeMicResult(invoke: Invoke) {
        val granted = micGranted()
        activity.runOnUiThread { wake.setEnabled(granted) }
        if (granted) invoke.resolve(JSObject().put("on", true))
        else invoke.reject("The wake word needs the microphone permission")
    }

    /** After a command (from the wake word or push-to-talk): listen for the wake word again. */
    @Command
    fun wakeResume(invoke: Invoke) {
        activity.runOnUiThread { wake.resume() }
        invoke.resolve()
    }

    /** Set when the phone's assistant button opened Cadenza; the app takes it once. */
    private var assistPending = false

    private fun noteAssist(intent: Intent?) {
        val fromIntent = intent?.getBooleanExtra(AssistActivity.EXTRA_ASSIST, false) == true
        intent?.removeExtra(AssistActivity.EXTRA_ASSIST)
        if (!fromIntent && !AssistActivity.requested) return
        AssistActivity.requested = false
        assistPending = true
        AssistLog.add(activity, "Cadenza told to listen")
        // Heard by the app if it's running; otherwise it asks (takeAssist) as it starts. A page
        // still waking up can miss the event, so it's sent again until the request is taken.
        assistTries = 0
        main.removeCallbacks(assistAgain)
        trigger("assist", JSObject())
        main.postDelayed(assistAgain, 700)
    }

    private var assistTries = 0
    private val assistAgain: Runnable = object : Runnable {
        override fun run() {
            if (!assistPending) return
            if (++assistTries > 10) {
                AssistLog.add(activity, "the page never took the request")
                return
            }
            AssistLog.add(activity, "asked the page again")
            trigger("assist", JSObject())
            main.postDelayed(this, 700)
        }
    }

    override fun onNewIntent(intent: Intent) {
        noteAssist(intent)
    }

    /** Whether the assistant button opened Cadenza since last asked (then forgets it). */
    @Command
    fun takeAssist(invoke: Invoke) {
        activity.runOnUiThread {
            val pending = assistPending
            assistPending = false
            if (pending) AssistLog.add(activity, "app took the request at start")
            invoke.resolve(JSObject().put("pending", pending))
        }
    }

    /** The last assistant-button presses, step by step (see AssistLog). */
    @Command
    fun assistantLog(invoke: Invoke) {
        val lines = JSArray()
        AssistLog.lines(activity).forEach { lines.put(it) }
        invoke.resolve(JSObject().put("lines", lines))
    }

    @InvokeArg
    class NoteArgs {
        var step: String = ""
    }

    /** A step the app took on an assistant press (it heard the request, it started listening). */
    @Command
    fun assistantNote(invoke: Invoke) {
        AssistLog.add(activity, invoke.parseArgs(NoteArgs::class.java).step.take(80))
        invoke.resolve()
    }

    /** Whether Cadenza is the phone's digital assistant (Android 10+; false when unknown). */
    @Command
    fun assistantStatus(invoke: Invoke) {
        val held = if (Build.VERSION.SDK_INT >= 29) {
            activity.getSystemService(android.app.role.RoleManager::class.java)
                ?.isRoleHeld(android.app.role.RoleManager.ROLE_ASSISTANT) == true
        } else {
            false
        }
        invoke.resolve(JSObject().put("held", held))
    }

    /**
     * Opens Android's default-apps settings, where "Digital assistant app" is chosen (the
     * assistant role can't be granted from inside an app).
     */
    @Command
    fun openAssistantSettings(invoke: Invoke) {
        val tries = listOf(
            Intent(Settings.ACTION_MANAGE_DEFAULT_APPS_SETTINGS),
            Intent(Settings.ACTION_VOICE_INPUT_SETTINGS),
            Intent(Settings.ACTION_SETTINGS),
        )
        val opened = tries.any { i ->
            runCatching {
                activity.startActivity(i.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }.isSuccess
        }
        invoke.resolve(JSObject().put("opened", opened))
    }

    // Only while Cadenza is on screen.
    override fun onPause(activity: AppCompatActivity) {
        wake.setVisible(false)
    }

    override fun onResume(activity: AppCompatActivity) {
        // Brought to the front by the assistant button (no new intent arrives then).
        noteAssist(null)
        wake.setVisible(true)
    }

    override fun onDestroy(activity: AppCompatActivity) {
        // Never leave the phone's sounds muted if the app closes mid-listen.
        main.removeCallbacks(unmuteAll)
        main.removeCallbacks(unmuteMedia)
        mutedByUs.toList().forEach { unmute(it) }
        wake.destroy()
    }

    private fun micGranted(): Boolean =
        activity.checkSelfPermission(Manifest.permission.RECORD_AUDIO) ==
            PackageManager.PERMISSION_GRANTED

    /**
     * Listens once with the system speech recogniser, on the device where it can (Android 12+
     * with an on-device model; otherwise offline is preferred). Resolves with what was heard
     * ({ text, alternatives }), or { text: null, error } when nothing was. Push-to-talk: the
     * recogniser ends at a pause, or at `stopListening`.
     */
    @Command
    fun listen(invoke: Invoke) {
        if (!micGranted()) return requestPermissionForAlias("microphone", invoke, "micResult")
        activity.runOnUiThread { startListening(invoke) }
    }

    @PermissionCallback
    fun micResult(invoke: Invoke) {
        if (!micGranted()) {
            return invoke.resolve(
                JSObject().put("text", null).put("error", "Voice needs the microphone permission")
            )
        }
        activity.runOnUiThread { startListening(invoke) }
    }

    /** Stops a reply mid-sentence (a choice was tapped); its `speak` resolves. */
    @Command
    fun stopSpeaking(invoke: Invoke) {
        main.post {
            pendingSpeech?.let { settle(it.first) }
            pendingSpeech = null
        }
        tts?.stop()
        invoke.resolve()
    }

    /** Ends listening now (the button was released); the result arrives on `listen`. */
    @Command
    fun stopListening(invoke: Invoke) {
        activity.runOnUiThread { recognizer?.stopListening() }
        invoke.resolve()
    }

    /** Words a request doesn't end on: "play…", "put on the…", "by…". */
    private val trailing = setOf(
        "play", "put", "on", "to", "the", "by", "some", "add", "me", "a", "an", "listen",
        "shuffle", "and", "of", "from", "start", "queue",
    )

    private fun unfinished(text: String?): Boolean =
        text.isNullOrBlank() || text.trim().lowercase().split(' ').last() in trailing

    /** Set per listen: ends it with what was heard so far. */
    private var finishEarly: (SpeechRecognizer, String) -> Unit = { _, _ -> }

    private fun startListening(invoke: Invoke) {
        // The wake word's spotter gives up the microphone until the command is done.
        wake.pause()
        recognizer?.destroy()
        recognizer = null
        val onDevice = Build.VERSION.SDK_INT >= 31 &&
            SpeechRecognizer.isOnDeviceRecognitionAvailable(activity)
        if (!onDevice && !SpeechRecognizer.isRecognitionAvailable(activity)) {
            wake.resume()
            return invoke.resolve(
                JSObject().put("text", null)
                    .put("error", "This phone has no speech recogniser (install Google's speech services)")
            )
        }
        val r = if (onDevice) {
            SpeechRecognizer.createOnDeviceSpeechRecognizer(activity)
        } else {
            // Straight to the phone's own recogniser: once Cadenza is the assistant, the default
            // may be Cadenza's pass-through service, which would only hand it on again.
            activity.packageManager
                .queryIntentServices(Intent(android.speech.RecognitionService.SERVICE_INTERFACE), 0)
                .map { it.serviceInfo }
                .filter { it.packageName != activity.packageName }
                .maxByOrNull { it.packageName.startsWith("com.google") }
                ?.let {
                    SpeechRecognizer.createSpeechRecognizer(
                        activity,
                        android.content.ComponentName(it.packageName, it.name),
                    )
                }
                ?: SpeechRecognizer.createSpeechRecognizer(activity)
        }
        recognizer = r
        var done = false
        var lastPartial: String? = null
        var lastLevelAt = 0L
        // Ends as soon as the words stop changing, rather than waiting for the recogniser's own
        // silence timeout (seconds on many phones, then a late beep).
        val settleOnPartial = Runnable {
            val text = lastPartial
            if (!done && !text.isNullOrBlank()) {
                finishEarly(r, text)
            }
        }
        fun finish(result: JSObject) {
            if (done) return
            done = true
            main.removeCallbacks(settleOnPartial)
            PlaybackService.listening = false
            unhushBeeps()
            wake.resume()
            invoke.resolve(result.put("onDevice", onDevice))
            r.destroy()
            if (recognizer === r) recognizer = null
        }
        r.setRecognitionListener(object : RecognitionListener {
            override fun onReadyForSpeech(params: Bundle?) {
                // The opening beep plays about now.
                muteMediaFor(350)
            }
            override fun onBeginningOfSpeech() {}
            override fun onRmsChanged(rmsdB: Float) {
                // About 20 a second is plenty for the waves.
                val now = System.currentTimeMillis()
                if (now - lastLevelAt < 50) return
                lastLevelAt = now
                val level = ((rmsdB + 2f) / 12f).coerceIn(0f, 1f)
                trigger("voiceLevel", JSObject().put("level", level.toDouble()))
            }
            override fun onBufferReceived(buffer: ByteArray?) {}
            override fun onEndOfSpeech() {
                // The closing beep may come before the result does.
                muteMediaFor(1500)
                // The final result usually follows quickly; if not, what was heard so far will do
                // (later when it stops on "play…", which has more coming).
                main.removeCallbacks(settleOnPartial)
                main.postDelayed(settleOnPartial, if (unfinished(lastPartial)) 1800 else 600)
            }
            override fun onPartialResults(partial: Bundle?) {
                val text = partial?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    ?.firstOrNull()
                if (!text.isNullOrBlank()) {
                    trigger("voicePartial", JSObject().put("text", text))
                    if (text != lastPartial) {
                        lastPartial = text
                        main.removeCallbacks(settleOnPartial)
                        main.postDelayed(settleOnPartial, if (unfinished(text)) 2000 else 1000)
                    }
                }
            }
            override fun onEvent(eventType: Int, params: Bundle?) {}
            override fun onResults(results: Bundle?) {
                val all = results?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)
                    ?: arrayListOf()
                val alternatives = app.tauri.plugin.JSArray()
                all.forEach { alternatives.put(it) }
                finish(JSObject().put("text", all.firstOrNull()).put("alternatives", alternatives))
            }
            override fun onError(error: Int) {
                val message = when (error) {
                    SpeechRecognizer.ERROR_NO_MATCH, SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> null
                    SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> "Voice needs the microphone permission"
                    SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT ->
                        "Speech recognition needs a connection on this phone (no offline language pack)"
                    SpeechRecognizer.ERROR_RECOGNIZER_BUSY -> "The speech recogniser is busy"
                    SpeechRecognizer.ERROR_AUDIO -> "The microphone couldn't be read"
                    else -> "Speech recognition failed (error $error)"
                }
                finish(JSObject().put("text", null).put("error", message))
            }
        })
        val intent = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
            putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
            putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
            putExtra(RecognizerIntent.EXTRA_MAX_RESULTS, 3)
            putExtra(RecognizerIntent.EXTRA_CALLING_PACKAGE, activity.packageName)
            // Honoured by some recognisers; the partial-results timer above covers the rest.
            putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, 700L)
            putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_POSSIBLY_COMPLETE_SILENCE_LENGTH_MILLIS, 500L)
        }
        finishEarly = { rec, text ->
            if (rec === r) {
                val alternatives = app.tauri.plugin.JSArray()
                alternatives.put(text)
                finish(JSObject().put("text", text).put("alternatives", alternatives))
            }
        }
        PlaybackService.listening = true
        hushBeeps()
        r.startListening(intent)
    }

    /** Back from the first screen: to the background, not closed, so the music carries on. */
    @Command
    fun toBackground(invoke: Invoke) {
        activity.moveTaskToBack(true)
        invoke.resolve()
    }

    @Command
    fun pickFolder(invoke: Invoke) {
        startActivityForResult(invoke, Intent(Intent.ACTION_OPEN_DOCUMENT_TREE), "folderResult")
    }

    @ActivityCallback
    fun folderResult(invoke: Invoke, result: ActivityResult) {
        val uri = result.data?.data
        if (result.resultCode != Activity.RESULT_OK || uri == null) {
            return invoke.resolve(JSObject())
        }
        val path = treePath(uri)
        if (path == null) {
            invoke.reject("That folder isn't on this phone's storage. Choose a folder on the phone or its SD card.")
        } else {
            invoke.resolve(JSObject().put("path", path))
        }
    }

    /**
     * The file path of a folder chosen in the system picker: "primary:Music/Jazz" is
     * /storage/emulated/0/Music/Jazz, "1A2B-3C4D:Music" is /storage/1A2B-3C4D/Music. Folders from
     * other providers (cloud drives) have no path.
     */
    private fun treePath(uri: Uri): String? {
        if (uri.authority != "com.android.externalstorage.documents") return null
        val id = DocumentsContract.getTreeDocumentId(uri)
        val volume = id.substringBefore(':')
        val relative = id.substringAfter(':', "").trimEnd('/')
        @Suppress("DEPRECATION")
        val base = if (volume.equals("primary", ignoreCase = true)) {
            Environment.getExternalStorageDirectory().path
        } else {
            "/storage/$volume"
        }
        return if (relative.isEmpty()) base else "$base/$relative"
    }
}
