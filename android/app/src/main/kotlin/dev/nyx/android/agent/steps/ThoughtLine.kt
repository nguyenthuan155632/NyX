package dev.nyx.android.agent.steps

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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.agent.AgentType
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.Space
import dev.nyx.android.link.AgentItem.Thought
import dev.nyx.android.words.rememberWords

/** A thought among the steps of a group. Only one with words leads somewhere. */
@Composable
internal fun ThoughtLine(thought: Thought, onOpen: () -> Unit) =
    QuietLine(Glyphs.Thought, thoughtInWords(listOf(thought), rememberWords()), onOpen.takeIf { thought.hasText }, Modifier.padding(start = 28.dp, end = Space.s8))

/** One line beside what is said and done. With [onOpen] there is more to read, which the arrow says. */
@Composable
internal fun QuietLine(glyph: Glyph, text: String, onOpen: (() -> Unit)?, inside: Modifier = Modifier, bad: Boolean = false) {
    val colors = Nyx.colors
    val color = if (bad) colors.bad else colors.muted
    Row(
        Modifier
            .fillMaxWidth()
            .clip(KeyShape)
            .then(if (onOpen == null) Modifier else Modifier.clickable(onClickLabel = stringResource(R.string.open), role = Role.Button, onClick = onOpen))
            .heightIn(min = Space.quietRow)
            .then(inside)
            // Without it two that take more than one line would read as one text.
            .padding(vertical = Space.s4),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(glyph, 16.dp, color)
        Text(text, Modifier.weight(1f, fill = false), style = AgentType.steps, color = color, maxLines = 4, overflow = TextOverflow.Ellipsis)
        if (onOpen != null) GlyphIcon(Glyphs.Forward, 13.dp, color)
    }
}
