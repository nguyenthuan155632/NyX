package dev.nyx.android.link.real

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.net.wifi.WifiManager
import android.os.Build
import android.util.Log
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.coroutines.withTimeoutOrNull
import java.net.Inet4Address
import java.net.InetAddress
import kotlin.coroutines.resume

/** Finds Macs that run NyX. */
internal fun interface Discovery {
    /** Looks for as long as it is collected. Each element has the addresses of one Mac, as `host:port`. */
    fun macs(): Flow<List<String>>
}

private const val SERVICE = "_nyx-remote._tcp"

/** The attribute of the service with the hosts of the Mac, named as in the pairing link. */
private const val HOSTS = "h"
private const val RESOLVE_MS = 3_000L
private const val TAG = "NyxLink"

/** The Macs that announce themselves on the local network. A search that cannot start finds nothing. */
internal class NetworkDiscovery(context: Context) : Discovery {
    private val nsd = context.getSystemService(NsdManager::class.java)
    private val wifi = context.applicationContext.getSystemService(WifiManager::class.java)

    override fun macs(): Flow<List<String>> = callbackFlow {
        val found = Channel<NsdServiceInfo>(Channel.UNLIMITED)
        val listener = object : NsdManager.DiscoveryListener {
            override fun onServiceFound(info: NsdServiceInfo) {
                found.trySend(info)
            }

            override fun onStartDiscoveryFailed(type: String, error: Int) {
                Log.w(TAG, "Looking for Macs did not start: $error")
                close()
            }

            override fun onStopDiscoveryFailed(type: String, error: Int) = Unit
            override fun onDiscoveryStarted(type: String) = Unit
            override fun onDiscoveryStopped(type: String) = Unit
            override fun onServiceLost(info: NsdServiceInfo) = Unit
        }
        // Without it the Wi-Fi of some phones drops the answers.
        val multicast = wifi.createMulticastLock("nyx-discovery").apply {
            setReferenceCounted(false)
            acquire()
        }
        nsd.discoverServices(SERVICE, NsdManager.PROTOCOL_DNS_SD, listener)
        launch {
            // One at a time: older versions of Android refuse a second while one is under way.
            for (info in found) {
                val addrs = nsd.resolve(info)?.let(::addresses).orEmpty()
                if (addrs.isNotEmpty()) send(addrs)
            }
        }
        awaitClose {
            try {
                nsd.stopServiceDiscovery(listener)
            } catch (e: IllegalArgumentException) {
                Log.d(TAG, "Looking for Macs had ended already")
            }
            multicast.release()
        }
    }
}

/** Null when the Mac went away before it said where it is. */
@Suppress("DEPRECATION") // Its successor is only in Android 14 and later.
private suspend fun NsdManager.resolve(info: NsdServiceInfo): NsdServiceInfo? = withTimeoutOrNull(RESOLVE_MS) {
    suspendCancellableCoroutine<NsdServiceInfo?> { waiting ->
        resolveService(
            info,
            object : NsdManager.ResolveListener {
                override fun onServiceResolved(info: NsdServiceInfo) = waiting.resume(info)

                override fun onResolveFailed(info: NsdServiceInfo, error: Int) {
                    Log.w(TAG, "A Mac did not say where it is: $error")
                    waiting.resume(null)
                }
            },
        )
    }
}

@Suppress("DEPRECATION")
private fun addresses(info: NsdServiceInfo): List<String> {
    val hosts = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.UPSIDE_DOWN_CAKE) {
        info.hostAddresses
    } else {
        listOfNotNull(info.host)
    }
    val more = info.attributes[HOSTS]?.decodeToString().orEmpty()
    return (dialable(hosts, info.port) + announced(more, info.port)).distinct()
}

/**
 * The hosts a Mac lists itself, as `<host>,<host>`. The one of Tailscale among them is the way in where the
 * phone does not reach the Wi-Fi past its VPN, and once it has left the network.
 */
internal fun announced(hosts: String, port: Int): List<String> =
    hosts.split(',').map(String::trim).filter(::isHost).map { hostPort(it, port) }

/** IPv4 first. Link-local addresses are left out: they need the name of an interface, which changes. */
internal fun dialable(hosts: List<InetAddress>, port: Int): List<String> = hosts
    .filterNot { it.isLinkLocalAddress || it.isAnyLocalAddress }
    .sortedBy { it !is Inet4Address }
    .mapNotNull { it.hostAddress }
    .distinct()
    .map { hostPort(it, port) }
