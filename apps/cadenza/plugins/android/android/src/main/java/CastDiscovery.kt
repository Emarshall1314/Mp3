package app.cadenza.android

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Build
import android.util.Log
import java.util.ArrayDeque
import kotlin.concurrent.thread

/**
 * Finds Cast devices with Android's own service discovery (NsdManager), alongside the core's
 * mDNS browser. Some phones never pass the core's multicast replies on; Android's system
 * resolver hears them regardless.
 *
 * The core asks for a search when the Cast sheet opens ([MediaBridge.waitCastSearch]); a search
 * runs for two minutes after the last ask. Devices found go to [MediaBridge.castFound].
 */
object CastDiscovery {
    private const val TAG = "CadenzaCast"
    private const val TYPE = "_googlecast._tcp"
    private const val RUN_MS = 120_000L

    private var watcher: Thread? = null

    @Synchronized
    fun watch(context: Context) {
        if (watcher != null) return
        val nsd = context.applicationContext.getSystemService(NsdManager::class.java) ?: return
        watcher = thread(isDaemon = true, name = "cadenza-cast-nsd") {
            var until = 0L
            var listener: NsdManager.DiscoveryListener? = null
            while (true) {
                val asked = try {
                    MediaBridge.waitCastSearch(5_000)
                } catch (_: UnsatisfiedLinkError) {
                    return@thread
                }
                val now = System.currentTimeMillis()
                if (asked) until = now + RUN_MS
                if (now < until && listener == null) {
                    listener = start(nsd)
                } else if (now >= until && listener != null) {
                    try {
                        nsd.stopServiceDiscovery(listener)
                    } catch (e: Exception) {
                        Log.w(TAG, "stop", e)
                    }
                    listener = null
                }
            }
        }
    }

    /** Names (as NSD reports them) to the device ids sent to the core, for losses. */
    private val ids = HashMap<String, String>()
    private val pending = ArrayDeque<NsdServiceInfo>()
    private var resolving = false

    private fun start(nsd: NsdManager): NsdManager.DiscoveryListener? {
        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) {
                MediaBridge.castNote("Android discovery started")
            }

            override fun onDiscoveryStopped(serviceType: String) {}

            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {
                MediaBridge.castNote("Android discovery failed ($errorCode)")
            }

            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}

            override fun onServiceFound(info: NsdServiceInfo) {
                synchronized(this@CastDiscovery) {
                    pending.add(info)
                    if (!resolving) next(nsd)
                }
            }

            override fun onServiceLost(info: NsdServiceInfo) {
                val id = synchronized(this@CastDiscovery) { ids.remove(info.serviceName) }
                if (id != null) MediaBridge.castLost(id)
            }
        }
        return try {
            nsd.discoverServices(TYPE, NsdManager.PROTOCOL_DNS_SD, listener)
            listener
        } catch (e: Exception) {
            MediaBridge.castNote("Android discovery failed (${e.message})")
            null
        }
    }

    /** Android resolves one service at a time; the rest wait their turn. */
    @Suppress("DEPRECATION")
    private fun next(nsd: NsdManager) {
        val info = pending.poll()
        if (info == null) {
            resolving = false
            return
        }
        resolving = true
        try {
            nsd.resolveService(info, object : NsdManager.ResolveListener {
                override fun onResolveFailed(info: NsdServiceInfo, errorCode: Int) {
                    MediaBridge.castNote("Couldn't resolve ${info.serviceName} ($errorCode)")
                    synchronized(this@CastDiscovery) { next(nsd) }
                }

                override fun onServiceResolved(info: NsdServiceInfo) {
                    found(info)
                    synchronized(this@CastDiscovery) { next(nsd) }
                }
            })
        } catch (e: Exception) {
            Log.w(TAG, "resolve", e)
            next(nsd)
        }
    }

    @Suppress("DEPRECATION")
    private fun found(info: NsdServiceInfo) {
        val host = if (Build.VERSION.SDK_INT >= 34) {
            info.hostAddresses.firstOrNull { it is java.net.Inet4Address } ?: info.hostAddresses.firstOrNull()
        } else {
            info.host
        } ?: return
        val attr = { k: String -> info.attributes[k]?.let { String(it, Charsets.UTF_8) } ?: "" }
        val id = attr("id").ifEmpty { info.serviceName }
        val name = attr("fn").ifEmpty { info.serviceName }
        synchronized(this) { ids[info.serviceName] = id }
        MediaBridge.castFound(id, name, attr("md"), host.hostAddress ?: return, info.port)
    }
}
