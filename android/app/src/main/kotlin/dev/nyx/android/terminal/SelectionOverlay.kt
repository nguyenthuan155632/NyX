package dev.nyx.android.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.gestures.detectDragGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.layout.layout
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.round
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.terminal.Selection.Handle

class SelectionActions(
    val copy: () -> Unit,
    /** Null when there is no agent to send to. */
    val sendToAgent: (() -> Unit)?,
    val selectAll: () -> Unit,
)

/** The two handles of the selection and what can be done with it. Lies exactly over the surface. */
@Composable
fun SelectionOverlay(state: TerminalState, palette: TermPalette, actions: SelectionActions) {
    if (state.selection == null) return
    var dragging by remember { mutableStateOf(false) }
    Box(Modifier.fillMaxSize()) {
        for (handle in Handle.entries) HandleKnob(state, palette, handle) { dragging = it }
        if (!dragging) SelectionBubble(state, actions)
    }
}

/** Where the knob touches the text: below the first cell, or below the edge after the last. */
private fun TerminalState.tip(handle: Handle): Offset? {
    val view = viewport ?: return null
    val spot = selection?.let { if (handle == Handle.Start) it.start else it.end } ?: return null
    if (spot.line !in view.visible) return null
    return Offset(view.grid.x(spot.col), view.y(spot.line) + view.grid.cellHeight)
}

private val Knob = 22.dp

/** The knob is small, but it can be grabbed a good way around it. */
private val Reach = 12.dp

@Composable
private fun HandleKnob(state: TerminalState, palette: TermPalette, handle: Handle, onDrag: (Boolean) -> Unit) {
    if (state.tip(handle) == null) return
    val round = Knob / 2
    val shape = if (handle == Handle.Start) {
        RoundedCornerShape(topStart = round, topEnd = 0.dp, bottomEnd = round, bottomStart = round)
    } else {
        RoundedCornerShape(topStart = 0.dp, topEnd = round, bottomEnd = round, bottomStart = round)
    }
    fun Density.corner(tip: Offset): Offset {
        val left = if (handle == Handle.Start) tip.x - Knob.toPx() else tip.x
        return Offset(left - Reach.toPx(), tip.y - Reach.toPx())
    }
    Box(
        Modifier
            .offset { state.tip(handle)?.let { corner(it).round() } ?: IntOffset.Zero }
            .pointerInput(state, handle) {
                // The two may change places while one is dragged past the other.
                var moving = handle
                var grab = Offset.Zero
                fun finger(position: Offset) = state.tip(handle)?.let { corner(it) + position }
                detectDragGestures(
                    onDragStart = { position ->
                        moving = handle
                        grab = finger(position)?.minus(state.tip(handle) ?: Offset.Zero) ?: Offset.Zero
                        onDrag(true)
                    },
                    onDragEnd = { onDrag(false) },
                    onDragCancel = { onDrag(false) },
                ) { change, _ ->
                    change.consume()
                    val grid = state.grid ?: return@detectDragGestures
                    val tip = finger(change.position)?.minus(grab) ?: return@detectDragGestures
                    // From the corner of the cell into the cell that is meant.
                    val inside = Offset(if (moving == Handle.Start) grid.cellWidth / 2 else -grid.cellWidth / 2, -grid.cellHeight / 2)
                    val spot = state.spotAt(tip + inside) ?: return@detectDragGestures
                    val (selection, now) = state.selection?.moved(moving, spot) ?: return@detectDragGestures
                    // The knob under the finger keeps its end, so the crossing only moves the other one.
                    if (now == moving) state.selection = selection
                }
            }
            .semantics { contentDescription = if (handle == Handle.Start) "Start of the selection" else "End of the selection" }
            .padding(Reach)
            .size(Knob)
            .background(palette.cursor, shape),
    )
}

@Composable
private fun SelectionBubble(state: TerminalState, actions: SelectionActions) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(25.dp)
    Row(
        Modifier
            .layout { measurable, constraints ->
                val bubble = measurable.measure(constraints.copy(minWidth = 0, minHeight = 0))
                val place = state.bubblePlace(bubble.width, bubble.height, this)
                layout(constraints.maxWidth, constraints.maxHeight) { bubble.place(place) }
            }
            .clip(shape)
            .background(colors.card)
            .border(1.dp, colors.line, shape)
            .padding(horizontal = 7.dp, vertical = 1.dp),
    ) {
        BubbleButton("Copy", actions.copy, TerminalGlyphs.Copy)
        actions.sendToAgent?.let { BubbleButton("Send to agent", it) }
        BubbleButton("Select all", actions.selectAll)
    }
}

/** Above the selection, or below it where there is no room, or in the middle of a selection that fills the view. */
private fun TerminalState.bubblePlace(width: Int, height: Int, density: Density): IntOffset = with(density) {
    val view = viewport ?: return IntOffset.Zero
    val selected = selection ?: return IntOffset.Zero
    val gap = 13.dp.toPx()
    val left = view.grid.x(if (selected.start.line == selected.end.line) selected.start.col else 0)
    val right = view.grid.x(if (selected.start.line == selected.end.line) selected.end.col else screen?.cols ?: 0)
    val margin = minOf(24.dp.toPx(), (size.width - width) / 2f).coerceAtLeast(0f)
    val x = ((left + right - width) / 2).coerceIn(margin, maxOf(margin, size.width - width - margin))

    val above = view.y(selected.start.line) - gap - height
    val below = view.y(selected.end.line) + view.grid.cellHeight + Knob.toPx() + gap
    val y = when {
        above >= 0 && above <= size.height - height -> above
        below >= 0 && below <= size.height - height -> below
        else -> (size.height - height) / 2f
    }
    Offset(x, y).round()
}

@Composable
private fun BubbleButton(text: String, onClick: () -> Unit, glyph: Glyph? = null) {
    Row(
        Modifier
            .height(48.dp)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 14.dp),
        horizontalArrangement = Arrangement.spacedBy(7.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (glyph != null) GlyphIcon(glyph, 18.dp, Nyx.colors.ink)
        Text(text, style = TerminalType.bubble, maxLines = 1)
    }
}
