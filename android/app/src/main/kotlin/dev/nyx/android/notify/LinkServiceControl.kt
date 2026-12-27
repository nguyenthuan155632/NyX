package dev.nyx.android.notify

import android.app.Activity
import android.app.Application
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Bundle
import android.util.Log
import androidx.core.content.ContextCompat
import dev.nyx.android.link.NyxLink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * Starts [LinkService] while a Mac is paired: at the moment of pairing, and whenever the app starts with a
 * pairing stored, by the user or after a restart of the phone.
 */
class LinkServiceControl(private val app: Application, private val link: NyxLink, scope: CoroutineScope) {
    init {
        scope.launch {
            link.state.map { it.isPaired }.distinctUntilChanged().collect { paired -> if (paired) start() }
        }
        // Android refuses a start from the background. Coming to the front is the next chance.
        app.registerActivityLifecycleCallbacks(object : Application.ActivityLifecycleCallbacks {
            override fun onActivityStarted(activity: Activity) {
                if (link.state.value.isPaired) start()
            }

            override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit
            override fun onActivityResumed(activity: Activity) = Unit
            override fun onActivityPaused(activity: Activity) = Unit
            override fun onActivityStopped(activity: Activity) = Unit
            override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit
            override fun onActivityDestroyed(activity: Activity) = Unit
        })
    }

    private fun start() {
        try {
            ContextCompat.startForegroundService(app, Intent(app, LinkService::class.java))
        } catch (error: IllegalStateException) {
            Log.w("NyX", "The link is not kept open yet: the app is in the background", error)
        }
    }
}

/**
 * Wakes the app after the phone restarted or the app was updated. There is nothing more to do here: the app
 * starts, finds the pairing, and [LinkServiceControl] starts the service.
 */
class StartReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != Intent.ACTION_BOOT_COMPLETED && intent.action != Intent.ACTION_MY_PACKAGE_REPLACED) return
        Log.i("NyX", "Started by the phone: ${intent.action}")
    }
}
