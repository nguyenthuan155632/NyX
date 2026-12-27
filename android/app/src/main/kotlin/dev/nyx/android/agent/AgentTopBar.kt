package dev.nyx.android.agent

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.Segment
import dev.nyx.android.design.Segments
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
    /** What it runs with: the essentials follow the state. A tap on the title shows all of it, with [onInfo]. */
    info: AgentInfo? = null,
    onInfo: () -> Unit = {},
    /** To a picture of what the agent works on. */
    onLook: (() -> Unit)? = null,
    /** The way to its subagents. */
    team: TeamAction? = null,
) {
    BoxWithConstraints(modifier.fillMaxWidth()) {
        val beside = (if (onBack != null) 48.dp else 12.dp) + (if (onSwitch != null) SWITCH else 0.dp) + 22.dp
        val both = bothFit(maxWidth - beside, LocalDensity.current.fontScale)
        Row(
            Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 4.dp, end = 10.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (onBack != null) GlyphButton(Glyphs.Back, stringResource(R.string.back), onBack) else Spacer(Modifier.width(12.dp))
            val mode = info?.unusualMode
            Column(
                Modifier
                    .weight(1f)
                    .clip(KeyShape)
                    .titleTaps(onInfo.takeIf { mode != null || info?.line(rememberWords()) != null }, onHoldTitle)
                    // The round corners cut what lies in them: the first letter of the last line.
                    .padding(4.dp),
                Arrangement.spacedBy(3.dp),
            ) {
                NameLine(name, mode)
                StateLine(status, info)
            }
            TopActions(onLook, team, both)
            if (onSwitch != null) {
                Spacer(Modifier.width(4.dp))
                SideSwitch(side, onSwitch)
            }
        }
    }
}

/** The switch and the space before it. */
private val SWITCH = 101.dp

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
