package dev.nyx.android.agent

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.sub.TeamCount
import dev.nyx.android.agent.sub.label
import dev.nyx.android.design.CountBadge
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Menu
import dev.nyx.android.design.MenuItem
import dev.nyx.android.design.Nyx
import dev.nyx.android.words.rememberWords

/** The way to the subagents of an agent, from the bar at the top. What they do is only known while the Mac is reached: [live]. */
class TeamAction(val count: TeamCount, val live: Boolean = true, val onOpen: () -> Unit) {
    val works: Boolean get() = live && count.working > 0
}

/** The least room for the name and the state, for a font of the usual size. */
private val TEXT_ROOM = 140.dp

private val ACTION = 48.dp

/** Whether two actions fit beside the text, of which [room] is left with none of them. */
internal fun bothFit(room: Dp, fontScale: Float): Boolean = room - ACTION * 2 >= TEXT_ROOM * fontScale.coerceAtLeast(1f)

/** To a picture of what the agent works on, and to its subagents. When not [both] fit they are behind the three dots. */
@Composable
internal fun TopActions(onLook: (() -> Unit)?, team: TeamAction?, both: Boolean) {
    val look = stringResource(R.string.look_from_here)
    if (onLook == null || team == null || both) {
        if (onLook != null) GlyphButton(Glyphs.Read, look, onLook)
        if (team != null) Counted(Glyphs.Agents, team, stringResource(R.string.agent_subs_show), team.onOpen)
        return
    }
    val agents = team.count.label(rememberWords(), team.live).orEmpty()
    var open by remember { mutableStateOf(false) }
    Box {
        Counted(Glyphs.More, team, stringResource(R.string.agent_more)) { open = true }
        Menu(open, { open = false }, listOf(MenuItem(agents, Glyphs.Agents, onClick = team.onOpen), MenuItem(look, Glyphs.Read, onClick = onLook)))
    }
}

/** An action with the number of those that work, or of all of them once none does. */
@Composable
private fun Counted(glyph: Glyph, team: TeamAction, action: String, onClick: () -> Unit) {
    val said = team.count.label(rememberWords(), team.live).orEmpty()
    Box(contentAlignment = Alignment.Center) {
        Box(
            Modifier
                .size(ACTION)
                .clip(CircleShape)
                .clickable(onClickLabel = action, role = Role.Button, onClick = onClick)
                .semantics { contentDescription = said },
        )
        GlyphIcon(glyph, 23.dp, if (team.works) Nyx.colors.onTint else Nyx.colors.ink)
        // It lies over the edge of what can be tapped.
        CountBadge(if (team.works) team.count.working else team.count.all, Modifier.align(Alignment.Center).offset(12.dp, (-11).dp), quiet = !team.works)
    }
}
