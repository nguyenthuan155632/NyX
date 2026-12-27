package dev.nyx.android.voice

import android.content.Context
import android.content.Intent
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.speech.RecognitionListener
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.util.Log
import dev.nyx.android.voice.Recognisers.Place

/** The speech recognition of Android. It works on the phone itself where the phone can. */
class AndroidRecognisers(private val context: Context) : Recognisers {
    private val hush = Hush(context)

    override fun all(): List<Place> {
        val phone = Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && SpeechRecognizer.isOnDeviceRecognitionAvailable(context)
        val network = SpeechRecognizer.isRecognitionAvailable(context)
        return buildList {
            if (phone) add(Place.Phone)
            if (network) add(Place.Network)
        }
    }

    override fun open(place: Place): Recogniser? = try {
        val recognizer = if (place == Place.Phone && Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
            SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
        } else {
            SpeechRecognizer.createSpeechRecognizer(context)
        }
        AndroidRecogniser(recognizer, place, hush)
    } catch (error: RuntimeException) {
        Log.w("NyX", "The speech recogniser could not be opened", error)
        null
    }
}

private class AndroidRecogniser(private val recognizer: SpeechRecognizer, private val place: Place, private val hush: Hush) : Recogniser {
    private val main = Handler(Looper.getMainLooper())
    private val loud = Runnable { hush.over() }

    override fun start(language: String, again: Boolean, hearing: Hearing) {
        recognizer.setRecognitionListener(Listener(hearing))
        if (again) {
            hush.quiet()
            // Also when it never says that it is ready.
            main.postDelayed(loud, MOST_HUSHED_MS)
        }
        try {
            recognizer.startListening(asked(language))
        } catch (error: RuntimeException) {
            Log.w("NyX", "The speech recogniser could not be started", error)
            // Not within the call that starts it.
            main.post { hearing.failed(if (error is SecurityException) Fault.NotAllowed else Fault.Broken) }
        }
    }

    override fun finish() = recognizer.stopListening()

    override fun close() {
        main.removeCallbacks(loud)
        hush.over()
        recognizer.destroy()
    }

    private fun asked(language: String) = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH).apply {
        putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
        putExtra(RecognizerIntent.EXTRA_LANGUAGE, language)
        putExtra(RecognizerIntent.EXTRA_LANGUAGE_PREFERENCE, language)
        putExtra(RecognizerIntent.EXTRA_ONLY_RETURN_LANGUAGE_PREFERENCE, true)
        putExtra(RecognizerIntent.EXTRA_PARTIAL_RESULTS, true)
        // Of the other one it may mean the language that happens to be there instead of the one asked for.
        if (place == Place.Phone) putExtra(RecognizerIntent.EXTRA_PREFER_OFFLINE, true)
        // Wishes: many recognisers stop after two seconds all the same.
        putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS, PAUSE_MS)
        putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_POSSIBLY_COMPLETE_SILENCE_LENGTH_MILLIS, PAUSE_MS)
        putExtra(RecognizerIntent.EXTRA_SPEECH_INPUT_MINIMUM_LENGTH_MILLIS, LEAST_MS)
        putExtra(DICTATION, true)
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
            // It goes on over pauses and gives one piece after the other.
            putExtra(RecognizerIntent.EXTRA_SEGMENTED_SESSION, RecognizerIntent.EXTRA_SPEECH_INPUT_COMPLETE_SILENCE_LENGTH_MILLIS)
        }
    }

    private inner class Listener(private val hearing: Hearing) : RecognitionListener {
        override fun onReadyForSpeech(params: Bundle?) {
            main.removeCallbacks(loud)
            // The sound comes with this, or a moment later.
            main.postDelayed(loud, SOUND_MS)
            hearing.ready()
        }

        // Quiet is about -2 and a loud voice about 10.
        override fun onRmsChanged(rmsdB: Float) = hearing.louder((rmsdB + 2) / 12)

        override fun onPartialResults(partialResults: Bundle?) {
            partialResults.text()?.let(hearing::partial)
        }

        override fun onSegmentResults(segmentResults: Bundle) = hearing.piece(segmentResults.text().orEmpty())

        override fun onEndOfSegmentedSession() = hearing.ended(null)

        override fun onResults(results: Bundle?) = hearing.ended(results.text())

        override fun onError(error: Int) = hearing.failed(faultOf(error))

        override fun onBeginningOfSpeech() = Unit
        override fun onBufferReceived(buffer: ByteArray?) = Unit
        override fun onEndOfSpeech() = Unit
        override fun onEvent(eventType: Int, params: Bundle?) = Unit
    }

    private fun Bundle?.text(): String? =
        this?.getStringArrayList(SpeechRecognizer.RESULTS_RECOGNITION)?.firstOrNull()?.trim()?.takeIf { it.isNotEmpty() }

    private companion object {
        // Whole numbers of 32 bits: of a Long the recognisers read nothing.
        const val PAUSE_MS = 10_000
        const val LEAST_MS = 60_000
        const val SOUND_MS = 300L
        const val MOST_HUSHED_MS = 1_500L

        /** Known to the recogniser of Google, and to no other: it does not stop at the first pause. */
        const val DICTATION = "android.speech.extra.DICTATION_MODE"
    }
}

internal fun faultOf(error: Int): Fault = when (error) {
    SpeechRecognizer.ERROR_NO_MATCH, SpeechRecognizer.ERROR_SPEECH_TIMEOUT -> Fault.Silence
    SpeechRecognizer.ERROR_LANGUAGE_NOT_SUPPORTED, SpeechRecognizer.ERROR_LANGUAGE_UNAVAILABLE -> Fault.Language
    SpeechRecognizer.ERROR_NETWORK, SpeechRecognizer.ERROR_NETWORK_TIMEOUT -> Fault.Network
    SpeechRecognizer.ERROR_RECOGNIZER_BUSY, SpeechRecognizer.ERROR_TOO_MANY_REQUESTS -> Fault.Busy
    SpeechRecognizer.ERROR_INSUFFICIENT_PERMISSIONS -> Fault.NotAllowed
    else -> Fault.Broken
}
