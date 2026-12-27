package dev.nyx.android.diff

import android.app.Activity
import android.content.ActivityNotFoundException
import android.content.Intent
import android.speech.RecognizerIntent
import android.widget.Toast
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.RoundButton

/** Types what the person says, through the speech input of the phone. */
@Composable
fun SpeakButton(
    onText: (String) -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 48.dp,
    fill: Color = Color.Transparent,
    color: Color = Nyx.colors.ink,
    enabled: Boolean = true,
) {
    val context = LocalContext.current
    val speech = rememberLauncherForActivityResult(ActivityResultContracts.StartActivityForResult()) { result ->
        val words = result.data?.getStringArrayListExtra(RecognizerIntent.EXTRA_RESULTS)?.firstOrNull()
        if (result.resultCode == Activity.RESULT_OK && !words.isNullOrBlank()) onText(words)
    }
    RoundButton(
        Glyphs.Microphone,
        "Speak",
        {
            val ask = Intent(RecognizerIntent.ACTION_RECOGNIZE_SPEECH)
                .putExtra(RecognizerIntent.EXTRA_LANGUAGE_MODEL, RecognizerIntent.LANGUAGE_MODEL_FREE_FORM)
            try {
                speech.launch(ask)
            } catch (_: ActivityNotFoundException) {
                Toast.makeText(context, "This phone has no speech input", Toast.LENGTH_SHORT).show()
            }
        },
        modifier,
        size = size,
        fill = fill,
        color = color,
        enabled = enabled,
    )
}

/** [text] with what was [said] after it. */
fun joined(text: String, said: String): String =
    if (text.isEmpty() || text.last().isWhitespace()) text + said else "$text $said"
