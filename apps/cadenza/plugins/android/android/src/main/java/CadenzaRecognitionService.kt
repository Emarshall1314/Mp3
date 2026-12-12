package app.cadenza.android

import android.content.ComponentName
import android.content.Intent
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognitionService
import android.speech.SpeechRecognizer

/**
 * Android requires an assistant app to offer a speech recognition service, and choosing an
 * assistant can make it the phone's default recogniser for other apps. Cadenza has no
 * recogniser of its own, so this one hands each request to the phone's own (Google's, or
 * whichever else is installed) and passes everything back unchanged.
 */
class CadenzaRecognitionService : RecognitionService() {
    private var inner: SpeechRecognizer? = null

    /** Another app's recognition service: Google's first. */
    private fun other(): ComponentName? {
        val found = packageManager.queryIntentServices(Intent(SERVICE_INTERFACE), 0)
            .map { it.serviceInfo }
            .filter { it.packageName != packageName }
            .sortedByDescending { it.packageName.startsWith("com.google") }
        return found.firstOrNull()?.let { ComponentName(it.packageName, it.name) }
    }

    override fun onStartListening(intent: Intent?, callback: Callback) {
        inner?.destroy()
        val target = other()
        if (target == null) {
            callback.error(SpeechRecognizer.ERROR_CLIENT)
            return
        }
        val r = SpeechRecognizer.createSpeechRecognizer(this, target)
        inner = r
        r.setRecognitionListener(object : RecognitionListener {
            override fun onReadyForSpeech(params: Bundle?) = callback.readyForSpeech(params ?: Bundle())
            override fun onBeginningOfSpeech() = callback.beginningOfSpeech()
            override fun onRmsChanged(rmsdB: Float) = callback.rmsChanged(rmsdB)
            override fun onBufferReceived(buffer: ByteArray?) {
                if (buffer != null) callback.bufferReceived(buffer)
            }
            override fun onEndOfSpeech() = callback.endOfSpeech()
            override fun onError(error: Int) = callback.error(error)
            override fun onResults(results: Bundle?) = callback.results(results ?: Bundle())
            override fun onPartialResults(partialResults: Bundle?) =
                callback.partialResults(partialResults ?: Bundle())
            override fun onEvent(eventType: Int, params: Bundle?) {}
        })
        r.startListening(intent ?: Intent())
    }

    override fun onStopListening(callback: Callback) {
        inner?.stopListening()
    }

    override fun onCancel(callback: Callback) {
        inner?.cancel()
    }

    override fun onDestroy() {
        inner?.destroy()
        inner = null
        super.onDestroy()
    }
}
