package dev.nyx.android.voice

import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.lifecycle.compose.LifecycleStartEffect
import androidx.lifecycle.compose.collectAsStateWithLifecycle
import dev.nyx.android.R
import dev.nyx.android.design.NyxSheet
import java.util.Locale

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
    accept: String = stringResource(R.string.voice_type),
    note: String? = stringResource(R.string.voice_note),
    language: Locale = Locale.getDefault(),
    speech: SpeechInput = rememberSpeech(language),
) {
    val microphone = rememberMicrophone()
    LaunchedEffect(microphone.access) {
        when (microphone.access) {
            Microphone.Access.Unknown -> microphone.ask()
            Microphone.Access.Granted -> speech.start()
            Microphone.Access.Denied -> Unit
        }
    }
    DisposableEffect(speech) { onDispose { speech.stop() } }
    // The microphone never stays open behind another app. What was heard to the end waits for the person.
    LifecycleStartEffect(speech) {
        onStopOrDispose {
            if (speech.state.value.phase in Open && microphone.access == Microphone.Access.Granted) {
                speech.stop()
                onDismiss()
            }
        }
    }

    val state by speech.state.collectAsStateWithLifecycle()
    NyxSheet(onDismiss, dims = false) { close ->
        if (microphone.access == Microphone.Access.Denied) {
            MicrophoneDenied(onCancel = { close {} }, onAllow = microphone::askAgain)
        } else {
            VoiceContent(
                state = state,
                language = remember(language) { languageName(language) },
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

private val Open = setOf(SpeechState.Phase.Starting, SpeechState.Phase.Listening)

@Composable
fun rememberSpeech(language: Locale): SpeechInput {
    val context = LocalContext.current
    return remember(context, language) { AndroidSpeech(context, language) }
}

/** "English (US)". */
fun languageName(locale: Locale): String {
    val language = locale.getDisplayLanguage(Locale.ENGLISH)
    return if (locale.country.isEmpty()) language else "$language (${locale.country})"
}

/** The language of a setting: null follows the phone. */
fun spokenLanguage(tag: String?): Locale = if (tag == null) Locale.getDefault() else Locale.forLanguageTag(tag)
