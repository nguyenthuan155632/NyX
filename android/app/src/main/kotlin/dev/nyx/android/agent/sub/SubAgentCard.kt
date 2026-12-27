package dev.nyx.android.agent.sub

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
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.agent.WorkingDots
import dev.nyx.android.design.ButtonLook
import dev.nyx.android.design.CardShape
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.SubAgent
import dev.nyx.android.words.rememberWords
import kotlinx.coroutines.delay

/**
 * An agent that the agent started: what for, how it does, and the way to its conversation. With its pane [closed] it
 * works no more.
 */
@Composable
internal fun SubAgentCard(agent: SubAgent, now: Long, online: Boolean, closed: Boolean, onOpen: () -> Unit) {
    val colors = Nyx.colors
    val words = rememberWords()
    val ended = closed && agent.state == SubAgent.State.Running
    val time by seconds(now, runs = online && !closed && agent.state == SubAgent.State.Running)
    val state = if (ended) stringResource(R.string.agent_closed) else agent.stateWord(words)
    Row(
        Modifier
            .fillMaxWidth()
            .clip(CardShape)
            .background(colors.card)
            .border(1.dp, colors.line, CardShape)
            .clickable(onClickLabel = stringResource(R.string.agent_sub_open), role = Role.Button, onClick = onOpen)
            .semantics { stateDescription = state }
            .heightIn(min = 64.dp)
            .padding(horizontal = 16.dp, vertical = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(12.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Box(Modifier.size(20.dp), contentAlignment = Alignment.Center) {
            when (agent.state) {
                SubAgent.State.Running -> if (ended) GlyphIcon(Glyphs.Idle, 18.dp, colors.muted) else WorkingDots(20.dp)
                SubAgent.State.Done -> GlyphIcon(Glyphs.Finished, 18.dp, colors.finished)
                SubAgent.State.Failed -> GlyphIcon(Glyphs.Failed, 18.dp, colors.problem)
            }
        }
        Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
            Text(agent.name, style = NyxType.paneName, maxLines = 2, overflow = TextOverflow.Ellipsis)
            agent.facts(time, words, closed)?.let {
                Text(it, style = AgentType.statusQuiet, color = colors.muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
            }
        }
        GlyphIcon(Glyphs.Forward, 14.dp, colors.muted)
    }
}

/** The clock of the page, which moves every ten seconds, and each second in between while something [runs]. */
@Composable
internal fun seconds(now: Long, runs: Boolean) = produceState(now, now, runs) {
    value = now
    while (runs) {
        delay(1_000)
        value++
    }
}

/** At the end of the conversation of a subagent: what it told the agent that started it. */
@Composable
internal fun ReportButton(onClick: () -> Unit) =
    NyxButton(stringResource(R.string.agent_report), onClick, Modifier.fillMaxWidth(), ButtonLook.Outlined, glyph = Glyphs.Letters)
