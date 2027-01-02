package dev.nyx.android.design

import androidx.compose.animation.core.Animatable
import androidx.compose.animation.core.LinearEasing
import androidx.compose.animation.core.tween
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.graphics.graphicsLayer

/** It [turns] while what was asked for is on its way. */
@Composable
fun RefreshButton(turns: Boolean, description: String, onRefresh: () -> Unit, modifier: Modifier = Modifier, enabled: Boolean = true) {
    val turn = remember { Animatable(0f) }
    LaunchedEffect(turns) {
        // The turn that has begun is finished.
        if (!turns && turn.value > 0f) turn.animateTo(FULL_TURN, tween(TURN_MS / 2))
        turn.snapTo(0f)
        while (turns) {
            turn.animateTo(FULL_TURN, tween(TURN_MS, easing = LinearEasing))
            turn.snapTo(0f)
        }
    }
    val faded = Modifier.alpha(if (enabled || turns) 1f else 0.4f)
    RoundButton(Glyphs.Refresh, description, onRefresh, modifier.then(faded).graphicsLayer { rotationZ = turn.value }, enabled = enabled)
}

private const val FULL_TURN = 360f
private const val TURN_MS = 700
