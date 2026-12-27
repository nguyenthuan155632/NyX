package dev.nyx.android.terminal

import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroidSize
import androidx.compose.foundation.gestures.detectDragGesturesAfterLongPress
import androidx.compose.foundation.gestures.detectHorizontalDragGestures
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.PointerInputScope
import androidx.compose.ui.input.pointer.util.VelocityTracker
import androidx.compose.ui.unit.dp
import kotlin.math.abs
import kotlin.math.sign

/** How far two fingers have to move apart or together, as a share of their distance, before it is a pinch. */
private const val PINCH_SLOP = 0.06f

/**
 * Two fingers change the text size, and tap twice for [onDoubleTap]. It goes first, so that no other gesture takes
 * one of them.
 */
suspend fun PointerInputScope.detectPinch(
    size: () -> Float,
    smallest: () -> Float,
    onPinch: (Float) -> Unit,
    onEnd: () -> Unit,
    onDoubleTap: () -> Unit,
) {
    val taps = TwoFingerTaps()
    awaitEachGesture {
        awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
        var from = 0f
        var spread = 0f
        var since = 0L
        var until = 0L
        var two = false
        var pinches = false
        do {
            val event = awaitPointerEvent(PointerEventPass.Initial)
            val fingers = event.changes.count { it.pressed }
            until = event.changes.maxOf { it.uptimeMillis }
            if (fingers >= 2) {
                if (!two) since = until
                two = true
                // Zero until both fingers have been down for an event: a tap may end before that.
                val now = event.calculateCentroidSize(useCurrent = true)
                if (spread == 0f) {
                    spread = now
                    from = size()
                }
                if (spread > 0f && abs(now / spread - 1) > PINCH_SLOP) pinches = true
                if (pinches) onPinch(TextSizes.pinched(from, now / spread, smallest()))
            }
            // The finger that stays longer than the other must not scroll.
            if (two) event.changes.forEach { it.consume() }
        } while (event.changes.any { it.pressed })
        if (pinches) onEnd()
        if (two && taps.ended(since, until, still = !pinches)) onDoubleTap()
    }
}

/** A long press selects a word, and dragging on from there selects more of them. */
suspend fun PointerInputScope.detectSelection(state: TerminalState, onStart: () -> Unit) {
    var anchor: Selection? = null
    detectDragGesturesAfterLongPress(
        onDragStart = { position ->
            anchor = state.wordAt(position)
            state.selection = anchor
            if (anchor != null) onStart()
        },
        onDrag = { change, _ ->
            val start = anchor
            val here = state.wordAt(change.position)
            if (start != null && here != null) state.selection = wordsBetween(start, here)
        },
    )
}

/**
 * A swipe to the side goes to the next pane, or back to the one before. Where [onPan] can move long lines, which it
 * says with how far it did, the finger does that instead.
 */
suspend fun PointerInputScope.detectPaneSwipe(onPan: (Float) -> Float, onSwipe: (Int) -> Unit) {
    var moved = 0f
    var panned = false
    var speed = VelocityTracker()
    detectHorizontalDragGestures(
        onDragStart = {
            moved = 0f
            panned = false
            speed = VelocityTracker()
        },
        onDragEnd = {
            val step = swipeTo(moved, speed.calculateVelocity().x, 72.dp.toPx(), 600.dp.toPx())
            if (step != null && !panned) onSwipe(step)
        },
    ) { change, amount ->
        moved += amount
        if (onPan(amount) != 0f) panned = true
        speed.addPosition(change.uptimeMillis, change.position)
    }
}

/** Where a sideways swipe leads: 1 to the next pane, -1 to the one before, null when it was too small. */
fun swipeTo(moved: Float, speed: Float, far: Float, fast: Float): Int? {
    val flung = abs(speed) >= fast && speed.sign == moved.sign && abs(moved) >= far / 4
    return if (abs(moved) >= far || flung) -moved.sign.toInt() else null
}
