package dev.nyx.android.changes

import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.Spring
import androidx.compose.animation.core.animate
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.core.spring
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.awaitTouchSlopOrCancellation
import androidx.compose.foundation.gestures.horizontalDrag
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.systemGestures
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChange
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInWindow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import kotlin.math.abs
import kotlin.math.roundToInt

/** So far a row has to be drawn before letting go does something. */
private val Enough = 96.dp

/** What drawing a row aside does. It is told by [label] and [glyph]; [grave] is for what takes something away. */
class SwipeAction(val label: String, val glyph: Glyph, val grave: Boolean = false, val onAction: () -> Unit)

/**
 * A row that is drawn aside: to the right for [right], to the left for [left]. A side without an action does not give
 * way. What it does is seen under the row, and becomes strong as soon as letting go does it; before that the row only
 * goes back. A button or a menu has to do the same, as nobody sees that it can be drawn.
 */
@Composable
fun SwipeRow(right: SwipeAction?, left: SwipeAction?, enabled: Boolean, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    var shift by remember { mutableFloatStateOf(0f) }
    var held by remember { mutableStateOf(false) }
    var let by remember { mutableIntStateOf(0) }
    var place by remember { mutableFloatStateOf(0f) }
    val haptics = LocalHapticFeedback.current
    val enough = with(LocalDensity.current) { Enough.toPx() }
    val toRight by rememberUpdatedState(right)
    val toLeft by rememberUpdatedState(left)
    val edges by rememberUpdatedState(rememberEdges())

    fun move(by: Float) {
        val before = shift
        // Beyond the point where it counts the row follows only slowly.
        val now = before + if (abs(before) > enough) by / 3 else by
        shift = now.coerceIn(if (toLeft == null) 0f else -Float.MAX_VALUE, if (toRight == null) 0f else Float.MAX_VALUE)
        if (abs(before) >= enough != abs(shift) >= enough) haptics.performHapticFeedback(HapticFeedbackType.GestureThresholdActivate)
    }
    // The way back belongs to the row, not to the gesture: whatever ends that, the row returns to its place.
    LaunchedEffect(let, enabled) {
        if (!enabled) held = false
        if (!held) animate(shift, 0f, animationSpec = spring(Spring.DampingRatioLowBouncy, Spring.StiffnessMediumLow)) { value, _ ->
            // It springs, but not to the side that has nothing.
            if (!held) shift = value.coerceIn(if (shift < 0f) -Float.MAX_VALUE else 0f, if (shift > 0f) Float.MAX_VALUE else 0f)
        }
    }
    Box(
        modifier
            .clipToBounds()
            .onGloballyPositioned { place = it.positionInWindow().x }
            .then(
                if (!enabled) Modifier else Modifier.pointerInput(Unit) {
                    awaitEachGesture {
                        val down = awaitFirstDown(requireUnconsumed = false)
                        // From the edge of the screen it is the way back out of the page.
                        if (edges.holds(place + down.position.x)) return@awaitEachGesture
                        val start = awaitTouchSlopOrCancellation(down.id) { change, over ->
                            // The list goes up and down, so only what clearly goes aside is for the row.
                            val wanted = if (over.x > 0) toRight else toLeft
                            if (wanted != null && abs(over.x) > abs(over.y) * CLEARLY) {
                                change.consume()
                                held = true
                                move(over.x)
                            }
                        } ?: return@awaitEachGesture
                        try {
                            val whole = horizontalDrag(start.id) {
                                move(it.positionChange().x)
                                it.consume()
                            }
                            if (whole && abs(shift) >= enough) (if (shift > 0) toRight else toLeft)?.onAction?.invoke()
                        } finally {
                            held = false
                            let++
                        }
                    }
                },
            ),
    ) {
        val aside = shift != 0f
        if (aside) (if (shift > 0) right else left)?.let { Beneath(it, fromStart = shift > 0, counts = abs(shift) >= enough) }
        Box(
            Modifier
                .offset { IntOffset(shift.roundToInt(), 0) }
                .then(if (aside) Modifier.background(Nyx.colors.card) else Modifier),
        ) { content() }
    }
}

private const val CLEARLY = 1.5f

/** What letting go would do, over all of the row, and strong once it [counts]. */
@Composable
private fun BoxScope.Beneath(action: SwipeAction, fromStart: Boolean, counts: Boolean) {
    val colors = Nyx.colors
    val (soft, onSoft) = if (action.grave) colors.badSoft to colors.bad else colors.tint to colors.onTint
    val (strong, onStrong) = if (action.grave) colors.bad to colors.card else colors.accent to colors.onAccent
    val ground: Color by animateColorAsState(if (counts) strong else soft, label = "ground")
    val color: Color by animateColorAsState(if (counts) onStrong else onSoft, label = "words")
    val size by animateFloatAsState(if (counts) 1.12f else 1f, spring(Spring.DampingRatioMediumBouncy), label = "size")
    Box(
        Modifier.matchParentSize().background(ground).padding(horizontal = 18.dp).clearAndSetSemantics {},
        contentAlignment = if (fromStart) Alignment.CenterStart else Alignment.CenterEnd,
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            // The sign is at the edge, where the row gives way first.
            val sign = @Composable { GlyphIcon(action.glyph, 20.dp, color, Modifier.graphicsLayer { scaleX = size; scaleY = size }) }
            if (fromStart) sign()
            Text(action.label, style = NyxType.label, color = color, maxLines = 1, softWrap = false)
            if (!fromStart) sign()
        }
    }
}

/** Where the system takes a finger for its own gestures, in pixels of a window [width] wide. */
internal class Edges(private val left: Int, private val right: Int, private val width: Int) {
    fun holds(x: Float): Boolean = x < left || x > width - right
}

@Composable
private fun rememberEdges(): Edges {
    val density = LocalDensity.current
    val direction = LocalLayoutDirection.current
    val insets = WindowInsets.systemGestures
    return Edges(insets.getLeft(density, direction), insets.getRight(density, direction), LocalWindowInfo.current.containerSize.width)
}
