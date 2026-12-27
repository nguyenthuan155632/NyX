package dev.nyx.android.voice

import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.R
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.voice.SpeechState.Phase
import java.util.Locale

/**
 * Listens until the person taps Stop, and gives [onResult] the text, which goes into a field and is not sent. The sheet
 * asks for the microphone the first time. Whatever ends it but Cancel, what was said is not lost.
 *
 * A [command] is for a terminal, which has no field to read it over in: it stays here after Stop, as it will be typed.
 */
@Composable
fun VoiceSheet(
    onResult: (String) -> Unit,
    onDismiss: () -> Unit,
    @StringRes hint: Int = R.string.voice_say_text,
    command: Boolean = false,
    /** Of a [command]: whether the terminal takes it now. */
    ready: Boolean = true,
    voice: Voice = LocalVoice.current,
) {
    val speech = voice.speech
    val microphone = rememberMicrophone()
    val state by speech.state.collectAsStateWithLifecycle()
    val language = voice.language()
    // What the recogniser said for a text before this one is still there until it starts.
    // Only a command is still to be read after a turn of the phone. Any other text is in its field by then.
    var begun by if (command) rememberSaveable { mutableStateOf(false) } else remember { mutableStateOf(false) }
    var stopped by remember { mutableStateOf(false) }
    var given by remember { mutableStateOf(false) }
    val result by rememberUpdatedState(onResult)
    val dismiss by rememberUpdatedState(onDismiss)

    fun give() {
        val text = speech.state.value.text
        if (begun && !given && text.isNotBlank()) result(text)
        given = true
    }
    LaunchedEffect(microphone.access) {
        when (microphone.access) {
            Microphone.Access.Unknown -> microphone.ask()
            Microphone.Access.Granted -> if (!begun) {
                voice.speak()
                begun = true
            }
            Microphone.Access.Denied -> Unit
        }
    }
    // The page came back from a turn of the phone with what was heard, or from the end of the app without it.
    LaunchedEffect(Unit) { if (begun && !speech.state.value.isOpen && speech.state.value.text.isBlank()) dismiss() }
    DisposableEffect(speech) { onDispose { speech.stop() } }
    // The microphone never stays open behind another app.
    LifecycleStartEffect(speech) {
        onStopOrDispose {
            val open = speech.state.value.isOpen
            if (open) speech.stop()
            val said = speech.state.value.text.isNotBlank()
            // It may have ended by itself, with words that wait to be read over: a turn of the phone would lose them.
            if (begun && (open || !command && said)) {
                if (!command) give()
                if (!command || !said) {
                    dismiss()
                    // Nothing is drawn any more that would forget it, and the next sheet has to begin by itself.
                    begun = false
                }
            }
        }
    }
    // Nobody touches the phone while they speak to it, and a dark screen would end it.
    val view = LocalView.current
    DisposableEffect(view, state.isOpen) {
        view.keepScreenOn = state.isOpen
        onDispose { view.keepScreenOn = false }
    }

    NyxSheet(
        onDismiss = {
            speech.stop()
            if (!command) give()
            onDismiss()
        },
        dims = false,
    ) { close ->
        if (microphone.access == Microphone.Access.Denied) {
            MicrophoneDenied(onCancel = { close {} }, onAllow = microphone::askAgain)
            return@NyxSheet
        }
        LaunchedEffect(stopped, state.phase) {
            if (stopped && !command && state.phase == Phase.Heard) close {}
        }
        val typed: ((String) -> String)? = if (command && language.language == Locale.ENGLISH.language) ::spokenToTyped else null
        VoiceContent(
            state = if (begun) state else SpeechState(),
            language = remember(language) { languageName(language) },
            typedAs = typed,
            hint = hint,
            accept = stringResource(if (command) R.string.voice_type else R.string.voice_take),
            note = if (command) stringResource(if (ready) R.string.voice_note else R.string.voice_wait) else null,
            ready = ready,
            actions = VoiceActions(
                onStop = {
                    stopped = true
                    speech.finish()
                },
                onAgain = {
                    stopped = false
                    // With words there it goes on behind them.
                    voice.speak(keep = state.text.isNotEmpty())
                },
                onCancel = {
                    given = true
                    close {}
                },
                onAccept = { text ->
                    if (!command) {
                        close {}
                    } else {
                        given = true
                        close { onResult(text) }
                    }
                },
            ),
        )
    }
}
