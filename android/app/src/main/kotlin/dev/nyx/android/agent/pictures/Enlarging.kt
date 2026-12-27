package dev.nyx.android.agent.pictures

import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.gestures.rememberTransformableState
import androidx.compose.foundation.gestures.transformable
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.center
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.pointerInput
import kotlin.math.abs

/** Draws what fills the view as [zoom] has it. */
fun Modifier.enlarged(zoom: () -> Zoom): Modifier = graphicsLayer {
    val now = zoom()
    scaleX = now.scale
    scaleY = now.scale
    translationX = now.moved.x
    translationY = now.moved.y
}

/**
 * Two fingers or a double tap bring a picture closer, and then one finger moves it. [picture] is its size when all
 * of it is in [view]. [onBeyond] gets how far a finger wanted to move it past its edge; without it a finger at
 * that size is left to whatever is around the picture.
 */
@Composable
fun Modifier.enlarging(
    zoom: Zoom,
    picture: Size,
    view: Size,
    onZoom: (Zoom) -> Unit,
    onTap: ((Offset) -> Unit)? = null,
    onBeyond: ((Offset) -> Unit)? = null,
): Modifier {
    val now by rememberUpdatedState(zoom)
    val change by rememberUpdatedState(onZoom)
    val tap by rememberUpdatedState(onTap)
    val beyond by rememberUpdatedState(onBeyond)
    val fingers = rememberTransformableState { at, factor, pan, _ ->
        val before = now
        change(before.by(factor, (if (at == Offset.Unspecified) view.center else at) - view.center, pan, picture, view))
        // Fingers that go apart mean the picture, not what it shows.
        if (abs(factor - 1) < STEADY) beyond?.invoke(before.beyond(pan, picture, view))
    }
    return pointerInput(picture, view, onTap != null) {
        detectTapGestures(
            onDoubleTap = { change(now.toggled(it - view.center, picture, view)) },
            onTap = if (onTap == null) null else ({ tap?.invoke(it) }),
        )
    }.transformable(fingers, canPan = { now.isOn || beyond != null })
}

/** Two fingers beside each other never keep quite the same distance. */
private const val STEADY = 0.012f
