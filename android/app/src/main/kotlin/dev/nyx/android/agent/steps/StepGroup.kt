package dev.nyx.android.agent.steps

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.agent.WorkingDots
import dev.nyx.android.design.ChangeCount
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Space
import dev.nyx.android.link.AgentItem
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.AgentItem.Thought
import dev.nyx.android.words.rememberWords

/**
 * The steps and thoughts between two messages, which is the [work], as one quiet line. Unfolded, each has a line of its own
 * that leads to its detail.
 */
@Composable
fun StepGroup(work: List<AgentItem>, open: Boolean, onToggle: () -> Unit, onStep: (Step) -> Unit, onThought: (Thought) -> Unit = {}) {
    val colors = Nyx.colors
    val steps = work.filterIsInstance<Step>()
    val thoughts = work.filterIsInstance<Thought>()
    val told = thoughts.filter { it.hasText }
    // What is the only thing to open opens at once.
    val alone = steps.singleOrNull().takeIf { told.isEmpty() }
    val single = alone != null || steps.isEmpty() && told.size <= 1
    val leads = steps.isNotEmpty() || told.isNotEmpty()
    // Those that were denied are counted for themselves.
    val failed = steps.count { it.failed && (alone != null || !it.denied) }
    val turn by animateFloatAsState(if (open) 90f else 0f, label = "turn")
    val state = stringResource(if (open) R.string.agent_step_open else R.string.agent_step_closed)
    Column {
        Row(
            Modifier
                .fillMaxWidth()
                .clip(KeyShape)
                .clickable(
                    enabled = leads,
                    onClickLabel = stringResource(if (open && !single) R.string.close else R.string.open),
                    role = Role.Button,
                    onClick = { if (alone != null) onStep(alone) else if (single) onThought(told.single()) else onToggle() },
                )
                .semantics { if (!single) stateDescription = state }
                .heightIn(min = Space.quietRow)
                .padding(end = Space.s8)
                .padding(vertical = Space.s4),
            horizontalArrangement = Arrangement.spacedBy(10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            GlyphIcon((steps.lastOrNull { it.kind != Step.Kind.Other } ?: steps.lastOrNull())?.kind?.glyph() ?: Glyphs.Thought, 18.dp, if (failed > 0) colors.bad else colors.muted)
            Text(
                buildAnnotatedString {
                    append(stepsInWords(work, rememberWords()))
                    if (failed > 0) {
                        append(" · ")
                        val words = alone?.result ?: pluralStringResource(R.plurals.agent_steps_failed, failed, failed)
                        withStyle(SpanStyle(colors.bad)) { append(words) }
                    }
                },
                Modifier.weight(1f, fill = false),
                style = AgentType.steps,
                color = colors.muted,
                maxLines = 3,
                overflow = TextOverflow.Ellipsis,
            )
            if (leads) GlyphIcon(Glyphs.Forward, 13.dp, colors.muted, Modifier.graphicsLayer { rotationZ = if (single) 0f else turn })
        }
        if (open && !single) {
            for (item in work) {
                if (item is Step) StepLine(item) { onStep(item) }
                if (item is Thought) ThoughtLine(item) { onThought(item) }
            }
        }
    }
}

@Composable
private fun StepLine(step: Step, onClick: () -> Unit) {
    val colors = Nyx.colors
    val target = targetOf(step.title)
    val failed = stringResource(R.string.agent_step_failed)
    Row(
        Modifier
            .fillMaxWidth()
            .clip(KeyShape)
            .clickable(onClickLabel = stringResource(R.string.open), role = Role.Button, onClick = onClick)
            .semantics { if (step.failed) stateDescription = failed }
            .heightIn(min = Space.quietRow)
            .padding(start = 28.dp, end = Space.s8)
            .padding(vertical = Space.s4),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(step.kind.glyph(), 16.dp, colors.muted)
        Text(
            buildAnnotatedString {
                if (target == null) {
                    append(step.title)
                } else {
                    withStyle(SpanStyle(colors.muted)) { append(target.first) }
                    append(" ")
                    append(target.second)
                }
            },
            Modifier.weight(1f),
            style = AgentType.steps,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        (step.result ?: step.note)?.let {
            Text(
                it,
                Modifier.widthIn(max = 130.dp),
                style = NyxType.path,
                color = if (step.failed) colors.bad else colors.muted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (step.added != null || step.removed != null) ChangeCount(step.added, step.removed)
        if (step.failed) GlyphIcon(Glyphs.CrossSmall, 14.dp, colors.bad)
    }
}

/** What the agent does at this moment. Without an [activity] it thinks. */
@Composable
fun LiveStep(activity: String?) = Row(
    Modifier.heightIn(min = Space.quietRow).semantics { liveRegion = LiveRegionMode.Polite },
    horizontalArrangement = Arrangement.spacedBy(10.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    val colors = Nyx.colors
    val what = activity?.trimEnd('…', '.')?.ifBlank { null } ?: stringResource(R.string.agent_thinking)
    val target = targetOf(what)
    WorkingDots(18.dp)
    Text(
        buildAnnotatedString {
            append(target?.first ?: what)
            if (target != null) {
                append(" ")
                withStyle(SpanStyle(colors.ink)) { append(target.second) }
            }
            append("…")
        },
        style = AgentType.steps,
        color = colors.muted,
        maxLines = 2,
        overflow = TextOverflow.Ellipsis,
    )
}

internal fun Step.Kind.glyph(): Glyph = when (this) {
    Step.Kind.Read -> Glyphs.Read
    Step.Kind.Edit -> Glyphs.Pencil
    Step.Kind.Run -> Glyphs.Prompt
    Step.Kind.Search -> Glyphs.Search
    Step.Kind.Other -> Glyphs.Other
}
