package dev.nyx.android.home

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
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane

private val Gap = 2.dp
private val CellShape = RoundedCornerShape(5.dp)

/** How a tab is split, with the state of each pane in its place. The rows of the card list the same panes. */
@Composable
fun LayoutMiniature(layout: Layout, panes: List<Pane>, modifier: Modifier = Modifier) {
    val states = panes.associate { it.id to it.state }
    Box(modifier.size(62.dp, 46.dp).clearAndSetSemantics {}) { Part(layout, states) }
}

@Composable
private fun Part(layout: Layout, states: Map<Long, Pane.State>) {
    when (layout) {
        is Layout.Leaf -> Cell(states[layout.pane])
        is Layout.Split -> {
            // Even an extreme split stays visible.
            val share = layout.ratio.coerceIn(0.15f, 0.85f)
            if (layout.vertical) {
                Row(Modifier.fillMaxSize(), Arrangement.spacedBy(Gap)) {
                    Box(Modifier.weight(share).fillMaxHeight()) { Part(layout.first, states) }
                    Box(Modifier.weight(1 - share).fillMaxHeight()) { Part(layout.second, states) }
                }
            } else {
                Column(Modifier.fillMaxSize(), Arrangement.spacedBy(Gap)) {
                    Box(Modifier.weight(share).fillMaxWidth()) { Part(layout.first, states) }
                    Box(Modifier.weight(1 - share).fillMaxWidth()) { Part(layout.second, states) }
                }
            }
        }
    }
}

@Composable
private fun Cell(state: Pane.State?) {
    val colors = Nyx.colors
    BoxWithConstraints(
        Modifier.fillMaxSize().background(colors.sunken, CellShape).border(1.dp, colors.line, CellShape),
        contentAlignment = Alignment.Center,
    ) {
        if (state != null && maxWidth >= 13.dp && maxHeight >= 13.dp) StateIcon(state, 11.dp)
    }
}
