package app.cadenza.android

import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.service.voice.VoiceInteractionService
import android.service.voice.VoiceInteractionSession
import android.service.voice.VoiceInteractionSessionService

/**
 * Cadenza as the phone's digital assistant, the standard way (as Gemini and others do it):
 * holding the power button shows a session over whatever is on screen, and the session opens
 * Cadenza listening. Nothing runs in the background between presses.
 */
class CadenzaVoiceService : VoiceInteractionService()

class CadenzaSessionService : VoiceInteractionSessionService() {
    override fun onNewSession(args: Bundle?): VoiceInteractionSession = CadenzaSession(this)
}

class CadenzaSession(service: CadenzaSessionService) : VoiceInteractionSession(service) {
    override fun onShow(args: Bundle?, showFlags: Int) {
        super.onShow(args, showFlags)
        AssistActivity.requested = true
        val open = context.packageManager.getLaunchIntentForPackage(context.packageName)
        if (open != null) {
            open.addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK or
                    Intent.FLAG_ACTIVITY_REORDER_TO_FRONT or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP
            )
            open.putExtra(AssistActivity.EXTRA_ASSIST, true)
            // The assistant's own way to open its app over another one.
            runCatching {
                if (Build.VERSION.SDK_INT >= 26) startAssistantActivity(open) else context.startActivity(open)
            }.onFailure { runCatching { context.startActivity(open) } }
        }
        hide()
    }
}
