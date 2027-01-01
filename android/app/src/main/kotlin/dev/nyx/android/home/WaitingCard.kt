package dev.nyx.android.home

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.ask.rememberTapGate
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuestionCard
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.link.AskAnswers
import dev.nyx.android.link.dialogSays
import dev.nyx.android.words.WaitingPane
import dev.nyx.android.words.elapsed
import dev.nyx.android.words.rememberWords

/**
 * What an agent asks, with the ways to deal with it. With [answers] a simple question is answered right here.
 * [online] is false while the link is down.
 */
@Composable
fun WaitingCard(
    waiting: WaitingPane,
    now: Long,
    online: Boolean,
    onAnswer: () -> Unit,
    onSeeTerminal: () -> Unit,
    modifier: Modifier = Modifier,
    answers: AskAnswers? = null,
    /** Of the card among those that wait. */
    place: Int = 0,
) {
    val words = rememberWords()
    QuestionCard(
        title = waiting.title(words),
        time = waiting.pane.since?.let { elapsed(it, now, words) } ?: stringResource(R.string.home_just_now),
        question = waiting.question(words),
        modifier = modifier,
    ) {
        val ask = waiting.pane.ask
        // It can be answered only there, as the question says.
        if (waiting.pane.isKept) return@QuestionCard
        if (waiting.pane.hasDialog) return@QuestionCard InTerminal(waiting.pane.dialogSays, onSeeTerminal, onConversation = onAnswer)
        if (answers != null && ask != null && ask.isShort) {
            ShortAnswers(ask, answers, online, place)
            NyxButton(
                stringResource(R.string.home_open_conversation),
                onAnswer,
                Modifier.widthIn(max = 480.dp).fillMaxWidth(),
                ButtonLook.OnAccentOutlined,
            )
        } else {
            Beside { fill ->
                NyxButton(stringResource(R.string.home_answer), onAnswer, fill, ButtonLook.OnAccent, enabled = online)
                NyxButton(stringResource(R.string.home_see_terminal), onSeeTerminal, fill, ButtonLook.OnAccentOutlined)
            }
        }
    }
}

/** Nothing can be answered from the phone, only from the keys of the terminal. [says] is what the Mac has to say of it. */
@Composable
private fun InTerminal(says: String?, onTerminal: () -> Unit, onConversation: () -> Unit) {
    if (says != null) Text(says, style = NyxType.note)
    val whole = Modifier.widthIn(max = 480.dp).fillMaxWidth()
    NyxButton(stringResource(R.string.home_see_terminal), onTerminal, whole, ButtonLook.OnAccent)
    NyxButton(stringResource(R.string.home_open_conversation), onConversation, whole, ButtonLook.OnAccentOutlined)
}

/** What can be decided here: not what cannot be undone, and not one of many. */
private val AgentAsk.isShort: Boolean
    get() = when (this) {
        is AgentAsk.Permission -> !isGrave && (command?.length ?: 0) <= MOST_COMMAND
        is AgentAsk.Choice -> options.size in 1..MOST_OPTIONS
    }

private const val MOST_COMMAND = 200
private const val MOST_OPTIONS = 3

@Composable
private fun ShortAnswers(ask: AgentAsk, answers: AskAnswers, online: Boolean, place: Int) {
    // The card may turn into the next question under the finger, or give way to the one below it.
    val gate = rememberTapGate(ask.id, place)
    val enabled = online && !gate.answered
    when (ask) {
        is AgentAsk.Permission -> {
            ask.command?.let {
                Text(
                    it,
                    Modifier
                        .fillMaxWidth()
                        .background(TerminalColors.Dark.background, RoundedCornerShape(14.dp))
                        .padding(horizontal = 14.dp, vertical = 11.dp),
                    style = NyxType.path,
                    color = TerminalColors.Dark.foreground,
                )
            }
            Beside { fill ->
                val approve = { gate.answer { answers.approve(ask.id) } }
                val deny = { gate.answer { answers.deny(ask.id) } }
                NyxButton(stringResource(R.string.home_approve), approve, fill, ButtonLook.OnAccent, enabled = enabled)
                NyxButton(stringResource(R.string.home_deny), deny, fill, ButtonLook.OnAccentOutlined, enabled = enabled)
            }
        }
        is AgentAsk.Choice -> ask.options.forEachIndexed { index, option ->
            NyxButton(
                option.shown,
                { gate.answer { answers.choose(ask.id, index) } },
                Modifier.widthIn(max = 480.dp).fillMaxWidth(),
                ButtonLook.OnAccent,
                enabled = enabled,
            )
        }
    }
}

/** Two buttons beside each other. */
@Composable
private fun Beside(buttons: @Composable RowScope.(Modifier) -> Unit) = Row(
    // With a large font one text may need two lines: both buttons grow with it.
    Modifier.widthIn(max = 480.dp).height(IntrinsicSize.Min),
    horizontalArrangement = Arrangement.spacedBy(10.dp),
    verticalAlignment = Alignment.CenterVertically,
) { buttons(Modifier.weight(1f).fillMaxHeight()) }
