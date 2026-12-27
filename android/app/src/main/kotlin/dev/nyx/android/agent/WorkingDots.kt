package dev.nyx.android.agent

import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.layout.size
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.unit.Dp
import dev.nyx.android.design.Nyx
import kotlin.math.abs

/** The three dots of a working agent. One after the other they fade and come back. */
@Composable
fun WorkingDots(size: Dp, modifier: Modifier = Modifier) {
    val color = Nyx.colors.busy
    val time by rememberInfiniteTransition(label = "dots").animateFloat(
        initialValue = 0f,
        targetValue = 1f,
        animationSpec = infiniteRepeatable(tween(durationMillis = 1_500, easing = LinearEasing)),
        label = "time",
    )
    Canvas(modifier.size(size)) {
        val unit = this.size.width / 20f
        repeat(3) { dot ->
            drawCircle(color, 2 * unit, Offset((4 + 6 * dot) * unit, 10 * unit), alpha = dotStrength(dot, time))
        }
    }
}

/** From 1 down to 0.3 and back, while [time] runs from 0 to 1. At the start all three are at full strength. */
internal fun dotStrength(dot: Int, time: Float): Float {
    val lowest = 0.3f + 0.2f * dot
    val distance = abs(time - lowest) / 0.25f
    return if (distance >= 1f) 1f else 0.3f + 0.7f * distance
}
