package dev.nyx.android.pair.scan

import android.Manifest
import android.content.Context
import android.content.Intent
import android.content.pm.PackageManager
import android.net.Uri
import android.os.SystemClock
import android.provider.Settings
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect

/** Nobody reads and answers a dialog faster than this. */
private const val NO_DIALOG_MS = 400L

/** The scan screen with the real camera and its permission. */
@Composable
fun ScanRoute(onCode: (String) -> Unit, onTypeInstead: () -> Unit) {
    val context = LocalContext.current
    var access by remember {
        mutableStateOf(if (context.mayUseCamera()) CameraAccess.Granted else CameraAccess.Asking)
    }
    // When the user pressed "Allow the camera", or null when the screen asked by itself.
    var pressedAt by remember { mutableStateOf<Long?>(null) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        access = if (granted) CameraAccess.Granted else CameraAccess.Denied
        // After a second refusal the system says no at once, without its dialog. Only its settings help then.
        val unasked = pressedAt?.let { SystemClock.elapsedRealtime() - it < NO_DIALOG_MS } == true
        if (!granted && unasked) context.openAppSettings()
    }

    LaunchedEffect(Unit) {
        if (access == CameraAccess.Asking) ask.launch(Manifest.permission.CAMERA)
    }
    // The user may have allowed it in the system settings meanwhile.
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        if (access == CameraAccess.Denied && context.mayUseCamera()) access = CameraAccess.Granted
    }

    ScanScreen(
        access = access,
        onBack = onTypeInstead,
        onTypeInstead = onTypeInstead,
        onAllowCamera = {
            pressedAt = SystemClock.elapsedRealtime()
            ask.launch(Manifest.permission.CAMERA)
        },
    ) {
        CameraViewfinder(onCode, onFailure = { access = CameraAccess.Broken }, Modifier.fillMaxSize())
    }
}

private fun Context.mayUseCamera(): Boolean =
    ContextCompat.checkSelfPermission(this, Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED

private fun Context.openAppSettings() {
    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
}
