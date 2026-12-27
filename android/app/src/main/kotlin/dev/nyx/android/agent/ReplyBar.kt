package dev.nyx.android.agent

import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.drawWithCache
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.ask.aboveSystem
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.ReplyField
import dev.nyx.android.design.ReplyLabels
import dev.nyx.android.design.Space

/**
 * Where the person types to the agent. [onAnswers] is there while the agent asks something and the person chose
 * to write instead: it leads back to the answers. With [focus] the keyboard comes up by itself.
 */
@Composable
fun ReplyBar(
    text: String,
    onChange: (String) -> Unit,
    hint: String,
    enabled: Boolean,
    focus: Boolean,
    bottom: Dp,
    onSpeak: () -> Unit,
    onSend: () -> Unit,
    onAnswers: (() -> Unit)?,
) {
    Column(
        Modifier.fillMaxWidth().fadesUp(Nyx.colors.background).aboveSystem(bottom),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (onAnswers != null) NyxButton(stringResource(R.string.agent_back_to_answers), onAnswers, Modifier.padding(top = 4.dp), ButtonLook.Text, ButtonSize.Small)
        val requester = remember { FocusRequester() }
        if (focus) LaunchedEffect(Unit) { requester.requestFocus() }
        ReplyField(
            text,
            onChange,
            hint,
            ReplyLabels(stringResource(R.string.agent_reply), stringResource(R.string.speak), stringResource(R.string.main_answer_send)),
            onSend,
            Modifier
                // A little wider than the words of the conversation.
                .widthIn(max = ReadingWidth + 24.dp)
                .padding(start = Space.s12, end = Space.s12, top = if (onAnswers == null) Space.s16 else 0.dp, bottom = Space.s12)
                .alpha(if (enabled) 1f else 0.5f),
            onSpeak,
            enabled,
            focus = requester,
            floats = enabled,
        )
    }
}

/**
 * What scrolls below fades into [ground] before it reaches what stands here, and nothing of it is seen from there on:
 * neither beside the field nor between it and the keyboard, however high that is.
 */
internal fun Modifier.fadesUp(ground: Color) = drawWithCache {
    val end = 28.dp.toPx()
    val fade = Brush.verticalGradient(0f to ground.copy(alpha = 0f), 0.6f to ground.copy(alpha = 0.9f), 1f to ground, endY = end)
    onDrawBehind { drawRect(fade) }
}
