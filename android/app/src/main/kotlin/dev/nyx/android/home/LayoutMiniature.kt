package dev.nyx.android.home

import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import dev.nyx.android.design.SplitPicture
import dev.nyx.android.design.SplitSize
import dev.nyx.android.link.Layout
import dev.nyx.android.link.Pane

/** How a tab is split, with the state of each pane in its place. The rows of the card list the same panes. */
@Composable
fun LayoutMiniature(
    layout: Layout,
    panes: List<Pane>,
    modifier: Modifier = Modifier,
    size: SplitSize = SplitSize.Card,
    selected: Long? = null,
) {
    val statuses = panes.associate { it.id to it.state.status }
    SplitPicture(layout, statuses::get, modifier, size, selected)
}
