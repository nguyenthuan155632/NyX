package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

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
    titleModifier: Modifier = Modifier,
) {
    Row(
        modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 4.dp, end = 10.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (onBack != null) GlyphButton(Glyphs.Back, "Back", onBack) else Spacer(Modifier.width(12.dp))
        Column(titleModifier.weight(1f)) {
            Text(
                name,
                Modifier.semantics { heading() },
                style = NyxType.cardTitle,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Status(status)
        }
        if (onSwitch != null) SideSwitch(side, onSwitch)
    }
}

@Composable
private fun Status(line: StatusLine) {
    val colors = Nyx.colors
    Row(
        Modifier.semantics { liveRegion = LiveRegionMode.Polite },
        horizontalArrangement = Arrangement.spacedBy(6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        when (line.tone) {
            Tone.Quiet -> Unit
            Tone.Working -> WorkingDots(14.dp)
            Tone.Waiting -> GlyphIcon(Glyphs.Waiting, 14.dp, colors.accent, onTop = colors.onAccent)
            Tone.Finished -> GlyphIcon(Glyphs.Finished, 14.dp, colors.good)
            Tone.Stopped -> GlyphIcon(Glyphs.Cross, 14.dp, colors.bad)
        }
        Text(
            line.text,
            style = when (line.tone) {
                Tone.Quiet -> AgentType.statusQuiet
                Tone.Working, Tone.Finished -> AgentType.status
                Tone.Waiting, Tone.Stopped -> AgentType.statusStrong
            },
            color = when (line.tone) {
                Tone.Waiting -> colors.onTint
                Tone.Stopped -> colors.bad
                else -> colors.muted
            },
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
internal fun SideSwitch(side: AgentSide, onSwitch: (AgentSide) -> Unit) {
    Row(
        Modifier
            .background(Nyx.colors.sunken, RoundedCornerShape(15.dp))
            .padding(3.dp)
            .selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(2.dp),
    ) {
        Segment(AgentGlyphs.Chat, "Chat", side == AgentSide.Chat) { onSwitch(AgentSide.Chat) }
        Segment(AgentGlyphs.Terminal, "Terminal", side == AgentSide.Terminal) { onSwitch(AgentSide.Terminal) }
    }
}

@Composable
private fun Segment(glyph: Glyph, name: String, selected: Boolean, onSelect: () -> Unit) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(12.dp)
    Box(
        Modifier
            .size(44.dp, 40.dp)
            .clip(shape)
            .background(if (selected) colors.card else Color.Transparent)
            .border(1.dp, if (selected) colors.line else Color.Transparent, shape)
            .selectable(selected, role = Role.Tab) { if (!selected) onSelect() }
            .semantics { contentDescription = name },
        contentAlignment = Alignment.Center,
    ) { GlyphIcon(glyph, 21.dp, if (selected) colors.onTint else colors.muted) }
}
