package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.words.rememberWords

/** The name, and behind it what the agent may do unasked, when that is not as usual. The mode takes half at most from the name. */
@Composable
internal fun NameLine(name: String, mode: String?) = Layout({
    Text(name, Modifier.semantics { heading() }, style = NyxType.cardTitle, maxLines = 1, overflow = TextOverflow.Ellipsis)
    if (mode != null) Mode(mode)
}) { parts, limits ->
    val loose = limits.copy(minWidth = 0, minHeight = 0)
    val gap = 6.dp.roundToPx()
    val wanted = parts[0].maxIntrinsicWidth(Constraints.Infinity)
    val tag = parts.getOrNull(1)?.measure(loose.copy(maxWidth = maxOf(limits.maxWidth - wanted - gap, (limits.maxWidth - gap) / 2, 0)))
    val before = tag?.let { it.width + gap } ?: 0
    val text = parts[0].measure(loose.copy(maxWidth = (limits.maxWidth - before).coerceAtLeast(0)))
    val height = maxOf(text.height, tag?.height ?: 0)
    layout(text.width + before, height) {
        text.placeRelative(0, (height - text.height) / 2)
        tag?.placeRelative(text.width + gap, (height - tag.height) / 2)
    }
}

/** Smaller than the tags of a list: here it stands beside a name, in what little room the actions leave. */
@Composable
private fun Mode(mode: String) = Box(
    Modifier.background(Nyx.colors.sunken, RoundedCornerShape(6.dp)).padding(horizontal = 5.dp, vertical = 2.dp),
) { Text(mode, style = AgentType.mode, color = Nyx.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis) }

/**
 * How the agent does, then its model and how full its context is: one line of text. The state is never cut for the others.
 * A long model is cut in its middle, and where nothing readable would be left of it the context goes first. All of it is in
 * the sheet that a tap opens.
 */
@Composable
internal fun StateLine(status: StatusLine, info: AgentInfo?) {
    val model = info?.model?.takeIf { it.isNotBlank() }
    val context = info?.context(rememberWords())
    Layout({
        State(status)
        More(model.orEmpty())
        More(context.orEmpty())
    }) { parts, limits ->
        val loose = limits.copy(minWidth = 0, minHeight = 0)
        val state = parts[0].measure(loose)
        val room = limits.maxWidth - state.width
        val wanted = parts[1].maxIntrinsicWidth(Constraints.Infinity)
        val last = parts[2].maxIntrinsicWidth(Constraints.Infinity)
        val readable = minOf(wanted, (READABLE * fontScale).roundToPx())
        val named = room >= readable
        // With a large font there may be room for the number alone.
        val both = room - last >= if (named) readable else 0
        val name = parts[1].measure(loose.copy(maxWidth = (if (both) room - last else room).coerceAtLeast(0)))
        val end = parts[2].measure(loose.copy(maxWidth = last))
        val height = maxOf(state.height, name.height)
        layout(state.width + (if (named) name.width else 0) + (if (both) end.width else 0), height) {
            state.placeRelative(0, (height - state.height) / 2)
            if (named) name.placeRelative(state.width, (height - name.height) / 2)
            if (both) end.placeRelative(state.width + if (named) name.width else 0, (height - end.height) / 2)
        }
    }
}

/** The least of a model that still says which it is, at the usual size of the font. */
private val READABLE = 64.dp

@Composable
private fun More(text: String) = Text(
    if (text.isEmpty()) "" else stringResource(R.string.agent_info_more, text),
    style = AgentType.statusQuiet,
    color = Nyx.colors.muted,
    maxLines = 1,
    overflow = TextOverflow.MiddleEllipsis,
)

@Composable
private fun State(line: StatusLine) {
    val colors = Nyx.colors
    Row(
        Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when (line.tone) {
            StatusTone.Quiet -> Unit
            StatusTone.Working -> WorkingDots(14.dp)
            StatusTone.Waiting -> GlyphIcon(Glyphs.Waiting, 14.dp, colors.accent, onTop = colors.onAccent)
            StatusTone.Finished -> GlyphIcon(Glyphs.Finished, 14.dp, colors.good)
            StatusTone.Stopped -> GlyphIcon(Glyphs.Cross, 14.dp, colors.bad)
        }
        Text(line.text, style = line.tone.style, color = line.tone.color, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

private val StatusTone.style: TextStyle
    get() = when (this) {
        StatusTone.Quiet -> AgentType.statusQuiet
        StatusTone.Working, StatusTone.Finished -> AgentType.status
        StatusTone.Waiting, StatusTone.Stopped -> AgentType.statusStrong
    }

private val StatusTone.color
    @Composable get() = when (this) {
        StatusTone.Waiting -> Nyx.colors.onTint
        StatusTone.Stopped -> Nyx.colors.bad
        else -> Nyx.colors.muted
    }
