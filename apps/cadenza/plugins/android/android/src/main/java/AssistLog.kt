package app.cadenza.android

import android.content.Context
import java.text.SimpleDateFormat
import java.util.Date
import java.util.Locale

/**
 * What happened on the last few assistant-button presses, step by step, kept on the device (in
 * the app's own preferences) and shown in Settings → Voice. Nothing personal: step names only.
 */
object AssistLog {
    private const val PREFS = "cadenza_assist"
    private const val KEY = "log"
    private const val KEEP = 40

    fun add(context: Context, step: String) {
        runCatching {
            val prefs = context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            val time = SimpleDateFormat("HH:mm:ss", Locale.US).format(Date())
            val lines = (prefs.getString(KEY, "") ?: "").lines().filter { it.isNotBlank() } + "$time $step"
            prefs.edit().putString(KEY, lines.takeLast(KEEP).joinToString("\n")).apply()
        }
    }

    fun lines(context: Context): List<String> =
        (context.applicationContext.getSharedPreferences(PREFS, Context.MODE_PRIVATE)
            .getString(KEY, "") ?: "").lines().filter { it.isNotBlank() }
}
