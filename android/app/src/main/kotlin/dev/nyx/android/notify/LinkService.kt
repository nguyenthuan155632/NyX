package dev.nyx.android.notify

import android.app.KeyguardManager
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import androidx.core.app.ServiceCompat
import androidx.core.content.ContextCompat
import androidx.core.content.getSystemService
import dev.nyx.android.AppContainer
import dev.nyx.android.NyxApplication
import dev.nyx.android.link.Feature
import dev.nyx.android.link.LinkState
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.combine
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.flow.filterNotNull
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch

/**
 * Keeps the app, and with it the link to the Mac, alive while the app is not on the screen, and turns what the
 * link tells into notifications. [LinkServiceControl] starts it while a Mac is paired; it stops itself when
 * none is.
 */
class LinkService : Service() {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    private lateinit var container: AppContainer
    private lateinit var board: NoticeBoard

    private val lock = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) {
            board.locked = when (intent.action) {
                // It is sent as the lock goes, when Android may still call the phone locked.
                Intent.ACTION_USER_PRESENT -> false
                else -> isLocked(screenOff = intent.action == Intent.ACTION_SCREEN_OFF)
            }
        }
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onCreate() {
        super.onCreate()
        container = (application as NyxApplication).container
        board = container.notices
        // First of all: Android stops an app that promised a foreground service and is slow to show one.
        goForeground()

        val locking = IntentFilter(Intent.ACTION_SCREEN_OFF).apply {
            addAction(Intent.ACTION_USER_PRESENT)
            // A screen that is touched again soon enough was never locked, and nobody says that it is unlocked.
            addAction(Intent.ACTION_SCREEN_ON)
        }
        // What says that the phone was unlocked is an app of its own to Android. No other may send any of these.
        ContextCompat.registerReceiver(this, lock, locking, ContextCompat.RECEIVER_EXPORTED)
        board.locked = isLocked(screenOff = false)

        scope.launch { watchLink() }
        scope.launch { watchWorkspace() }
        scope.launch { board.endLeftSending() }
        scope.launch {
            // One whose picture is still on its way must not come up after the Mac is gone.
            container.link.state.map { it.isPaired }.distinctUntilChanged().collectLatest { paired ->
                if (paired) container.link.sample.collectLatest { board.notes.follow(container.look) }
            }
        }
        scope.launch {
            // Only of a Mac that has them: another one would be asked in vain.
            combine(container.link.state, container.link.features, container.link.sample) { state, features, sample -> Triple(state.isPaired, features, sample) }
                .distinctUntilChanged()
                .collectLatest { (paired, features, _) ->
                    // Null only says that the Mac was not reached yet.
                    if (paired && features?.contains(Feature.Council) == true) board.councils.follow(container.council)
                    else if (!paired || features != null) board.councils.clear()
                }
        }
        scope.launch {
            container.settings.settings.map { it.notifications }.distinctUntilChanged().drop(1).collect { board.redraw() }
        }
        scope.launch { board.openPane.filterNotNull().collect(board::opened) }
    }

    // After a stop by the system it comes back by itself, and finds the pairing again through the link.
    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        goForeground()
        return START_STICKY
    }

    override fun onDestroy() {
        unregisterReceiver(lock)
        scope.cancel()
        super.onDestroy()
    }

    private suspend fun watchLink() = container.link.state.collectLatest { state ->
        if (!state.isPaired) {
            board.clearAll()
            ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
            stopSelf()
            return@collectLatest
        }
        goForeground()
        if (state is LinkState.Reconnecting || state is LinkState.VersionMismatch || state is LinkState.NotKnown) {
            // Most drops are over in a moment and not worth a word.
            delay(OFFLINE_AFTER_MS)
            board.offline()
        } else {
            board.online()
        }
    }

    private suspend fun watchWorkspace() {
        var before: Snapshot? = null
        var wasOpen: Long? = null
        var run = container.link.run.value.number
        combine(container.link.workspace, container.asks.asks, board.openPane) { _, _, _ -> }.conflate().collect {
            // A question and its details arrive one after the other. This takes them together.
            // A page that is only turned, or gives way to the other side of its pane, is back in a moment.
            delay(if (board.openPane.value == wasOpen) SETTLE_MS else LEAVE_MS)
            val after = board.snapshot()
            if (after.workspace == null) return@collect
            // NyX was started again: the same numbers are other panes now.
            val now = container.link.run.value.number
            if (now != run && before != null) {
                board.clearPanes()
                before = null
            }
            run = now
            val open = board.openPane.value
            val changes = noticeChanges(before, after, container.settings.settings.value.notifications, open, wasOpen)
            board.apply(changes, first = before == null)
            before = after
            wasOpen = open
        }
    }

    private fun goForeground() {
        val state = container.link.state.value
        val notification = NoticeBuilder(this) { container.settings.settings.value.theme }.connection(state)
        val type = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.Q) {
            ServiceInfo.FOREGROUND_SERVICE_TYPE_CONNECTED_DEVICE
        } else {
            0
        }
        ServiceCompat.startForeground(this, NoticeBoard.CONNECTION, notification, type)
    }

    /** With the screen off the phone is about to be locked, if it has a lock at all. */
    private fun isLocked(screenOff: Boolean): Boolean {
        val keyguard = getSystemService<KeyguardManager>() ?: return false
        return if (screenOff) keyguard.isDeviceSecure else keyguard.isDeviceLocked || keyguard.isDeviceSecure && keyguard.isKeyguardLocked
    }

    companion object {
        const val OFFLINE_AFTER_MS = 30_000L
        const val SETTLE_MS = 100L
        const val LEAVE_MS = 600L
    }
}

/** The name of the paired Mac, or null while there is none. */
val LinkState.pairedMac: String?
    get() = when (this) {
        is LinkState.JustPaired -> macName
        is LinkState.Connected -> macName
        is LinkState.Reconnecting -> macName
        is LinkState.VersionMismatch -> macName
        is LinkState.NotKnown -> macName
        else -> null
    }

val LinkState.isPaired: Boolean get() = pairedMac != null
