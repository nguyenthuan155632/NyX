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

    /** The one in use works on the phone itself, and there may be another that knows more languages. */
    private var onDevice = false

    override fun start() {
        listen(create())
    }

    private fun listen(new: SpeechRecognizer?) {
        stop()
        _state.value = SpeechState()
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

    private fun create(): SpeechRecognizer? {
        onDevice = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && SpeechRecognizer.isOnDeviceRecognitionAvailable(context)
        return if (onDevice && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) SpeechRecognizer.createOnDeviceSpeechRecognizer(context) else common()
    }

    private fun common(): SpeechRecognizer? =
        if (SpeechRecognizer.isRecognitionAvailable(context)) SpeechRecognizer.createSpeechRecognizer(context) else null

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

        override fun onError(error: Int) {
            val foreign = error == SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED || error == SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE
            if (recognizer === source && onDevice && foreign) {
                onDevice = false
                common()?.let { return listen(it) }
            }
            update { it.after(error) }
        }

        private fun SpeechState.after(error: Int): SpeechState {
            val silence = error == SpeechRecognizer.ERROR_NO_MATCH || error == SpeechRecognizer.ERROR_SPEECH_TIMEOUT
            return copy(
                phase = when {
                    // What was understood up to then is still worth having.
                    text.isNotEmpty() -> Phase.Heard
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
