package dev.nyx.android.home

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.QuestionCard
import dev.nyx.android.words.WaitingPane
import dev.nyx.android.words.elapsed
import dev.nyx.android.words.rememberWords

/** What an agent asks, with the two ways to deal with it. [online] is false while the link is down. */
@Composable
fun WaitingCard(
    waiting: WaitingPane,
    now: Long,
    online: Boolean,
    onAnswer: () -> Unit,
    onSeeTerminal: () -> Unit,
    modifier: Modifier = Modifier,
) {
    val words = rememberWords()
    QuestionCard(
        title = waiting.title(words),
        time = waiting.pane.since?.let { elapsed(it, now, words) } ?: stringResource(R.string.home_just_now),
        question = waiting.question(words),
        modifier = modifier,
    ) {
        Row(
            // With a large font one text may need two lines: both buttons grow with it.
            Modifier.widthIn(max = 480.dp).height(IntrinsicSize.Min),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            NyxButton(
                stringResource(R.string.home_answer),
                onAnswer,
                Modifier.weight(1f).fillMaxHeight(),
                ButtonLook.OnAccent,
                enabled = online,
            )
            NyxButton(
                stringResource(R.string.home_see_terminal),
                onSeeTerminal,
                Modifier.weight(1f).fillMaxHeight(),
                ButtonLook.OnAccentOutlined,
            )
        }
    }
}
