package dev.nyx.android.diff

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.speech.RecognizerIntent
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.ui.platform.LocalContext
import dev.nyx.android.R

/** Asks the speech input of the phone, and gives what the person said to [onText]. */
@Composable
fun rememberSpeech(onText: (String) -> Unit): () -> Unit {
    val context = LocalContext.current
    val speech = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val words = result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()
        if (result.resultCode == Activity.RESULT_OK && !words.isNullOrBlank()) onText(words)
    }
    return {
        val ask = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
            .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
        try {
            speech.launch(ask)
        } catch (_: ActivityNotFoundException) {
            Toast.makeText(context, R.string.speech_missing, Toast.LENGTH_SHORT).show()
        }
    }
}

/** [text] with what was [said] after it. */
fun joined(text: String, said: String): String =
    if (text.isEmpty() || text.last().isWhitespace()) text + said else "$text $said"
