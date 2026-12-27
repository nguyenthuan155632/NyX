package dev.nyx.android.agent.sub

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.design.Divider
import dev.nyx.android.design.GlyphButton
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.AgentItem.Step
import dev.nyx.android.link.SubAgent.State
import dev.nyx.android.words.rememberWords

/** Every subagent of the conversation. [onJump] leads to where one was started. */
@Composable
internal fun TeamSheet(
    team: List<Member>,
    count: TeamCount,
    look: TeamLook,
    onOpen: (Step) -> Unit,
    onJump: (Step) -> Unit,
    onDismiss: () -> Unit,
) = NyxSheet(onDismiss, stringResource(R.string.agent_subs_title), scrolls = false) { close ->
    val list = rememberLazyListState()
    // At its top it stays there, so that whoever begins to ask comes into view and not above it.
    remember(team) { Snapshot.withoutReadObservation { if (list.firstVisibleItemIndex == 0) list.requestScrollToItem(0) } }
    LazyColumn(Modifier.weight(1f, fill = false).fillMaxWidth().testTag("agents"), list) {
        items(team, key = { it.step.id }, contentType = { "agent" }) { member ->
            Column(Modifier.animateItem()) {
                if (member != team.first()) Divider(Modifier.padding(start = 32.dp))
                MemberRow(member, look, { close { onOpen(member.step) } }) { close { onJump(member.step) } }
            }
        }
        val elsewhere = count.working - team.count { it.agent.state == State.Running }
        if (elsewhere > 0) {
            item(key = "elsewhere") {
                Text(
                    pluralStringResource(R.plurals.agent_subs_elsewhere, elsewhere, elsewhere),
                    Modifier.padding(top = 14.dp),
                    style = NyxType.small,
                    color = Nyx.colors.muted,
                )
            }
        }
    }
}

@Composable
private fun MemberRow(member: Member, look: TeamLook, onOpen: () -> Unit, onJump: () -> Unit) {
    val agent = member.agent
    val colors = Nyx.colors
    val words = rememberWords()
    val time by seconds(look.now, runs = look.online && !look.closed && agent.state == State.Running)
    val state = agent.stateIn(look, words)
    Row(verticalAlignment = Alignment.CenterVertically) {
        Row(
            Modifier
                .weight(1f)
                .clip(KeyShape)
                .clickable(onClickLabel = stringResource(R.string.agent_sub_open), role = Role.Button, onClick = onOpen)
                .semantics { stateDescription = state }
                .heightIn(min = 62.dp)
                .padding(vertical = 8.dp),
            Arrangement.spacedBy(12.dp),
            Alignment.CenterVertically,
        ) {
            StateMark(agent, look.closed)
            Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
                Text(agent.name, style = NyxType.paneName, maxLines = 1, overflow = TextOverflow.MiddleEllipsis)
                agent.facts(time, words, look.closed)?.let {
                    Text(it, style = AgentType.statusQuiet, color = colors.muted, maxLines = 2, overflow = TextOverflow.Ellipsis)
                }
            }
            if (member.asks) AsksTag()
        }
        More(agent.name, onJump)
    }
}

@Composable
private fun More(name: String, onJump: () -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        GlyphButton(Glyphs.More, stringResource(R.string.agent_sub_more, name), { open = true })
        DropdownMenu(open, { open = false }, containerColor = Nyx.colors.card) {
            DropdownMenuItem({ Text(stringResource(R.string.agent_sub_jump), style = NyxType.status, color = Nyx.colors.ink) }, { open = false; onJump() })
        }
    }
}
