package dev.nyx.android.agent.ask

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.agent.asker
import dev.nyx.android.agent.missedAskTitle
import dev.nyx.android.design.ButtonSize
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.AgentAsk
import dev.nyx.android.words.clockTime
import dev.nyx.android.words.hours24
import dev.nyx.android.words.rememberWords
import java.time.ZoneId
import kotlinx.coroutines.delay

/** The ways to answer. Each gets the id of the ask it is for. */
class AskActions(
    val approve: (ask: String) -> Unit,
    val deny: (ask: String) -> Unit,
    val choose: (ask: String, index: Int) -> Unit,
    val replyInstead: () -> Unit,
)

/** What the agent wants, with the answers as large buttons. */
@Composable
fun AskPanel(agent: String, ask: AgentAsk, online: Boolean, shape: DockShape, actions: AskActions) {
    if (!online) return MissedAsk(agent, ask, shape)

    val gate = rememberTapGate(ask.id)
    when (ask) {
        is AgentAsk.Permission -> PermissionAsk(agent, ask, gate, shape, actions)
        is AgentAsk.Choice -> ChoiceAsk(agent, ask, gate, shape, actions)
    }
}

/**
 * Lets one answer through for each ask. Not at once: the panel may rise under a finger that was about to touch
 * something else. And again after a while, in case the answer was lost on the way.
 */
class TapGate {
    var ready by mutableStateOf(false)
        internal set
    var answered by mutableStateOf(false)
        internal set

    fun answer(send: () -> Unit) {
        if (!ready || answered) return
        answered = true
        send()
    }

    /** For a tap that leads on without answering. */
    fun pass(go: () -> Unit) {
        if (ready) go()
    }

    companion object {
        const val RISE_MS = 400L
        const val AGAIN_MS = 8_000L
    }
}

/** [place] is where it stands among others: one that moves up comes under a finger as one that is new does. */
@Composable
internal fun rememberTapGate(ask: String, place: Int = 0): TapGate {
    val gate = remember(ask) { TapGate() }
    LaunchedEffect(gate, place) {
        gate.ready = false
        delay(TapGate.RISE_MS)
        gate.ready = true
    }
    LaunchedEffect(gate, gate.answered) {
        if (!gate.answered) return@LaunchedEffect
        delay(TapGate.AGAIN_MS)
        gate.answered = false
    }
    return gate
}

@Composable
internal fun AskHeader(title: String, agent: String, ask: AgentAsk) = Row(
    horizontalArrangement = Arrangement.spacedBy(8.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    GlyphIcon(Glyphs.Waiting, 20.dp, Nyx.colors.accent, onTop = Nyx.colors.onAccent)
    Column(Modifier.semantics(mergeDescendants = true) { liveRegion = LiveRegionMode.Polite }) {
        Text(title, style = NyxType.label, color = Nyx.colors.onTint)
        if (ask.agent != null) Text(stringResource(R.string.agent_sub_of, agent), style = NyxType.small, color = Nyx.colors.muted)
    }
}

@Composable
internal fun AskQuestion(text: String, shape: DockShape) = Text(
    text,
    Modifier.semantics { heading() },
    style = if (shape is DockShape.Beside) AgentType.lowQuestion else NyxType.question,
)

/** Where the reply goes on other pages, in its shape. It leads to the field itself. */
@Composable
internal fun ReplyInstead(enabled: Boolean, onClick: () -> Unit) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(28.dp)
    Box(
        Modifier
            .fillMaxWidth()
            .heightIn(min = 52.dp)
            .clip(shape)
            .background(colors.background)
            .border(1.dp, colors.line, shape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(horizontal = 20.dp, vertical = 10.dp),
        contentAlignment = Alignment.CenterStart,
    ) { Text(stringResource(R.string.agent_reply_else), style = NyxType.body, color = colors.muted) }
}

/** While the link is down the question can be read, but not answered. */
@Composable
private fun MissedAsk(agent: String, ask: AgentAsk, shape: DockShape) {
    val time = ask.since?.let { clockTime(it, ZoneId.systemDefault(), hours24()) }
    Panel(
        shape,
        answers = {
            if (ask is AgentAsk.Permission) {
                for (answer in listOf(stringResource(R.string.agent_approve_once), stringResource(R.string.home_deny))) {
                    NyxButton(answer, {}, Modifier.fillMaxWidth(), size = ButtonSize.Answer, enabled = false)
                }
            }
            Text(
                // An answer may have arrived just before, or was given at the Mac.
                stringResource(R.string.agent_before_lost),
                Modifier.fillMaxWidth(),
                style = NyxType.rowText,
                color = Nyx.colors.muted,
                textAlign = TextAlign.Center,
            )
        },
    ) {
        AskHeader(missedAskTitle(ask.asker(agent), time, rememberWords()), agent, ask)
        AskQuestion(ask.question, shape)
        if (ask is AgentAsk.Choice) Options(ask.options, enabled = false) {}
    }
}
