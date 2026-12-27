package dev.nyx.android.agent

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Segment
import dev.nyx.android.design.Segments
import dev.nyx.android.design.Space
import dev.nyx.android.design.Tag
import dev.nyx.android.design.Tone
import dev.nyx.android.design.described
import dev.nyx.android.link.AgentInfo
import dev.nyx.android.words.rememberWords

/** The two ways to look at the pane of an agent. */
enum class AgentSide { Chat, Terminal }

/**
 * The bar of an agent, the same over its conversation and over its terminal. Without [onSwitch] there is no
 * switch, and without [onBack] no arrow: beside each other both sides are in view.
 */
@Composable
fun AgentTopBar(
    name: String,
    status: StatusLine,
    side: AgentSide,
    onBack: (() -> Unit)?,
    onSwitch: ((AgentSide) -> Unit)?,
    modifier: Modifier = Modifier,
    onHoldTitle: (() -> Unit)? = null,
    /** What it runs with, on a line of its own. A tap on the title shows all of it, with [onInfo]. */
    info: AgentInfo? = null,
    onInfo: () -> Unit = {},
    /** To a picture of what the agent works on. */
    onLook: (() -> Unit)? = null,
    /** Beside the status: the way to its subagents. */
    team: (@Composable (Modifier) -> Unit)? = null,
) {
    Row(
        modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 4.dp, end = 10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (onBack != null) GlyphButton(Glyphs.Back, stringResource(R.string.back), onBack) else Spacer(Modifier.width(12.dp))
        val line = info?.line(rememberWords())
        val mode = info?.unusualMode
        Column(
            Modifier
                .weight(1f)
                .clip(KeyShape)
                .titleTaps(onInfo.takeIf { line != null || mode != null }, onHoldTitle)
                // The round corners cut what lies in them: the first letter of the last line.
                .padding(4.dp),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(Space.s8), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    name,
                    Modifier.semantics { heading() },
                    style = NyxType.cardTitle,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
                // The name comes first: what is cut of the mode is in the sheet.
                if (mode != null) Tag(mode, Tone.Accent, Modifier.weight(1f, fill = false))
            }
            Row(horizontalArrangement = Arrangement.spacedBy(Space.s8), verticalAlignment = Alignment.CenterVertically) {
                Status(status, Modifier.weight(1f, fill = false))
                team?.invoke(Modifier)
            }
            if (line != null) Text(line, style = AgentType.info, color = Nyx.colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (onLook != null) GlyphButton(Glyphs.Read, stringResource(R.string.look_from_here), onLook)
        if (onSwitch != null) {
            Spacer(Modifier.width(4.dp))
            SideSwitch(side, onSwitch)
        }
    }
}

@Composable
private fun Status(line: StatusLine, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    Row(
        modifier.semantics {
            liveRegion = LiveRegionMode.Polite
            if (line.glyphOnly) contentDescription = line.text
        },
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
        if (!line.glyphOnly) Text(
            line.text,
            style = when (line.tone) {
                StatusTone.Quiet -> AgentType.statusQuiet
                StatusTone.Working, StatusTone.Finished -> AgentType.status
                StatusTone.Waiting, StatusTone.Stopped -> AgentType.statusStrong
            },
            color = when (line.tone) {
                StatusTone.Waiting -> colors.onTint
                StatusTone.Stopped -> colors.bad
                else -> colors.muted
            },
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
internal fun SideSwitch(side: AgentSide, onSwitch: (AgentSide) -> Unit) = Segments {
    for ((each, glyph, name) in Sides) {
        val chosen = side == each
        Segment(chosen, { if (!chosen) onSwitch(each) }, Modifier.width(44.dp).described(stringResource(name))) {
            GlyphIcon(glyph, 21.dp, if (chosen) Nyx.colors.onTint else it)
        }
    }
}

private val Sides = listOf(
    Triple(AgentSide.Chat, Glyphs.Chat, R.string.agent_chat),
    Triple(AgentSide.Terminal, Glyphs.Prompt, R.string.agent_terminal),
)

@Composable
private fun Modifier.titleTaps(onTap: (() -> Unit)?, onHold: (() -> Unit)?): Modifier =
    if (onTap == null && onHold == null) {
        this
    } else {
        combinedClickable(
            onClickLabel = stringResource(R.string.agent_info_open).takeIf { onTap != null },
            role = Role.Button,
            onLongClick = onHold,
            onClick = onTap ?: {},
        )
    }
