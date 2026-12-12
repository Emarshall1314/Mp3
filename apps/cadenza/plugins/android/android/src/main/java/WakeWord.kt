package app.cadenza.android

import android.content.Context
import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import org.vosk.LibVosk
import org.vosk.LogLevel
import org.vosk.Model
import org.vosk.Recognizer
import org.vosk.android.RecognitionListener
import org.vosk.android.SpeechService
import java.io.File
import java.io.FileOutputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.zip.ZipInputStream

/**
 * The optional wake word, "Hey Cadenza": a keyword spotter that runs entirely on the phone (Vosk,
 * Apache-2.0, with its small English model). The recogniser is limited to a grammar of the wake
 * phrase, so it can't transcribe anything else; nothing it hears leaves the phone or is kept.
 *
 * It listens only while Cadenza is open on screen and the owner has turned it on. When it hears
 * the phrase it stops (freeing the microphone) and calls [onHeard]; the app then listens for the
 * command with the system recogniser, exactly as push-to-talk does, and calls [resume] after.
 *
 * The model (about 40 MB) is downloaded once, the first time the wake word is turned on, from
 * Alpha Cephei's model page, and kept in the app's private files.
 */
class WakeWord(
    private val context: Context,
    private val onHeard: () -> Unit,
    /** "off", "downloading" (with done/total bytes), "listening", "paused" or "error" (with a message). */
    private val onState: (state: String, done: Long, total: Long, error: String?) -> Unit,
) {
    private val main = Handler(Looper.getMainLooper())
    private var model: Model? = null
    private var service: SpeechService? = null
    private var loading = false

    /** The owner's setting. */
    var enabled = false
        private set
    /** Cadenza is on screen. */
    private var visible = true
    /** Push-to-talk (or the command after the wake word) has the microphone. */
    private var busy = false

    fun setEnabled(on: Boolean) {
        enabled = on
        update()
    }

    fun setVisible(on: Boolean) {
        visible = on
        update()
    }

    /** The microphone is needed for a command: stop until [resume]. */
    fun pause() {
        busy = true
        update()
    }

    fun resume() {
        busy = false
        update()
    }

    private fun update() {
        val want = enabled && visible && !busy
        if (!want) {
            stopService()
            onState(if (enabled) "paused" else "off", 0, 0, null)
            return
        }
        if (service != null) return
        val m = model
        if (m != null) return start(m)
        if (loading) return
        loading = true
        Thread {
            val result = runCatching { loadModel() }
            main.post {
                loading = false
                result.onSuccess {
                    model = it
                    update()
                }.onFailure {
                    enabled = false
                    onState("error", 0, 0, it.message ?: "The wake word model couldn't be loaded")
                }
            }
        }.start()
    }

    private fun start(m: Model) {
        try {
            val rec = Recognizer(m, RATE, GRAMMAR)
            val s = SpeechService(rec, RATE)
            s.startListening(object : RecognitionListener {
                override fun onPartialResult(hypothesis: String?) = check(hypothesis, "partial")
                override fun onResult(hypothesis: String?) = check(hypothesis, "text")
                override fun onFinalResult(hypothesis: String?) = check(hypothesis, "text")
                override fun onError(e: Exception?) {
                    stopService()
                    enabled = false
                    onState("error", 0, 0, e?.message ?: "The microphone couldn't be read")
                }
                override fun onTimeout() {}
            })
            service = s
            onState("listening", 0, 0, null)
        } catch (e: Exception) {
            enabled = false
            onState("error", 0, 0, e.message ?: "The wake word couldn't start")
        }
    }

    private fun check(hypothesis: String?, field: String) {
        if (hypothesis == null || service == null) return
        val text = runCatching { JSONObject(hypothesis).optString(field) }.getOrDefault("")
        if (!heard(text)) return
        // Free the microphone for the command, then hand over.
        busy = true
        stopService()
        onState("paused", 0, 0, null)
        onHeard()
    }

    private fun stopService() {
        service?.let {
            it.stop()
            it.shutdown()
        }
        service = null
    }

    fun destroy() {
        stopService()
        model?.close()
        model = null
    }

    /** The unzipped model, downloading it the first time. Runs off the main thread. */
    private fun loadModel(): Model {
        LibVosk.setLogLevel(LogLevel.WARNINGS)
        val dir = File(context.filesDir, MODEL)
        val ready = File(dir, ".complete")
        if (!ready.exists()) {
            dir.deleteRecursively()
            val zip = File(context.cacheDir, "$MODEL.zip")
            download(zip)
            unzip(zip, context.filesDir)
            zip.delete()
            if (!File(dir, "am").isDirectory) error("The wake word model download was incomplete")
            ready.writeText("ok")
        }
        return Model(dir.path)
    }

    private fun download(to: File) {
        val conn = URL(URL_MODEL).openConnection() as HttpURLConnection
        conn.connectTimeout = 15_000
        conn.readTimeout = 30_000
        try {
            if (conn.responseCode != 200) {
                error("Couldn't download the wake word model (HTTP ${conn.responseCode})")
            }
            val total = conn.contentLengthLong
            var done = 0L
            var last = 0L
            main.post { onState("downloading", 0, total, null) }
            conn.inputStream.use { input ->
                FileOutputStream(to).use { out ->
                    val buf = ByteArray(64 * 1024)
                    while (true) {
                        val n = input.read(buf)
                        if (n < 0) break
                        out.write(buf, 0, n)
                        done += n
                        if (done - last > 512 * 1024) {
                            last = done
                            val d = done
                            main.post { onState("downloading", d, total, null) }
                        }
                    }
                }
            }
        } catch (e: java.io.IOException) {
            error("Couldn't download the wake word model: is the phone online? (${e.message})")
        } finally {
            conn.disconnect()
        }
    }

    private fun unzip(zip: File, into: File) {
        val root = into.canonicalPath + File.separator
        ZipInputStream(zip.inputStream().buffered()).use { z ->
            while (true) {
                val entry = z.nextEntry ?: break
                val out = File(into, entry.name)
                // Nothing outside the app's files, whatever the archive says.
                if (!out.canonicalPath.startsWith(root)) error("Unexpected file in the model archive")
                if (entry.isDirectory) {
                    out.mkdirs()
                } else {
                    out.parentFile?.mkdirs()
                    FileOutputStream(out).use { z.copyTo(it) }
                }
            }
        }
    }

    companion object {
        private const val RATE = 16000.0f
        const val MODEL = "vosk-model-small-en-us-0.15"
        private const val URL_MODEL = "https://alphacephei.com/vosk/models/$MODEL.zip"

        /**
         * What the spotter can hear. "Cadence" is there in case the small model's vocabulary
         * lacks "cadenza"; anything else is "[unk]".
         */
        private const val GRAMMAR =
            "[\"hey cadenza\", \"hey cadence\", \"cadenza\", \"cadence\", \"hey\", \"[unk]\"]"

        private val PHRASE = Regex("""\bhey (cadenza|cadence)\b""")

        /** Whether recognised text is the wake phrase ("hey" alone isn't). */
        fun heard(text: String): Boolean = PHRASE.containsMatchIn(text.lowercase())
    }
}
