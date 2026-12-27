package dev.nyx.android.agent

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.shape.RoundedCornerShape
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
import dev.nyx.android.agent.steps.CodeBlock
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxSheet
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.Space
import dev.nyx.android.link.PilotPrompt.Kind
import dev.nyx.android.link.PilotPrompt.Target
import dev.nyx.android.words.plainSymbols

private val ChipShape = RoundedCornerShape(14.dp)

private val Kind.word: Int
    get() = when (this) {
        Kind.Terminal -> R.string.agent_pointed_terminal
        Kind.Editor -> R.string.agent_pointed_file
        Kind.Diff -> R.string.agent_pointed_diff
        Kind.Web -> R.string.agent_pointed_web
    }

/** Something the person pointed at with Pilot: which it is, and the beginning of its text. A tap shows all of it. */
@Composable
internal fun PointedChip(target: Target, onOpen: () -> Unit) {
    val colors = Nyx.colors
    Row(
        Modifier
            .heightIn(min = Space.touch)
            .clip(ChipShape)
            .background(colors.card)
            .border(1.dp, colors.line, ChipShape)
            .clickable(onClickLabel = stringResource(R.string.agent_pointed_open), role = Role.Button, onClick = onOpen)
            .padding(horizontal = Space.s12, vertical = Space.s8),
        horizontalArrangement = Arrangement.spacedBy(Space.s8),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Letter(target.letter)
        Text(stringResource(target.kind.word), style = NyxType.tag, color = colors.muted, maxLines = 1)
        Text(
            plainSymbols(target.line),
            Modifier.weight(1f, fill = false),
            style = NyxType.path,
            color = colors.ink,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}

@Composable
private fun Letter(letter: Char) {
    val colors = Nyx.colors
    Box(
        Modifier.sizeIn(minWidth = 22.dp, minHeight = 22.dp).background(colors.tint, RoundedCornerShape(7.dp)),
        contentAlignment = Alignment.Center,
    ) { Text("$letter", style = NyxType.tag, color = colors.onTint) }
}

/** All that was shared of [target]. */
@Composable
internal fun PointedSheet(target: Target, onDismiss: () -> Unit) = NyxSheet(onDismiss) {
    val colors = Nyx.colors
    Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
        Letter(target.letter)
        Text(stringResource(target.kind.word), Modifier.semantics { heading() }, style = AgentType.sectionTitle)
    }
    // Of a terminal it is only the beginning of the quote.
    if (target.kind != Kind.Terminal) target.label?.let { Text(plainSymbols(it), style = NyxType.path, color = colors.muted) }
    if (target.quote.isNotBlank()) CodeBlock(plainSymbols(target.quote))
    target.note?.let { Text(it, style = NyxType.small, color = colors.muted) }
    if (target.styles.isNotEmpty()) CodeBlock(target.styles.joinToString("\n"))
}
