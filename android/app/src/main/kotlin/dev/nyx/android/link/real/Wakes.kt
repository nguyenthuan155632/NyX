package dev.nyx.android.link.real

import android.app.Activity
import android.app.Application
import android.net.ConnectivityManager
import android.net.Network
import android.net.NetworkCapabilities
import android.net.NetworkRequest
import android.os.Bundle
import kotlinx.coroutines.channels.awaitClose
import kotlinx.coroutines.flow.Flow
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.callbackFlow
import kotlinx.coroutines.flow.conflate

/**
 * Says when it is worth to look after the connection at once: a network came or went, Tailscale included, or
 * the app is in front again.
 */
internal fun wakes(app: Application): Flow<Unit> = callbackFlow {
    val connectivity = app.getSystemService(ConnectivityManager::class.java)
    val networks = object : ConnectivityManager.NetworkCallback() {
        override fun onAvailable(network: Network) {
            trySend(Unit)
        }

        override fun onLost(network: Network) {
            trySend(Unit)
        }
    }
    val screens = object : Application.ActivityLifecycleCallbacks {
        override fun onActivityStarted(activity: Activity) {
            trySend(Unit)
        }

        override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit
        override fun onActivityResumed(activity: Activity) = Unit
        override fun onActivityPaused(activity: Activity) = Unit
        override fun onActivityStopped(activity: Activity) = Unit
        override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit
        override fun onActivityDestroyed(activity: Activity) = Unit
    }
    // Any network will do, also one without the internet; a VPN is left out unless asked for.
    val any = NetworkRequest.Builder()
        .removeCapability(NetworkCapabilities.NET_CAPABILITY_NOT_VPN)
        .build()
    connectivity.registerNetworkCallback(any, networks)
    app.registerActivityLifecycleCallbacks(screens)
    awaitClose {
        connectivity.unregisterNetworkCallback(networks)
        app.unregisterActivityLifecycleCallbacks(screens)
    }
}.conflate()

/** Whether the app is on the screen. It listens from this call on, so that nothing is missed. */
internal fun inFront(app: Application): StateFlow<Boolean> {
    val shown = MutableStateFlow(false)
    app.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
        private var started = 0

        override fun onActivityStarted(activity: Activity) {
            shown.value = ++started > 0
        }

        override fun onActivityStopped(activity: Activity) {
            shown.value = --started > 0
        }

        override fun onActivityCreated(activity: Activity, state: Bundle?) = Unit
        override fun onActivityResumed(activity: Activity) = Unit
        override fun onActivityPaused(activity: Activity) = Unit
        override fun onActivitySaveInstanceState(activity: Activity, state: Bundle) = Unit
        override fun onActivityDestroyed(activity: Activity) = Unit
    })
    return shown
}
