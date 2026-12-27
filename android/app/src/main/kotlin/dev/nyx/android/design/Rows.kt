package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp

/** The quiet heading over a group of cards or rows. */
@Composable
fun SectionTitle(text: String, modifier: Modifier = Modifier) = Text(
    text,
    modifier.padding(4.dp).semantics { heading() },
    style = NyxType.label,
    color = Nyx.colors.muted,
)

/** A card that holds [ListRow]s. Put a [RowDivider] between two of them. */
@Composable
fun ListCard(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    val colors = Nyx.colors
    Column(
        modifier
            .fillMaxWidth()
            .clip(CardShape)
            .background(colors.card)
            .border(1.dp, colors.line, CardShape)
            .padding(horizontal = 1.dp, vertical = 5.dp),
        content = content,
    )
}

/** Starts at the text of the rows: after their icon when they have one. */
@Composable
fun RowDivider(afterGlyph: Boolean = false) = Divider(Modifier.padding(start = if (afterGlyph) 52.dp else 16.dp, end = 16.dp))

/** A title with an optional note, an icon before and anything after: an arrow, a [NyxSwitch], a tick. */
@Composable
fun ListRow(
    title: String,
    modifier: Modifier = Modifier,
    note: String? = null,
    glyph: Glyph? = null,
    onClick: (() -> Unit)? = null,
    trailing: @Composable () -> Unit = { if (onClick != null) GlyphIcon(Glyphs.Forward, 17.dp, Nyx.colors.muted) },
) {
    val colors = Nyx.colors
    Row(
        modifier
            .fillMaxWidth()
            .then(if (onClick != null) Modifier.clickable(role = Role.Button, onClick = onClick) else Modifier)
            .heightIn(min = 60.dp)
            .padding(horizontal = 16.dp, vertical = 6.dp),
        horizontalArrangement = Arrangement.spacedBy(14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (glyph != null) GlyphIcon(glyph, 22.dp, colors.muted)
        Column(Modifier.weight(1f), Arrangement.spacedBy(1.dp)) {
            Text(title, style = NyxType.listTitle)
            if (note != null) Text(note, style = NyxType.listNote, color = colors.muted)
        }
        trailing()
    }
}
