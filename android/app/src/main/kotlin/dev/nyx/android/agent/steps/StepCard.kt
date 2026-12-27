package dev.nyx.android.agent.steps

import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.ChangeCount
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.StepDetail

private val StepShape = RoundedCornerShape(14.dp)

/** One thing the agent did, on a line. Opened, it shows the lines of an edit or what a command printed. */
@Composable
fun StepCard(step: Step, open: Boolean, online: Boolean, onToggle: () -> Unit, onDetail: () -> Unit) {
    val colors = Nyx.colors
    val shape = StepShape
    val detail = step.detail

    if (open && detail == null && online) LaunchedEffect(step.id) { onDetail() }

    Column(Modifier.fillMaxWidth().clip(shape).background(colors.card).border(1.dp, colors.line, shape)) {
        Header(step, open, onToggle)
        val inside = Modifier.padding(start = 15.dp, end = 13.dp, bottom = 13.dp)
        when {
            open && detail is StepDetail.Diff -> DiffBlock(detail.lines, step.title, inside)
            open && detail is StepDetail.Output -> CodeBlock(detail.text, inside)
            step.excerpt != null -> CodeBlock(step.excerpt, inside)
            open -> Text(
                if (online) stringResource(R.string.agent_step_reading) else stringResource(R.string.agent_step_offline),
                inside,
                style = NyxType.small,
                color = colors.muted,
            )
        }
    }
}

@Composable
private fun Header(step: Step, open: Boolean, onToggle: () -> Unit) {
    val colors = Nyx.colors
    val turn by animateFloatAsState(if (open) 90f else 0f, label = "turn")
    val state = stringResource(if (open) R.string.agent_step_open else R.string.agent_step_closed)
    val below = if (open || step.excerpt != null) 8.dp else 13.dp
    Row(
        Modifier
            .fillMaxWidth()
            .clickable(onClickLabel = if (open) stringResource(R.string.close) else stringResource(R.string.open), onClick = onToggle)
            .semantics { stateDescription = state }
            // The border lies inside the card, so its width comes on top.
            .padding(start = 15.dp, end = 13.dp, top = 13.dp, bottom = below),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(step.kind.glyph(), 19.dp, if (step.failed) colors.bad else colors.muted)
        Text(
            step.title,
            Modifier.weight(1f),
            style = NyxType.step,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        (step.result ?: step.note)?.let { words ->
            Text(
                words,
                Modifier.widthIn(max = 160.dp),
                style = NyxType.path,
                color = colors.muted,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
        }
        if (step.added != null || step.removed != null) {
            ChangeCount(step.added, step.removed)
        }
        GlyphIcon(Glyphs.Forward, 15.dp, colors.muted, Modifier.graphicsLayer { rotationZ = turn })
    }
}

private fun Step.Kind.glyph(): Glyph = when (this) {
    Step.Kind.Read -> Glyphs.Read
    Step.Kind.Edit -> Glyphs.Pencil
    Step.Kind.Run -> Glyphs.Prompt
    Step.Kind.Search -> Glyphs.Search
    Step.Kind.Other -> Glyphs.Other
}
