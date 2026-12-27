package dev.nyx.android.voice

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.terminal.DarkTerminal
import dev.nyx.android.terminal.TerminalType
import dev.nyx.android.voice.SpeechState.Phase

/** What the [VoiceSheet] shows while it may listen. */
@Composable
fun VoiceContent(
    state: SpeechState,
    language: String,
    typedAs: ((String) -> String)?,
    accept: String,
    note: String?,
    onAgain: () -> Unit,
    onCancel: () -> Unit,
    onAccept: (String) -> Unit,
) {
    val colors = Nyx.colors
    val listening = state.phase == Phase.Starting || state.phase == Phase.Listening
    val result = typedAs?.invoke(state.text) ?: state.text
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(10.dp).background(if (listening) colors.accent else colors.muted, CircleShape))
            Text(
                stringResource(state.phase.title()),
                Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                style = TerminalType.listening,
                color = if (listening) colors.onTint else colors.muted,
            )
            if (listening || state.phase == Phase.Missing) {
                Text(language, style = TerminalType.note, color = colors.muted)
            } else {
                QuietButton(stringResource(R.string.voice_again), onAgain)
            }
        }
        Text(
            state.text.ifEmpty { stringResource(state.phase.hint()) },
            Modifier.heightIn(min = 58.dp),
            style = NyxType.question,
            color = if (state.text.isEmpty()) colors.muted else colors.ink,
        )
        if (state.phase != Phase.Missing) VoiceWave(state.levels, if (listening) colors.accent else colors.line)
        if (typedAs != null && result.isNotEmpty()) TypedAs(result)
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            NyxButton(stringResource(R.string.cancel), onCancel, Modifier.weight(1f), ButtonLook.Outlined)
            NyxButton(accept, { onAccept(result) }, Modifier.weight(1f), enabled = result.isNotBlank())
        }
        if (note != null) {
            Text(note, Modifier.fillMaxWidth(), style = NyxType.small, color = colors.muted, textAlign = TextAlign.Center)
        }
    }
}

private fun Phase.title() = when (this) {
    Phase.Starting -> R.string.voice_starting
    Phase.Listening -> R.string.voice_listening
    Phase.Heard -> R.string.voice_heard
    Phase.NothingHeard, Phase.Failed, Phase.Missing -> R.string.voice_not_listening
}

/** What stands in place of the words while there are none. */
fun Phase.hint() = when (this) {
    Phase.Starting, Phase.Listening -> R.string.voice_say
    Phase.Heard, Phase.NothingHeard -> R.string.voice_nothing
    Phase.Failed -> R.string.voice_failed
    Phase.Missing -> R.string.voice_missing
}

/** The command on the dark ground of a terminal, in both themes. */
@Composable
private fun TypedAs(text: String) {
    Column(
        Modifier
            .fillMaxWidth()
            .background(DarkTerminal.background, RoundedCornerShape(14.dp))
            .padding(horizontal = 14.dp, vertical = 12.dp),
    ) {
        Text(stringResource(R.string.voice_typed_as), style = TerminalType.typedLabel, color = DarkTerminal.faint)
        Text(text, style = TerminalType.typed, color = DarkTerminal.text)
    }
}

/** A bar for each moment, higher the louder it was. */
@Composable
private fun VoiceWave(levels: List<Float>, color: Color) {
    Box(Modifier.fillMaxWidth(), contentAlignment = Alignment.Center) {
        Canvas(Modifier.size(250.dp, 68.dp)) {
            val silent = SpeechState.BARS - levels.size
            for (bar in 0 until SpeechState.BARS) {
                val level = levels.getOrNull(bar - silent) ?: 0f
                val height = (6 + 58 * level).dp.toPx()
                drawRoundRect(
                    color,
                    Offset((bar * 9).dp.toPx(), (size.height - height) / 2),
                    Size(4.dp.toPx(), height),
                    CornerRadius(2.dp.toPx()),
                )
            }
        }
    }
}

@Composable
fun MicrophoneDenied(onCancel: () -> Unit, onAllow: () -> Unit) {
    Text(stringResource(R.string.voice_denied), Modifier.semantics { heading() }, style = NyxType.question)
    Text(
        stringResource(R.string.voice_denied_text),
        style = NyxType.note,
        color = Nyx.colors.muted,
    )
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
        NyxButton(stringResource(R.string.cancel), onCancel, Modifier.weight(1f), ButtonLook.Outlined)
        NyxButton(stringResource(R.string.voice_allow), onAllow, Modifier.weight(1f))
    }
}
