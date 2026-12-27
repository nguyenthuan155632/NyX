package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.dp

/** The keys a phone keyboard lacks, in one or two rows of [KeyCap]s over the keyboard. */
@Composable
fun KeyPad(modifier: Modifier = Modifier, content: @Composable ColumnScope.() -> Unit) {
    Column(
        modifier.fillMaxWidth().background(Nyx.colors.sunken).padding(horizontal = 10.dp, vertical = 8.dp),
        verticalArrangement = Arrangement.spacedBy(KeyGap),
        content = content,
    )
}

/** One row of a [KeyPad]. Give each key a weight. */
@Composable
fun KeyLine(modifier: Modifier = Modifier, content: @Composable RowScope.() -> Unit) =
    Row(modifier.fillMaxWidth(), Arrangement.spacedBy(KeyGap), content = content)

val KeyHeight = 46.dp

/** Between two keys, and between two rows of them. */
val KeyGap = 6.dp

/**
 * The frame of a key; [content] is what stands on it, in the colour it is given. A [held] key fills with the
 * accent. [press] is what makes it a button, so that a key can also repeat or be dragged.
 */
@Composable
fun KeyCap(
    modifier: Modifier = Modifier,
    press: Modifier = Modifier,
    held: Boolean = false,
    content: @Composable BoxScope.(Color) -> Unit,
) {
    val colors = Nyx.colors
    Box(
        modifier
            .height(KeyHeight)
            .clip(KeyShape)
            .background(if (held) colors.accent else colors.card)
            .border(1.dp, if (held) colors.accent else colors.line, KeyShape)
            .then(press),
        contentAlignment = Alignment.Center,
    ) { content(if (held) colors.onAccent else colors.ink) }
}
