package dev.nyx.android.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.home.StateIcon
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane

/** Fills its place the way the tab is split on the Mac, with [content] for each pane. */
@Composable
fun PaneSplit(layout: Layout, gap: Dp, content: @Composable (pane: Long) -> Unit) {
    when (layout) {
        is Layout.Leaf -> content(layout.pane)
        is Layout.Split -> {
            // Even an extreme split stays visible.
            val share = layout.ratio.coerceIn(0.2f, 0.8f)
            if (layout.vertical) {
                Row(Modifier.fillMaxSize(), Arrangement.spacedBy(gap)) {
                    Box(Modifier.weight(share).fillMaxHeight()) { PaneSplit(layout.first, gap, content) }
                    Box(Modifier.weight(1 - share).fillMaxHeight()) { PaneSplit(layout.second, gap, content) }
                }
            } else {
                Column(Modifier.fillMaxSize(), Arrangement.spacedBy(gap)) {
                    Box(Modifier.weight(share).fillMaxWidth()) { PaneSplit(layout.first, gap, content) }
                    Box(Modifier.weight(1 - share).fillMaxWidth()) { PaneSplit(layout.second, gap, content) }
                }
            }
        }
    }
}

/** The most panes that stand above each other, for the height the split needs. */
fun Layout.stacked(): Int = when (this) {
    is Layout.Leaf -> 1
    is Layout.Split -> if (vertical) maxOf(first.stacked(), second.stacked()) else first.stacked() + second.stacked()
}

/** The split as a small picture, with the pane on the screen marked. The names stand beside it. */
@Composable
fun PaneMap(
    layout: Layout,
    panes: List<Pane>,
    current: Long,
    gap: Dp,
    corner: Dp,
    icon: Dp,
    modifier: Modifier = Modifier,
) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(corner)
    Box(modifier.clearAndSetSemantics {}) {
        PaneSplit(layout, gap) { id ->
            val here = id == current
            Box(
                Modifier
                    .fillMaxSize()
                    .background(if (here) colors.tint else colors.sunken, shape)
                    .border(if (here) 1.5.dp else 1.dp, if (here) colors.accent else colors.line, shape),
                contentAlignment = Alignment.Center,
            ) {
                panes.find { it.id == id }?.let { StateIcon(it.state, icon) }
            }
        }
    }
}
