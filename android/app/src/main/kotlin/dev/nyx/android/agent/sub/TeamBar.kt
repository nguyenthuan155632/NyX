package dev.nyx.android.agent.sub

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.agent.WorkingDots
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.TagShape
import dev.nyx.android.words.rememberWords

/** In the bar at the top: how many subagents there are, and the way to all of them. */
@Composable
internal fun TeamPill(count: TeamCount, short: Boolean, onOpen: () -> Unit, modifier: Modifier = Modifier) {
    val text = count.label(short, rememberWords()) ?: return
    val colors = Nyx.colors
    Row(
        modifier
            .clip(TagShape)
            .background(colors.sunken)
            .clickable(onClickLabel = stringResource(R.string.agent_subs_show), role = Role.Button, onClick = onOpen)
            .heightIn(min = 26.dp)
            .padding(start = 8.dp, end = 6.dp),
        Arrangement.spacedBy(5.dp),
        Alignment.CenterVertically,
    ) {
        Text(text, Modifier.weight(1f, fill = false), style = AgentType.status, color = colors.ink, maxLines = 1, overflow = TextOverflow.Ellipsis)
        GlyphIcon(Glyphs.Forward, 11.dp, colors.muted)
    }
}

/** Over the field, while [working] of them do: the way to all of them from wherever the conversation is. */
@Composable
internal fun TeamBar(working: Int, asks: Boolean, onOpen: () -> Unit, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    Row(
        modifier
            .fillMaxWidth()
            .clip(KeyShape)
            .background(colors.card)
            .border(1.dp, colors.line, KeyShape)
            .clickable(onClickLabel = stringResource(R.string.agent_subs_show), role = Role.Button, onClick = onOpen)
            .heightIn(min = 38.dp)
            .padding(horizontal = 14.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        WorkingDots(18.dp)
        Text(
            pluralStringResource(R.plurals.agent_subs_at_work, working, working),
            Modifier.weight(1f),
            style = AgentType.status,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
        if (asks) AsksTag()
        GlyphIcon(Glyphs.Forward, 13.dp, colors.muted)
    }
}
