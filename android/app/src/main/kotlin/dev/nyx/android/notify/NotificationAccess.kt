package dev.nyx.android.notify

import android.Manifest
import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.app.NotificationManagerCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect

/** Nobody reads and answers a dialog faster than this. */
private const val NO_DIALOG_MS = 400L

/** Whether Android lets the app notify, and the way to ask for it. */
class NotificationAccess(val allowed: Boolean, val ask: () -> Unit)

/** [onAnswer] gets what the user said to the dialog of the system. */
@Composable
fun rememberNotificationAccess(onAnswer: (Boolean) -> Unit = {}): NotificationAccess {
    val context = LocalContext.current
    var allowed by remember { mutableStateOf(context.mayNotify()) }
    var askedAt by remember { mutableLongStateOf(0L) }
    val dialog = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        allowed = granted
        // After a second refusal the system says no at once, without its dialog. Only its settings help then.
        if (!granted && SystemClock.elapsedRealtime() - askedAt < NO_DIALOG_MS) context.openNotificationSettings()
        onAnswer(granted)
    }
    // The user may have changed it in the system settings meanwhile.
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { allowed = context.mayNotify() }

    return NotificationAccess(allowed) {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            askedAt = SystemClock.elapsedRealtime()
            dialog.launch(Manifest.permission.POST_NOTIFICATIONS)
        } else {
            context.openNotificationSettings()
        }
    }
}

private fun Context.mayNotify() = NotificationManagerCompat.from(this).areNotificationsEnabled()

private fun Context.openNotificationSettings() = startActivity(
    Intent(Settings.ACTION_APP_NOTIFICATION_SETTINGS).putExtra(Settings.EXTRA_APP_PACKAGE, packageName),
)
