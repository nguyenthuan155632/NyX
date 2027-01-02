package dev.nyx.android.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentSide
import dev.nyx.android.agent.AgentTopBar
import dev.nyx.android.agent.SideSwitch
import dev.nyx.android.agent.statusLine
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SplitSize
import dev.nyx.android.design.described
import dev.nyx.android.home.LayoutMiniature
import dev.nyx.android.link.Pane
import dev.nyx.android.link.TermStatus
import dev.nyx.android.words.rememberWords

/**
 * The tab and its branch, with everything that can be done to the pane behind the three dots. An agent has the bar
 * of its conversation; what can be done is behind the picture of the panes there.
 */
@Composable
fun TerminalBar(place: TerminalPlace, status: TermStatus, actions: FrameActions) {
    val agent = place.current?.takeIf { it.kind == Pane.Kind.Agent }
    if (agent != null && actions.conversation != null) {
        // The tab says which session it is, so it is the name; the state then does not say it again.
        val title = place.tab?.title?.takeIf { it.isNotBlank() }
        val line = statusLine(agent, place.tab?.title.takeIf { title == null }, online = status !is TermStatus.ReadOnly, rememberWords())
        AgentTopBar(title ?: agent.name, line, AgentSide.Terminal, actions.back, { actions.conversation.invoke() }, onLook = actions.look)
        return
    }
    Row(
        Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = 4.dp, end = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphButton(Glyphs.Back, stringResource(R.string.back), actions.back)
        Column(Modifier.weight(1f)) {
            Text(
                place.title(rememberWords()),
                Modifier.semantics { heading() },
                style = NyxType.cardTitle,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            place.tab?.branch?.let { branch ->
                Row(
                    horizontalArrangement = Arrangement.spacedBy(5.dp),
                    verticalAlignment = Alignment.CenterVertically,
                ) {
                    GlyphIcon(Glyphs.Branch, 13.dp, Nyx.colors.muted)
                    Text(
                        branch,
                        style = NyxType.path,
                        color = Nyx.colors.muted,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
            }
        }
        if (actions.look != null) GlyphButton(Glyphs.Read, stringResource(R.string.look_from_here), actions.look)
        GlyphButton(Glyphs.More, stringResource(R.string.terminal_more), actions.more)
    }
}

/** What the bar and the strip hold, in a column beside the terminal of a wide screen. */
@Composable
fun TerminalSide(place: TerminalPlace, actions: FrameActions, end: @Composable () -> Unit = {}) {
    val colors = Nyx.colors
    Row(Modifier.fillMaxHeight().background(colors.background)) {
        Column(
            Modifier.width(190.dp).fillMaxHeight().padding(top = 12.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp),
        ) {
            Row(
                Modifier.heightIn(min = 48.dp).padding(end = 8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                GlyphButton(Glyphs.Back, stringResource(R.string.back), actions.back)
                Column(Modifier.weight(1f)) {
                    Text(
                        place.title(rememberWords()),
                        Modifier.semantics { heading() },
                        style = TerminalType.sideTitle,
                        maxLines = 1,
                        overflow = TextOverflow.Ellipsis,
                    )
                    place.tab?.branch?.let {
                        Text(it, style = TerminalType.sideBranch, color = colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                }
            }
            Column(
                Modifier.weight(1f).verticalScroll(rememberScrollState()).selectableGroup(),
                verticalArrangement = Arrangement.spacedBy(6.dp),
            ) {
                for (pane in place.panes) SidePane(pane, pane.id == place.pane) { actions.pane(pane.id) }
            }
            if (place.current?.kind == Pane.Kind.Agent && actions.conversation != null) {
                Box(Modifier.padding(start = 16.dp)) { SideSwitch(AgentSide.Terminal) { actions.conversation.invoke() } }
            }
            Row(Modifier.fillMaxWidth().padding(start = 16.dp, end = 8.dp, bottom = 14.dp), verticalAlignment = Alignment.Bottom) {
                place.tab?.layout?.let { layout ->
                    Box(
                        Modifier
                            .clip(RoundedCornerShape(10.dp))
                            .clickable(role = Role.Button, onClick = actions.more)
                            .described(stringResource(R.string.terminal_all_panes)),
                        // Beside the button that looks at the Mac, the large one leaves no room for the last button.
                    ) { LayoutMiniature(layout, place.panes, size = if (actions.look == null) SplitSize.Large else SplitSize.Card, selected = place.pane) }
                }
                Spacer(Modifier.weight(1f))
                if (actions.look != null) GlyphButton(Glyphs.Read, stringResource(R.string.look_from_here), actions.look)
                end()
            }
        }
        Box(Modifier.width(1.dp).fillMaxHeight().background(colors.line))
    }
}
