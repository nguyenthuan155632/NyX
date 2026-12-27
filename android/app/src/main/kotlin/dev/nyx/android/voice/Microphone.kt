package dev.nyx.android.voice

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.SystemClock
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Stable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect

/** Nobody reads and answers a dialog faster than this. */
private const val NO_DIALOG_MS = 400L

/** Whether the app may listen, and the way to ask for it. */
@Stable
class Microphone internal constructor(private val context: Context) {
    enum class Access { Unknown, Granted, Denied }

    var access by mutableStateOf(if (context.mayListen()) Access.Granted else Access.Unknown)
        private set
    internal var launch: () -> Unit = {}

    // When the user pressed "Allow", or null when the app asked by itself.
    private var pressedAt: Long? = null

    fun ask() = launch()

    fun askAgain() {
        pressedAt = SystemClock.elapsedRealtime()
        launch()
    }

    internal fun answered(granted: Boolean) {
        access = if (granted) Access.Granted else Access.Denied
        // After a second refusal the system says no at once, without its dialog. Only its settings help then.
        val unasked = pressedAt?.let { SystemClock.elapsedRealtime() - it < NO_DIALOG_MS } == true
        if (!granted && unasked) context.openAppSettings()
    }

    /** The user may have allowed it in the system settings meanwhile. */
    internal fun look() {
        if (access == Access.Denied && context.mayListen()) access = Access.Granted
    }
}

@Composable
fun rememberMicrophone(): Microphone {
    val context = LocalContext.current
    val microphone = remember(context) { Microphone(context) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission(), microphone::answered)
    microphone.launch = { ask.launch(Manifest.permission.RECORD_AUDIO) }
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) { microphone.look() }
    return microphone
}

private fun Context.mayListen(): Boolean =
    ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

private fun Context.openAppSettings() {
    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
}
