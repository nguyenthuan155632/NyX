package dev.nyx.android.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.relocation.BringIntoViewRequester
import androidx.compose.foundation.relocation.bringIntoViewRequester
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Divider
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.SplitSize
import dev.nyx.android.design.described
import dev.nyx.android.home.LayoutMiniature
import dev.nyx.android.home.StateIcon
import dev.nyx.android.link.Pane

/** The panes of the tab above the keys: the split as a picture, a chip for each pane, and what stands at the [end]. */
@Composable
fun PaneStrip(place: TerminalPlace, onPane: (Long) -> Unit, onAll: () -> Unit, end: @Composable () -> Unit = {}) {
    val layout = place.tab?.layout ?: return
    Column(Modifier.fillMaxWidth().background(Nyx.colors.background)) {
        Divider()
        Row(
            Modifier.padding(horizontal = 10.dp, vertical = 4.dp).height(48.dp),
            horizontalArrangement = Arrangement.spacedBy(6.dp),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            Box(
                Modifier
                    .fillMaxHeight()
                    .clip(RoundedCornerShape(5.dp))
                    .clickable(role = Role.Button, onClick = onAll)
                    .described(stringResource(R.string.terminal_all_panes)),
                contentAlignment = Alignment.Center,
            ) {
                LayoutMiniature(layout, place.panes, size = SplitSize.Strip, selected = place.pane)
            }
            BoxWithConstraints(Modifier.weight(1f)) {
                Chips(maxWidth) {
                    for (pane in place.panes) Chip(pane, pane.id == place.pane) { onPane(pane.id) }
                }
            }
            end()
        }
    }
}

/** Side by side over the whole width, each a little wider than its name. Too many of them scroll. */
@Composable
private fun Chips(width: Dp, content: @Composable () -> Unit) {
    Layout(content, Modifier.horizontalScroll(rememberScrollState()).selectableGroup()) { chips, constraints ->
        val gap = 6.dp.roundToPx()
        val height = 40.dp.roundToPx()
        val natural = chips.map { it.maxIntrinsicWidth(height) }
        val spare = width.roundToPx() - natural.sum() - gap * (chips.size - 1)
        val extra = if (chips.isEmpty()) 0 else (spare / chips.size).coerceAtLeast(0)
        val placed = chips.mapIndexed { index, chip ->
            chip.measure(constraints.copy(natural[index] + extra, natural[index] + extra, height, height))
        }
        layout(placed.sumOf { it.width } + gap * (placed.size - 1).coerceAtLeast(0), height) {
            var x = 0
            for (chip in placed) {
                chip.placeRelative(x, 0)
                x += chip.width + gap
            }
        }
    }
}

@Composable
private fun Chip(pane: Pane, here: Boolean, onClick: () -> Unit) {
    val colors = Nyx.colors
    val view = remember { BringIntoViewRequester() }
    LaunchedEffect(here) { if (here) view.bringIntoView() }
    Row(
        Modifier
            .bringIntoViewRequester(view)
            .clip(RoundedCornerShape(12.dp))
            .background(if (here) colors.tint else colors.background)
            .selectable(here, role = Role.Tab, onClick = onClick)
            .padding(horizontal = 8.dp),
        horizontalArrangement = Arrangement.spacedBy(6.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        StateIcon(pane.state, 14.dp)
        Text(
            pane.name,
            style = if (here) NyxType.smallStrong else NyxType.smallMedium,
            color = if (here) colors.onTint else colors.muted,
            maxLines = 1,
            softWrap = false,
        )
    }
}

/** The same panes in the column at the side of a wide screen. */
@Composable
fun SidePane(pane: Pane, here: Boolean, onClick: () -> Unit) {
    val colors = Nyx.colors
    Row(
        Modifier
            .padding(horizontal = 8.dp)
            .fillMaxWidth()
            .height(46.dp)
            .clip(RoundedCornerShape(14.dp))
            .background(if (here) colors.tint else colors.background)
            .selectable(here, role = Role.Tab, onClick = onClick)
            .padding(horizontal = 12.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        StateIcon(pane.state, 16.dp)
        Text(
            pane.name,
            style = if (here) NyxType.label else TerminalType.chip,
            color = if (here) colors.onTint else colors.muted,
            maxLines = 1,
            overflow = TextOverflow.Ellipsis,
        )
    }
}
