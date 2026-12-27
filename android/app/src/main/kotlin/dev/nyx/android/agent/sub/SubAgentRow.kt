package dev.nyx.android.agent.sub

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.Canvas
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
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.produceState
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.graphicsLayer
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
import dev.nyx.android.design.Divider
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxButton
import dev.nyx.android.design.Space
import dev.nyx.android.design.Tag
import dev.nyx.android.design.Tone
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.SubAgent
import dev.nyx.android.link.SubAgent.State
import dev.nyx.android.words.rememberWords
import kotlinx.coroutines.delay

private val Shape = RoundedCornerShape(16.dp)

/** What all rows of subagents need to know. With the pane [closed] none of them works any more. */
class TeamLook(val now: Long, val online: Boolean, val closed: Boolean, val asking: String?)

/**
 * The subagents that were started one after the other, where that was: one row, which unfolds to a row for each. A single
 * one has only its own.
 */
@Composable
internal fun SubAgentGroup(members: List<Step>, open: Boolean, look: TeamLook, onToggle: () -> Unit, onOpen: (Step) -> Unit) {
    val colors = Nyx.colors
    Column(Modifier.fillMaxWidth().clip(Shape).background(colors.card).border(1.dp, colors.line, Shape)) {
        members.singleOrNull()?.let { return@Column SubAgentRow(it, look) { onOpen(it) } }
        GroupRow(members, open, look, onToggle)
        if (open) {
            for (member in members) {
                Divider(Modifier.padding(start = 44.dp))
                SubAgentRow(member, look) { onOpen(member) }
            }
        }
    }
}

@Composable
private fun GroupRow(members: List<Step>, open: Boolean, look: TeamLook, onToggle: () -> Unit) {
    val colors = Nyx.colors
    val agents = members.mapNotNull { it.agent }
    val words = rememberWords()
    val count = TeamCount.of(agents)
    // Of those that a closed pane left behind, only how many there were is still true.
    val text = if (look.closed && count.working > 0) words.plural(R.plurals.agent_subs, count.all, count.all) else count.inWords(words)
    val turn by animateFloatAsState(if (open) 90f else 0f, label = "turn")
    val state = stringResource(if (open) R.string.agent_step_open else R.string.agent_step_closed)
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = stringResource(if (open) R.string.close else R.string.open), role = Role.Button, onClick = onToggle)
            .semantics { stateDescription = state }
            .heightIn(min = Space.touch)
            .padding(horizontal = 14.dp, vertical = 8.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        StateStack(agents, look.closed)
        Text(text, Modifier.weight(1f), style = AgentType.strip, maxLines = 2, overflow = TextOverflow.Ellipsis)
        if (members.any { it.id == look.asking }) AsksTag()
        GlyphIcon(Glyphs.Forward, 13.dp, colors.muted, Modifier.graphicsLayer { rotationZ = turn })
    }
}

/** One line: how it does, its name with both ends, and for how long. */
@Composable
private fun SubAgentRow(step: Step, look: TeamLook, onOpen: () -> Unit) {
    val agent = step.agent ?: return
    val colors = Nyx.colors
    val words = rememberWords()
    val time by seconds(look.now, runs = look.online && !look.closed && agent.state == State.Running)
    val state = agent.stateIn(look, words)
    val asks = step.id == look.asking
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = stringResource(R.string.agent_sub_open), role = Role.Button, onClick = onOpen)
            .semantics { stateDescription = state }
            .heightIn(min = Space.touch)
            .padding(horizontal = 14.dp, vertical = 6.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        StateMark(agent, look.closed)
        Text(agent.name, Modifier.weight(1f), style = AgentType.steps, color = colors.ink, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
        if (asks) {
            AsksTag()
        } else {
            agent.ending(time, words, look.closed)?.let {
                Text(it, style = AgentType.statusQuiet, color = if (agent.state == State.Failed) colors.problem else colors.muted, maxLines = 1)
            }
        }
        GlyphIcon(Glyphs.Forward, 13.dp, colors.muted)
    }
}

@Composable
internal fun AsksTag() = Tag(stringResource(R.string.agent_sub_asks_short), Tone.Accent)

/** The dots of one that works, a tick or a cross. */
@Composable
internal fun StateMark(agent: SubAgent, closed: Boolean) {
    val colors = Nyx.colors
    Box(Modifier.size(20.dp), contentAlignment = Alignment.Center) {
        when (agent.state) {
            State.Running -> if (closed) GlyphIcon(Glyphs.Idle, 17.dp, colors.muted) else WorkingDots(20.dp)
            State.Done -> GlyphIcon(Glyphs.Finished, 17.dp, colors.muted)
            State.Failed -> GlyphIcon(Glyphs.Failed, 17.dp, colors.problem)
        }
    }
}

/** How they do, as dots that lie over each other: three of them at most, one for each state before a second of any. */
@Composable
private fun StateStack(agents: List<SubAgent>, closed: Boolean) {
    val colors = Nyx.colors
    val shown = agents.map { it.state }.sorted().let { states -> (states.distinct() + states).take(minOf(3, states.size)).sorted() }
    Canvas(Modifier.size(24.dp, 20.dp)) {
        val dot = 5.dp.toPx()
        val step = 6.5.dp.toPx()
        shown.forEachIndexed { at, state ->
            val center = Offset(dot + at * step + 0.5.dp.toPx(), size.height / 2)
            drawCircle(colors.card, dot + 1.5.dp.toPx(), center)
            val color = when (state) {
                State.Running -> if (closed) colors.muted else colors.working
                State.Done -> colors.finished
                State.Failed -> colors.problem
            }
            drawCircle(color, dot, center)
        }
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
