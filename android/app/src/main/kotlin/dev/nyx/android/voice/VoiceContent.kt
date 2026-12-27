package dev.nyx.android.voice

import androidx.annotation.StringRes
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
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
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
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
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuietButton
import dev.nyx.android.terminal.DarkTerminal
import dev.nyx.android.terminal.TerminalType
import dev.nyx.android.voice.SpeechState.Phase
import dev.nyx.android.voice.SpeechState.Why

class VoiceActions(
    val onStop: () -> Unit = {},
    val onAgain: () -> Unit = {},
    val onCancel: () -> Unit = {},
    val onAccept: (String) -> Unit = {},
)

/** What the [VoiceSheet] shows while it may listen. */
@Composable
fun VoiceContent(
    state: SpeechState,
    language: String,
    typedAs: ((String) -> String)?,
    @StringRes hint: Int,
    accept: String,
    note: String?,
    actions: VoiceActions,
    /** Whether it can be taken now. The words stay until then. */
    ready: Boolean = true,
) {
    val colors = Nyx.colors
    val result = typedAs?.invoke(state.text) ?: state.text
    Column(verticalArrangement = Arrangement.spacedBy(14.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Pulse(state.phase == Phase.Listening)
            Text(
                stringResource(state.phase.title()),
                Modifier.weight(1f).semantics { liveRegion = LiveRegionMode.Polite },
                style = TerminalType.listening,
                color = if (state.isOpen) colors.onTint else colors.muted,
            )
            if (state.phase != Phase.Missing) Text(language, style = TerminalType.note, color = colors.muted)
        }
        Said(state.text.ifEmpty { stringResource(if (state.isOpen) hint else state.said()) }, faint = state.text.isEmpty())
        // Without words the reason stands in their place, unless it needs more room.
        val why = state.why?.takeIf { state.text.isNotEmpty() || it == Why.Language || it == Why.Network }
        if (why != null) {
            Text(why.words(language), Modifier.fillMaxWidth().semantics { liveRegion = LiveRegionMode.Polite }, style = NyxType.small, color = colors.muted)
        }
        if (state.isOpen) VoiceWave(state.levels, colors.accent)
        if (typedAs != null && result.isNotEmpty()) TypedAs(result)
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp)) {
            when {
                state.isOpen -> {
                    NyxButton(stringResource(R.string.cancel), actions.onCancel, Modifier.weight(1f), ButtonLook.Outlined, ButtonSize.Main)
                    NyxButton(
                        stringResource(R.string.voice_stop),
                        actions.onStop,
                        Modifier.weight(2f),
                        size = ButtonSize.Main,
                        enabled = state.phase != Phase.Ending,
                        glyph = Glyphs.Stop,
                    )
                }
                result.isNotBlank() -> {
                    NyxButton(stringResource(R.string.voice_go_on), actions.onAgain, Modifier.weight(1f), ButtonLook.Outlined, ButtonSize.Main)
                    NyxButton(accept, { actions.onAccept(result) }, Modifier.weight(1f), size = ButtonSize.Main, enabled = ready)
                }
                else -> {
                    NyxButton(stringResource(R.string.cancel), actions.onCancel, Modifier.weight(1f), ButtonLook.Outlined, ButtonSize.Main)
                    if (state.phase != Phase.Missing) {
                        NyxButton(stringResource(R.string.voice_again), actions.onAgain, Modifier.weight(1f), size = ButtonSize.Main)
                    }
                }
            }
        }
        if (state.text.isNotEmpty() && !state.isOpen) QuietButton(stringResource(R.string.voice_drop), actions.onCancel, Modifier.fillMaxWidth(), color = colors.muted)
        if (note != null) {
            Text(note, Modifier.fillMaxWidth(), style = NyxType.small, color = colors.muted, textAlign = TextAlign.Center)
        }
    }
}

/** The words, which may be many. The newest stay in sight, and what is below them in its place. */
@Composable
private fun Said(text: String, faint: Boolean) {
    val scroll = rememberScrollState()
    LaunchedEffect(text, scroll.maxValue) { scroll.scrollTo(scroll.maxValue) }
    Text(
        text,
        Modifier.fillMaxWidth().heightIn(min = 58.dp, max = 220.dp).verticalScroll(scroll),
        style = if (text.length > LONG) NyxType.lead else NyxType.question,
        color = if (faint) Nyx.colors.muted else Nyx.colors.ink,
    )
}

private const val LONG = 120

/** A dot that breathes for as long as the microphone is open. */
@Composable
private fun Pulse(listening: Boolean) {
    val colors = Nyx.colors
    val size = if (listening) {
        rememberInfiniteTransition(label = "listening").animateFloat(0.55f, 1f, infiniteRepeatable(tween(700), RepeatMode.Reverse), label = "size").value
    } else {
        0.6f
    }
    Box(Modifier.size(16.dp), contentAlignment = Alignment.Center) {
        Box(Modifier.size(16.dp * size).background(if (listening) colors.accent else colors.muted, CircleShape))
    }
}

private fun Phase.title() = when (this) {
    Phase.Starting -> R.string.voice_starting
    Phase.Listening -> R.string.voice_listening
    Phase.Ending -> R.string.voice_ending
    Phase.Heard -> R.string.voice_heard
    Phase.NothingHeard, Phase.Failed, Phase.Missing -> R.string.voice_not_listening
}

/** What stands in place of the words when there are none. */
@StringRes
private fun SpeechState.said(): Int = when {
    phase == Phase.Missing -> R.string.voice_missing
    phase == Phase.Failed && why == Why.Busy -> R.string.voice_busy
    phase == Phase.Failed && why == Why.NotAllowed -> R.string.voice_not_allowed
    phase == Phase.Failed -> R.string.voice_failed
    why == Why.Quiet -> R.string.voice_quiet
    else -> R.string.voice_nothing
}

@Composable
private fun Why.words(language: String): String = when (this) {
    Why.Quiet -> stringResource(R.string.voice_quiet)
    Why.Language -> stringResource(R.string.voice_no_language, language)
    Why.Network -> stringResource(R.string.voice_no_network, language)
    Why.Busy -> stringResource(R.string.voice_busy)
    Why.NotAllowed -> stringResource(R.string.voice_not_allowed)
    Why.Broken -> stringResource(R.string.voice_failed)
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
