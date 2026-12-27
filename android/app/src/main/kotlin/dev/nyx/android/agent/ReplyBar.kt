package dev.nyx.android.agent

import androidx.compose.foundation.background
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
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.ask.aboveSystem
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.ReplyField
import dev.nyx.android.design.ReplyLabels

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
    line: Boolean,
    focus: Boolean,
    bottom: Dp,
    onSpeak: () -> Unit,
    onSend: () -> Unit,
    onAnswers: (() -> Unit)?,
) {
    Column(
        Modifier.fillMaxWidth().background(Nyx.colors.background).aboveSystem(bottom),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        if (line) Divider()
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
                // As wide as the conversation above, which has the same margins.
                .widthIn(max = ReadingWidth + 32.dp)
                .padding(start = 16.dp, end = 16.dp, top = if (onAnswers == null) 10.dp else 0.dp, bottom = 6.dp)
                .alpha(if (enabled) 1f else 0.5f),
            onSpeak,
            enabled,
            focus = requester,
        )
    }
}
