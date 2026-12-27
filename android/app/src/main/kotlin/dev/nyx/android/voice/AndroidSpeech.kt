package dev.nyx.android.voice

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import dev.nyx.android.voice.SpeechState.Phase
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.coroutines.flow.update
import java.util.Locale

/** The speech recognition of the phone. It works on the phone itself where the phone can. */
class AndroidSpeech(private val context: Context, private val language: Locale = Locale.getDefault()) : SpeechInput {
    private val _state = MutableStateFlow(SpeechState())
    override val state: StateFlow<SpeechState> = _state.asStateFlow()

    private var recognizer: SpeechRecognizer? = null

    override fun start() {
        stop()
        _state.value = SpeechState()
        val new = create()
        if (new == null) {
            _state.value = SpeechState(Phase.Missing)
            return
        }
        recognizer = new
        new.setRecognitionListener(Listener(new))
        new.startListening(
            Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
                .putExtra(RecognizerIntent.EXTRA_LANGUAGE, language.toLanguageTag())
                .putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
                .putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
                // A command is said with pauses to think in it.
                .putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, PAUSE_MS)
                .putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_POSSIBLY_COMPLETE_SILENCE_LENGTH_MILLIS, PAUSE_MS),
        )
    }

    override fun stop() {
        recognizer?.destroy()
        recognizer = null
    }

    private fun create(): SpeechRecognizer? = when {
        Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && SpeechRecognizer.isOnDeviceRecognitionAvailable(context) ->
            SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
        SpeechRecognizer.isRecognitionAvailable(context) -> SpeechRecognizer.createSpeechRecognizer(context)
        else -> null
    }

    /** Hears only from the [source] that is in use: an old one may still have something to say. */
    private inner class Listener(private val source: SpeechRecognizer) : RecognitionListener {
        private fun update(change: (SpeechState) -> SpeechState) {
            if (recognizer === source) _state.update(change)
        }

        override fun onReadyForSpeech(params: Bundle?) = update { it.copy(phase = Phase.Listening) }

        override fun onBeginningOfSpeech() = Unit

        // Quiet is about -2 and a loud voice about 10.
        override fun onRmsChanged(rmsdB: Float) = update { it.louder((rmsdB + 2) / 12) }

        override fun onPartialResults(partialResults: Bundle?) {
            val text = partialResults.text() ?: return
            update { it.copy(text = text) }
        }

        override fun onResults(results: Bundle?) = update {
            val text = results.text() ?: it.text
            it.copy(phase = if (text.isEmpty()) Phase.NothingHeard else Phase.Heard, text = text)
        }

        override fun onError(error: Int) = update {
            val silence = error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT
            it.copy(
                phase = when {
                    // What was understood up to then is still worth having.
                    it.text.isNotEmpty() -> Phase.Heard
                    silence -> Phase.NothingHeard
                    else -> Phase.Failed
                },
            )
        }

        override fun onBufferReceived(buffer: ByteArray?) = Unit
        override fun onEndOfSpeech() = Unit
        override fun onEvent(eventType: Int, params: Bundle?) = Unit
    }

    private fun Bundle?.text(): String? =
        this?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()?.trim()?.takeIf { it.isNotEmpty() }

    private companion object {
        const val PAUSE_MS = 3_000L
    }
}
