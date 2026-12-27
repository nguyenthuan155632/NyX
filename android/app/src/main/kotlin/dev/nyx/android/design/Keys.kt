package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp

/** The keys a phone keyboard lacks, in one or two rows of [KeyCap]s over the keyboard. */
@Composable
fun KeyPad(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier.fillMaxWidth().background(Nyx.colors.sunken).padding(horizontal = 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(6.dp),
        content = content,
    )
}

/** One row of a [KeyPad]. Give each key a weight. */
@Composable
fun KeyLine(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) =
    Row(modifier.fillMaxWidth(), Arrangement.spacedBy(6.dp), content = content)

/**
 * A key with a name ("Esc"), or with a sign in the letters of the terminal when [sign] is set. A [held] key fills
 * with the accent. [description] is what a screen reader says; [state] tells it that a key is held or locked.
 */
@Composable
fun KeyCap(
    text: String,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    sign: Boolean = false,
    held: Boolean = false,
    state: String? = null,
    onDoubleClick: (() -> Unit)? = null,
) = Cap(description, onClick, modifier, held, state, onDoubleClick) { color ->
    CappedFontScale {
        Text(text, style = if (sign) NyxType.keySign else NyxType.key, color = color, maxLines = 1)
    }
}

/** A key with an icon. */
@Composable
fun KeyCap(
    glyph: Glyph,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    held: Boolean = false,
    state: String? = null,
    onDoubleClick: (() -> Unit)? = null,
) = Cap(description, onClick, modifier, held, state, onDoubleClick) { GlyphIcon(glyph, 20.dp, it) }

@Composable
private fun Cap(
    description: String,
    onClick: () -> Unit,
    modifier: Modifier,
    held: Boolean,
    state: String?,
    onDoubleClick: (() -> Unit)?,
    content: @Composable (Color) -> Unit,
) {
    val colors = Nyx.colors
    Box(
        modifier
            .height(46.dp)
            .clip(KeyShape)
            .background(if (held) colors.accent else colors.card)
            .border(1.dp, if (held) colors.accent else colors.line, KeyShape)
            .combinedClickable(role = Role.Button, onDoubleClick = onDoubleClick, onClick = onClick)
            .semantics {
                contentDescription = description
                if (state != null) stateDescription = state
            },
        contentAlignment = Alignment.Center,
    ) { content(if (held) colors.onAccent else colors.ink) }
}
