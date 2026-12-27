package dev.nyx.android.agent.voice

import androidx.annotation.StringRes
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.agent.ask.DockShape
import dev.nyx.android.agent.ask.Panel
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton

data class VoiceState(
    val listening: Boolean,
    val transcript: String,
    val level: Float,
    val language: String,
    @param:StringRes val problem: Int? = null,
)

/** Shows what is heard while the person speaks a reply. Nothing is sent before [onSend]. */
@Composable
fun VoicePanel(
    state: VoiceState,
    canSend: Boolean,
    shape: DockShape,
    onAgain: () -> Unit,
    onCancel: () -> Unit,
    onSend: () -> Unit,
) {
    val colors = Nyx.colors
    Panel(
        shape,
        gap = 16.dp,
        answers = {
            Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
                NyxButton(stringResource(R.string.cancel), onCancel, Modifier.weight(1f), ButtonLook.Outlined)
                NyxButton(
                    stringResource(R.string.agent_send_reply),
                    onSend,
                    Modifier.weight(1f),
                    enabled = canSend && state.transcript.isNotBlank(),
                )
            }
        },
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(10.dp).background(if (state.listening) colors.accent else colors.line, CircleShape))
            Text(
                if (state.listening) stringResource(R.string.voice_listening) else stringResource(R.string.voice_not_listening),
                Modifier.weight(1f),
                style = AgentType.optionNumber,
                color = if (state.listening) colors.onTint else colors.muted,
            )
            if (state.listening) {
                Text(state.language, style = NyxType.rowText, color = colors.muted)
            } else {
                QuietButton(stringResource(R.string.voice_again), onAgain)
            }
        }
        val silent = state.transcript.isBlank()
        Text(
            if (silent) stringResource(state.problem ?: R.string.agent_say_reply) else state.transcript,
            Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite },
            style = AgentType.spoken,
            color = if (silent) colors.muted else colors.ink,
        )
        Waveform(state.level)
    }
}

/** The heights the bars have at full level. */
private val Bars = floatArrayOf(
    8f, 14f, 26f, 34f, 20f, 30f, 40f, 24f, 36f, 18f, 28f, 38f, 22f, 14f, 26f, 34f, 20f, 10f, 16f, 8f,
)

/** The last levels, the newest at the right: a sound runs through the bars. */
@Composable
private fun Waveform(level: Float) {
    val color = Nyx.colors.accent
    val levels = remember { mutableStateListOf(*Array(Bars.size) { level }) }
    LaunchedEffect(level) {
        levels.removeAt(0)
        levels.add(level)
    }
    Canvas(Modifier.fillMaxWidth().height(44.dp)) {
        val start = (size.width - 176.dp.toPx()) / 2
        Bars.forEachIndexed { index, full ->
            val height = barHeight(full, levels[index]).dp.toPx()
            drawRoundRect(
                color,
                Offset(start + (index * 9).dp.toPx(), (size.height - height) / 2),
                Size(4.dp.toPx(), height),
                CornerRadius(2.dp.toPx()),
            )
        }
    }
}

/** A round dot in silence, [full] at the loudest. */
internal fun barHeight(full: Float, level: Float): Float = 4f + (full - 4f) * level.coerceIn(0f, 1f)
