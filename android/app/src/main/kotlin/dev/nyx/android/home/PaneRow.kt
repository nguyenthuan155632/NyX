package dev.nyx.android.home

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
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.shortLine
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.Pane
import dev.nyx.android.words.paneStatus
import dev.nyx.android.words.rememberWords

/** What a row brings above and below its text. The card takes that of the first and the last back. */
val PaneRowEdge = 13.dp

/** One pane of a tab: its state, its name, and what it is doing. */
@Composable
fun PaneRow(pane: Pane, now: Long, onOpen: () -> Unit) {
    val colors = Nyx.colors
    val words = rememberWords()
    val waiting = pane.state == Pane.State.Waiting
    Row(
        // The rows touch, so that each has all the height there is to tap on.
        Modifier.fillMaxWidth().clickable(onClick = onOpen).heightIn(min = 48.dp).padding(vertical = PaneRowEdge),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        StateIcon(pane.state, 18.dp)
        NameAndStatus(
            name = {
                Text(pane.name, style = NyxType.paneName, maxLines = 1, overflow = TextOverflow.Ellipsis)
            },
            about = {
                pane.info?.shortLine(words)?.let { Text(it, style = NyxType.small, color = colors.muted, maxLines = 1) }
            },
            status = {
                Text(
                    paneStatus(pane, now, words),
                    style = if (waiting) NyxType.smallStrong else NyxType.small,
                    color = if (waiting) colors.accent else colors.muted,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                )
            },
        )
    }
}

/**
 * The name at the left and the status at the right. What there is to say [about] the pane stands after the name, but only
 * where all of it fits. When both do not fit on a line, a large font puts the status
 * on a line of its own; otherwise the longer one is cut, and the name keeps at least two fifths.
 */
@Composable
private fun NameAndStatus(name: @Composable () -> Unit, about: @Composable () -> Unit, status: @Composable () -> Unit) {
    Layout(contents = listOf(name, about, status), modifier = Modifier.fillMaxWidth()) { (names, abouts, statuses), constraints ->
        val gap = 10.dp.roundToPx()
        val width = constraints.maxWidth
        val nameWidth = names.first().maxIntrinsicWidth(constraints.maxHeight)
        val statusWidth = statuses.first().maxIntrinsicWidth(constraints.maxHeight)
        val loose = constraints.copy(minWidth = 0, minHeight = 0)
        val fits = nameWidth + gap + statusWidth <= width

        if (!fits && fontScale > 1.15f) {
            val top = names.first().measure(loose)
            val bottom = statuses.first().measure(loose)
            layout(width, top.height + bottom.height) {
                top.placeRelative(0, 0)
                bottom.placeRelative(0, top.height)
            }
        } else {
            val forName = if (fits) nameWidth else (width - gap - statusWidth).coerceAtLeast(width * 2 / 5)
            val left = names.first().measure(loose.copy(maxWidth = minOf(forName, nameWidth, width)))
            val right = statuses.first().measure(loose.copy(maxWidth = (width - gap - left.width).coerceAtLeast(0)))
            val more = abouts.firstOrNull()?.takeIf {
                fits && nameWidth + gap + it.maxIntrinsicWidth(constraints.maxHeight) + 2 * gap + statusWidth <= width
            }?.measure(loose)
            val height = maxOf(left.height, right.height, more?.height ?: 0)
            layout(width, height) {
                left.placeRelative(0, (height - left.height) / 2)
                more?.placeRelative(left.width + gap, (height - more.height) / 2)
                right.placeRelative(width - right.width, (height - right.height) / 2)
            }
        }
    }
}
