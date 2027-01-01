package dev.nyx.android.agent.commands

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Tag
import dev.nyx.android.design.Tone
import dev.nyx.android.link.AgentCommand

private val Shape = RoundedCornerShape(22.dp)
private val RowHeight = 54.dp

/** Six of them, and a bit of the next one, which says that there are more. */
private const val ROWS = 6.4f

/** What can be typed after the "/" or the "$", over the field. With [firstIsNext] the button to send takes the first one. */
@Composable
internal fun CommandList(commands: List<AgentCommand>, firstIsNext: Boolean, onPick: (AgentCommand) -> Unit, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    val list = rememberLazyListState()
    // Another letter is another list: the best is at its top.
    LaunchedEffect(commands) { list.scrollToItem(0) }
    LazyColumn(
        modifier
            .testTag("commands")
            .shadow(10.dp, Shape, ambientColor = colors.scrim, spotColor = colors.scrim)
            .background(colors.card, Shape)
            .border(1.dp, colors.line, Shape)
            .clip(Shape)
            .heightIn(max = RowHeight * ROWS * LocalDensity.current.fontScale.coerceIn(1f, 1.4f)),
        list,
        PaddingValues(5.dp),
    ) {
        itemsIndexed(commands, key = { at, it -> "$at ${it.name}" }) { at, command ->
            CommandRow(command, next = firstIsNext && at == 0) { onPick(command) }
        }
    }
}

@Composable
private fun CommandRow(command: AgentCommand, next: Boolean, onPick: () -> Unit) {
    val colors = Nyx.colors
    Row(
        Modifier
            .fillMaxWidth()
            .heightIn(min = RowHeight)
            .clip(RoundedCornerShape(17.dp))
            .background(if (next) colors.sunken else colors.card)
            .clickable(onClickLabel = stringResource(R.string.agent_command_take), onClick = onPick)
            .padding(horizontal = 12.dp, vertical = 6.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f), Arrangement.spacedBy(1.dp)) {
            Row(horizontalArrangement = Arrangement.spacedBy(7.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    command.name,
                    style = NyxType.path,
                    color = colors.ink,
                    maxLines = 1,
                    overflow = TextOverflow.MiddleEllipsis,
                )
                command.args?.let {
                    Text(it, Modifier.weight(1f, fill = false), style = NyxType.path, color = colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
                }
            }
            command.about?.let {
                Text(it, style = NyxType.small, color = colors.muted, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        if (command.opensMenu) GlyphIcon(Glyphs.Prompt, 17.dp, colors.muted, description = stringResource(R.string.agent_command_menu))
        sourceWord(command.source)?.let { Tag(stringResource(it), if (command.source == "builtin") Tone.Quiet else Tone.Accent) }
    }
}

@StringRes
private fun sourceWord(source: String): Int? = when (source) {
    "builtin" -> R.string.agent_command_builtin
    "user" -> R.string.agent_command_yours
    "project" -> R.string.agent_command_project
    "plugin" -> R.string.agent_command_plugin
    "skill" -> R.string.agent_command_skill
    else -> null
}
