package app.cadenza.android

import android.app.Activity
import android.content.Intent
import android.os.Bundle

/**
 * The assistant button's trampoline: started by the assistant session (or, on phones that send
 * the plain ASSIST intent, by Android directly). Being on screen, it may bring Cadenza to the
 * front, with a flag the plugin turns into "start listening", then it gets out of the way.
 */
class AssistActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        AssistLog.add(this, "trampoline opened (${intent?.action ?: "from the session"})")
        // Android only brings a running Cadenza to the front, without handing it this intent's
        // extras, so the request is also left here for the plugin to pick up when it resumes.
        requested = true
        val open = packageManager.getLaunchIntentForPackage(packageName)
        if (open != null) {
            open.addFlags(
                Intent.FLAG_ACTIVITY_NEW_TASK or
                    Intent.FLAG_ACTIVITY_REORDER_TO_FRONT or
                    Intent.FLAG_ACTIVITY_SINGLE_TOP
            )
            open.putExtra(EXTRA_ASSIST, true)
            runCatching { startActivity(open) }
                .onSuccess { AssistLog.add(this, "Cadenza brought to the front") }
                .onFailure { AssistLog.add(this, "couldn't bring Cadenza forward: ${it.message}") }
        }
        CadenzaSession.current?.hideNow("Cadenza opened")
        finish()
    }

    companion object {
        const val EXTRA_ASSIST = "app.cadenza.android.ASSIST"

        /** Set by the assistant button; taken (once) by the plugin when Cadenza is in front. */
        @Volatile
        var requested = false
    }
}
