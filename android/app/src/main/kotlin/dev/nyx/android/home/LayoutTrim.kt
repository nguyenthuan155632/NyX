package dev.nyx.android.home

import androidx.compose.ui.Modifier
import androidx.compose.ui.layout.layout
import androidx.compose.ui.unit.Dp

/**
 * Lets the content reach over its place by [top] and [bottom], like a negative margin. It gives a small control
 * a large area to tap on without moving what is around it.
 */
fun Modifier.layoutTrim(top: Dp, bottom: Dp = top): Modifier = layout { measurable, constraints ->
    val placeable = measurable.measure(constraints)
    val height = (placeable.height - top.roundToPx() - bottom.roundToPx()).coerceAtLeast(0)
    layout(placeable.width, height) { placeable.placeRelative(0, -top.roundToPx()) }
}
