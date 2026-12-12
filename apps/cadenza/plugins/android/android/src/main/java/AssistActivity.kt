package app.cadenza.android

import android.app.Activity
import android.content.Intent
import android.os.Bundle

/**
 * Cadenza as the phone's digital assistant: holding the power button (or the home button, or
 * the assistant gesture) lands here when Cadenza is chosen in Settings → Apps → Default apps →
 * Digital assistant app. It brings Cadenza to the front with a flag the plugin turns into
 * "start listening", then gets out of the way.
 */
class AssistActivity : Activity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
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
            startActivity(open)
        }
        finish()
    }

    companion object {
        const val EXTRA_ASSIST = "app.cadenza.android.ASSIST"

        /** Set by the assistant button; taken (once) by the plugin when Cadenza is in front. */
        @Volatile
        var requested = false
    }
}
