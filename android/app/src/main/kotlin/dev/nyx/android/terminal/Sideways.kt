package dev.nyx.android.terminal

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.State
import androidx.compose.runtime.remember
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.unit.dp
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest

// What shows that the lines are longer than the view is wide.

private val FadeWidth = 28.dp

/** The text fades out where it goes on. [before] and [after] are what is out of view at each side, in pixels. */
internal fun DrawScope.drawEdges(before: Float, after: Float, ground: Color) {
    val width = FadeWidth.toPx()
    val clear = ground.copy(alpha = 0f)
    if (before > 0f) {
        drawRect(Brush.horizontalGradient(listOf(ground, clear), 0f, width), size = Size(width, size.height), alpha = (before / width).coerceAtMost(1f))
    }
    if (after > 0f) {
        val from = size.width - width
        drawRect(
            Brush.horizontalGradient(listOf(clear, ground), from, size.width),
            Offset(from, 0f),
            Size(width, size.height),
            alpha = (after / width).coerceAtMost(1f),
        )
    }
}

/** A thin bar at the bottom that says which part of the lines is in view. */
internal fun DrawScope.drawSidewaysBar(before: Float, after: Float, color: Color, alpha: Float) {
    if (alpha <= 0f || before + after <= 0f) return
    val side = 8.dp.toPx()
    val height = 3.dp.toPx()
    val room = size.width - 2 * side
    val whole = before + size.width + after
    drawRoundRect(
        color,
        Offset(side + room * before / whole, size.height - height - 3.dp.toPx()),
        Size(room * size.width / whole, height),
        CornerRadius(height / 2),
        alpha = alpha,
    )
}

/** How strong that bar is: it comes with each move to the side and goes a little later. */
@Composable
internal fun sidewaysBar(state: TerminalState): State<Float> {
    val alpha = remember { Animatable(0f) }
    LaunchedEffect(state) {
        var last: Float? = null
        snapshotFlow { state.viewport?.pan }.collectLatest { pan ->
            val moved = last != null && pan != null && pan != last
            last = pan
            if (!moved) return@collectLatest
            alpha.snapTo(1f)
            delay(STAYS_MS)
            alpha.animateTo(0f, tween(GOES_MS))
        }
    }
    return alpha.asState()
}

private const val STAYS_MS = 900L
private const val GOES_MS = 300
