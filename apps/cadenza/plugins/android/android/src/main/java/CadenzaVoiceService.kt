package app.cadenza.android

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.service.voice.VoiceInteractionService
import android.service.voice.VoiceInteractionSession
import android.service.voice.VoiceInteractionSessionService

/**
 * Cadenza as the phone's digital assistant, the standard way (as Gemini and others do it):
 * holding the power button shows a session over whatever is on screen, and the session opens
 * Cadenza listening. Nothing runs in the background between presses.
 *
 * The session starts [AssistActivity] (a see-through trampoline) as its assistant activity,
 * which is always allowed while the session shows; the trampoline, being on screen, then brings
 * Cadenza itself to the front. Starting Cadenza's main screen directly as an assistant activity
 * doesn't work: it lives in its own single task, which Android won't move into the assistant's.
 */
class CadenzaVoiceService : VoiceInteractionService() {
    override fun onReady() {
        super.onReady()
        AssistLog.add(this, "assistant service ready")
    }
}

class CadenzaSessionService : VoiceInteractionSessionService() {
    override fun onNewSession(args: Bundle?): VoiceInteractionSession = CadenzaSession(this)
}

class CadenzaSession(service: CadenzaSessionService) : VoiceInteractionSession(service) {
    private val main = Handler(Looper.getMainLooper())
    private val giveUp = Runnable { hideNow("timed out") }

    override fun onShow(args: Bundle?, showFlags: Int) {
        super.onShow(args, showFlags)
        AssistLog.add(context, "button pressed (session shown, flags $showFlags)")
        AssistActivity.requested = true
        current = this
        val trampoline = Intent(context, AssistActivity::class.java)
            .putExtra(AssistActivity.EXTRA_ASSIST, true)
        val started = if (Build.VERSION.SDK_INT >= 26) {
            runCatching { startAssistantActivity(trampoline) }
                .onFailure { AssistLog.add(context, "assistant activity refused: ${it.message}") }
                .isSuccess
        } else {
            false
        }
        if (started) {
            AssistLog.add(context, "assistant activity started")
        } else {
            runCatching {
                context.startActivity(trampoline.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
            }.onSuccess { AssistLog.add(context, "opened directly") }
                .onFailure { AssistLog.add(context, "couldn't open: ${it.message}") }
        }
        // The trampoline hides the session once Cadenza is on its way; never linger.
        main.postDelayed(giveUp, 4_000)
    }

    override fun onHide() {
        main.removeCallbacks(giveUp)
        if (current === this) current = null
        super.onHide()
    }

    fun hideNow(why: String) {
        main.removeCallbacks(giveUp)
        AssistLog.add(context, "session hidden ($why)")
        hide()
    }

    companion object {
        /** The session showing now, for the trampoline to hide. */
        @Volatile
        var current: CadenzaSession? = null
    }
}
