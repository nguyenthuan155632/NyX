package dev.nyx.android.home

import androidx.compose.runtime.Composable
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxColors
import dev.nyx.android.link.Pane.State

/** The state of a pane as an icon. The words beside it say the same, so it is decoration. */
@Composable
fun StateIcon(state: State, size: Dp) {
    val colors = Nyx.colors
    GlyphIcon(state.glyph(), size, state.color(colors), onTop = colors.onAccent)
}

private fun State.glyph(): Glyph = when (this) {
    State.Idle -> Glyphs.Idle
    State.Running -> Glyphs.Running
    State.Working -> Glyphs.Working
    State.Waiting -> Glyphs.Waiting
    State.Finished -> Glyphs.Finished
    State.Failed -> Glyphs.Failed
}

private fun State.color(colors: NyxColors): Color = when (this) {
    State.Idle -> colors.muted
    State.Running -> colors.running
    State.Working -> colors.busy
    State.Waiting -> colors.accent
    State.Finished -> colors.good
    State.Failed -> colors.bad
}
