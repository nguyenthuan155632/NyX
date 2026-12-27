package dev.nyx.android.settings

import android.app.Activity
import android.content.BroadcastReceiver
import android.content.ActivityNotFoundException
import android.content.Context
import android.content.Intent
import android.os.Build
import android.provider.Settings as SystemSettings
import android.speech.RecognitionSupport
import android.speech.RecognitionSupportCallback
import android.speech.RecognizerIntent
import android.speech.SpeechRecognizer
import android.util.Log
import androidx.annotation.RequiresApi
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** The languages the speech recogniser of the phone understands, as BCP 47 tags. */
data class VoiceOffer(
    /** Can be spoken now. */
    val ready: List<String> = emptyList(),
    /** Have to be downloaded first. */
    val downloadable: List<String> = emptyList(),
    val downloading: List<String> = emptyList(),
)

interface VoiceLanguages {
    /** Null until the recogniser has answered. Empty when there is none, or it does not say. */
    val offer: StateFlow<VoiceOffer?>

    /** Asks the recogniser again. */
    fun refresh()

    fun download(tag: String)
}

/** Asks the recogniser of the phone. Call it on the main thread, which the recogniser insists on. */
class PhoneVoiceLanguages(private val context: Context) : VoiceLanguages {
    private val _offer = MutableStateFlow<VoiceOffer?>(null)
    override val offer: StateFlow<VoiceOffer?> = _offer.asStateFlow()

    override fun refresh() {
        when {
            !SpeechRecognizer.isRecognitionAvailable(context) -> _offer.value = VoiceOffer()
            Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU -> askRecogniser()
            else -> askByBroadcast()
        }
    }

    override fun download(tag: String) {
        val known = _offer.value ?: VoiceOffer()
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU && tag in known.downloadable) {
            withRecogniser { it.triggerModelDownload(recognition(tag)); it.destroy() }
            _offer.value = known.copy(downloadable = known.downloadable - tag, downloading = known.downloading + tag)
        } else {
            openVoiceSettings()
        }
    }

    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private fun askRecogniser() = withRecogniser { recogniser ->
        val callback = object : RecognitionSupportCallback {
            override fun onSupportResult(support: RecognitionSupport) {
                val ready = (support.installedOnDeviceLanguages + support.onlineLanguages).distinct()
                recogniser.destroy()
                if (ready.isEmpty() && support.supportedOnDeviceLanguages.isEmpty()) return askByBroadcast()
                _offer.value = VoiceOffer(
                    ready = ready,
                    downloadable = support.supportedOnDeviceLanguages - ready.toSet() -
                        support.pendingOnDeviceLanguages.toSet(),
                    downloading = support.pendingOnDeviceLanguages - ready.toSet(),
                )
            }

            override fun onError(error: Int) {
                recogniser.destroy()
                askByBroadcast()
            }
        }
        recogniser.checkRecognitionSupport(recognition(null), context.mainExecutor, callback)
    }

    /** The recogniser on the phone itself is the one that knows what can be downloaded. */
    @RequiresApi(Build.VERSION_CODES.TIRAMISU)
    private fun withRecogniser(use: (SpeechRecognizer) -> Unit) = try {
        use(
            if (SpeechRecognizer.isOnDeviceRecognitionAvailable(context)) {
                SpeechRecognizer.createOnDeviceSpeechRecognizer(context)
            } else {
                SpeechRecognizer.createSpeechRecognizer(context)
            },
        )
    } catch (error: RuntimeException) {
        // Recognisers of some makers refuse the question instead of answering it.
        Log.w("NyX", "The speech recogniser did not tell its languages", error)
        askByBroadcast()
    }

    /** The older way: the voice search app answers with a flat list. */
    private fun askByBroadcast() {
        val details = RecognizerIntent.getVoiceDetailsIntent(context)
        if (details == null) {
            _offer.value = VoiceOffer()
            return
        }
        val answer = object : BroadcastReceiver() {
            override fun onReceive(context: Context, intent: Intent) {
                val tags = getResultExtras(true).getStringArrayList(RecognizerIntent.EXTRA_SUPPORTED_LANGUAGES)
                _offer.value = VoiceOffer(ready = tags.orEmpty().distinct())
            }
        }
        context.sendOrderedBroadcast(details, null, answer, null, Activity.RESULT_OK, null, null)
    }

    private fun recognition(tag: String?) = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
        .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
        .apply { if (tag != null) putExtra(RecognizerIntent.EXTRA_LANGUAGE, tag) }

    private fun openVoiceSettings() {
        for (action in listOf(SystemSettings.ACTION_VOICE_INPUT_SETTINGS, SystemSettings.ACTION_SETTINGS)) {
            try {
                context.startActivity(Intent(action).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
                return
            } catch (_: ActivityNotFoundException) {
                // Not every phone has the first one.
            }
        }
    }
}
