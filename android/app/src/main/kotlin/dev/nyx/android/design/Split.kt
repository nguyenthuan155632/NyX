package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.link.Layout

/** The panes of a tab in their places, [gap] apart, as they are split on the Mac. It fills what it is given. */
@Composable
fun SplitPanes(layout: Layout, gap: Dp, modifier: Modifier = Modifier, pane: @Composable (id: Long) -> Unit) {
    when (layout) {
        is Layout.Leaf -> Box(modifier.fillMaxSize()) { pane(layout.pane) }
        is Layout.Split -> {
            // Even an extreme split stays visible.
            val share = layout.ratio.coerceIn(0.15f, 0.85f)
            if (layout.vertical) {
                Row(modifier.fillMaxSize(), Arrangement.spacedBy(gap)) {
                    SplitPanes(layout.first, gap, Modifier.weight(share).fillMaxHeight(), pane)
                    SplitPanes(layout.second, gap, Modifier.weight(1 - share).fillMaxHeight(), pane)
                }
            } else {
                Column(modifier.fillMaxSize(), Arrangement.spacedBy(gap)) {
                    SplitPanes(layout.first, gap, Modifier.weight(share).fillMaxWidth(), pane)
                    SplitPanes(layout.second, gap, Modifier.weight(1 - share).fillMaxWidth(), pane)
                }
            }
        }
    }
}

enum class SplitSize(
    internal val width: Dp,
    internal val height: Dp,
    internal val gap: Dp,
    internal val corner: Dp,
    internal val icon: Dp,
) {
    /** At the start of the strip of panes under a terminal. */
    Strip(46.dp, 32.dp, 2.dp, 5.dp, 11.dp),

    /** On the card of a tab. */
    Card(62.dp, 46.dp, 2.dp, 5.dp, 11.dp),

    /** To choose a pane by its place. */
    Large(110.dp, 64.dp, 5.dp, 10.dp, 20.dp),
}

/** A small picture of how a tab is split, with the state of each pane in its place. Decoration. */
@Composable
fun SplitPicture(
    layout: Layout,
    status: (pane: Long) -> Status?,
    modifier: Modifier = Modifier,
    size: SplitSize = SplitSize.Card,
    selected: Long? = null,
) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(size.corner)
    SplitPanes(layout, size.gap, modifier.size(size.width, size.height).clearAndSetSemantics {}) { id ->
        val chosen = id == selected
        BoxWithConstraints(
            Modifier
                .fillMaxSize()
                .background(if (chosen) colors.tint else colors.sunken, shape)
                .border(if (chosen) 1.5.dp else 1.dp, if (chosen) colors.accent else colors.line, shape),
            contentAlignment = Alignment.Center,
        ) {
            val shown = status(id)
            if (shown != null && maxWidth >= size.icon + 2.dp && maxHeight >= size.icon + 2.dp) {
                StatusIcon(shown, size.icon)
            }
        }
    }
}
