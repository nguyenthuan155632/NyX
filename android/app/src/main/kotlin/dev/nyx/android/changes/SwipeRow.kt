package dev.nyx.android.changes

import androidx.compose.animation.core.animate
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.draggable
import androidx.compose.foundation.gestures.rememberDraggableState
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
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
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import kotlin.math.abs
import kotlin.math.roundToInt

/** So far a row has to be drawn before letting go does something. */
private val Enough = 88.dp

/** A row that does [action] when it is drawn to either side. Its button does the same. */
@Composable
fun SwipeRow(action: String, enabled: Boolean, onAction: () -> Unit, content: @Composable () -> Unit) {
    val colors = Nyx.colors
    var shift by remember { mutableFloatStateOf(0f) }
    var held by remember { mutableStateOf(false) }
    var let by remember { mutableIntStateOf(0) }
    val haptics = LocalHapticFeedback.current
    val enough = with(LocalDensity.current) { Enough.toPx() }
    val act by rememberUpdatedState(onAction)
    val drag = rememberDraggableState { delta ->
        val before = shift
        // Beyond the point where it counts the row follows only slowly.
        shift = before + if (abs(before) > enough) delta / 3 else delta
        if (abs(before) < enough && abs(shift) >= enough) haptics.performHapticFeedback(HapticFeedbackType.LongPress)
    }
    // The way back belongs to the row, not to the gesture: whatever ends that, the row returns to its place.
    LaunchedEffect(let, enabled) {
        if (!enabled) held = false
        if (!held) animate(shift, 0f) { value, _ -> if (!held) shift = value }
    }
    Box(
        Modifier.clipToBounds().draggable(
            drag,
            Orientation.Horizontal,
            enabled = enabled,
            onDragStarted = { held = true },
            onDragStopped = {
                held = false
                let++
                if (abs(shift) >= enough) act()
            },
        ),
    ) {
        if (shift != 0f) {
            Box(
                Modifier.matchParentSize().background(colors.tint).padding(horizontal = 20.dp).clearAndSetSemantics {},
                contentAlignment = if (shift > 0) Alignment.CenterStart else Alignment.CenterEnd,
            ) { Text(action, style = NyxType.label, color = colors.onTint) }
        }
        Box(
            Modifier
                .offset { IntOffset(shift.roundToInt(), 0) }
                .then(if (shift != 0f) Modifier.background(colors.card) else Modifier),
        ) { content() }
    }
}
