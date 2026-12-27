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
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalContext
import androidx.core.content.ContextCompat
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import java.util.Locale

/** Nobody reads and answers a dialog faster than this. */
private const val NO_DIALOG_MS = 400L

/**
 * Listens and gives [onResult] the text once the user accepts it. The sheet asks for the microphone the first
 * time. [typedAs] turns what was said into what is typed and shows it; with null the words are taken as they are.
 * [accept] is the word on the button.
 */
@Composable
fun VoiceSheet(
    onResult: (String) -> Unit,
    onDismiss: () -> Unit,
    typedAs: ((String) -> String)? = ::spokenToTyped,
    accept: String = "Type it",
    note: String? = "It is typed, not run. Press ↵ yourself.",
    speech: SpeechInput = rememberSpeech(),
) {
    val context = LocalContext.current
    var access by remember {
        mutableStateOf(if (context.mayListen()) MicrophoneAccess.Granted else MicrophoneAccess.Asking)
    }
    // When the user pressed "Allow", or null when the sheet asked by itself.
    var pressedAt by remember { mutableStateOf<Long?>(null) }
    val ask = rememberLauncherForActivityResult(ActivityResultContracts.RequestPermission()) { granted ->
        access = if (granted) MicrophoneAccess.Granted else MicrophoneAccess.Denied
        // After a second refusal the system says no at once, without its dialog. Only its settings help then.
        val unasked = pressedAt?.let { SystemClock.elapsedRealtime() - it < NO_DIALOG_MS } == true
        if (!granted && unasked) context.openAppSettings()
    }

    LaunchedEffect(access) {
        when (access) {
            MicrophoneAccess.Asking -> ask.launch(Manifest.permission.RECORD_AUDIO)
            MicrophoneAccess.Granted -> speech.start()
            MicrophoneAccess.Denied -> Unit
        }
    }
    DisposableEffect(speech) { onDispose { speech.stop() } }
    // The user may have allowed it in the system settings meanwhile.
    LifecycleEventEffect(Lifecycle.Event.ON_RESUME) {
        if (access == MicrophoneAccess.Denied && context.mayListen()) access = MicrophoneAccess.Granted
    }

    val state by speech.state.collectAsStateWithLifecycle()
    CardSheet(onDismiss, dims = false) { close ->
        if (access == MicrophoneAccess.Denied) {
            MicrophoneDenied(
                onCancel = { close {} },
                onAllow = {
                    pressedAt = SystemClock.elapsedRealtime()
                    ask.launch(Manifest.permission.RECORD_AUDIO)
                },
            )
        } else {
            VoiceContent(
                state = state,
                language = remember { languageName(Locale.getDefault()) },
                typedAs = typedAs,
                accept = accept,
                note = note,
                onAgain = speech::start,
                onCancel = { close {} },
                onAccept = { text -> close { onResult(text) } },
            )
        }
    }
}

private enum class MicrophoneAccess { Asking, Granted, Denied }

@Composable
fun rememberSpeech(): SpeechInput {
    val context = LocalContext.current
    return remember(context) { AndroidSpeech(context) }
}

/** "English (US)". */
fun languageName(locale: Locale): String {
    val language = locale.getDisplayLanguage(Locale.ENGLISH)
    return if (locale.country.isEmpty()) language else "$language (${locale.country})"
}

private fun Context.mayListen(): Boolean =
    ContextCompat.checkSelfPermission(this, Manifest.permission.RECORD_AUDIO) == PackageManager.PERMISSION_GRANTED

private fun Context.openAppSettings() {
    startActivity(Intent(Settings.ACTION_APPLICATION_DETAILS_SETTINGS, Uri.fromParts("package", packageName, null)))
}
