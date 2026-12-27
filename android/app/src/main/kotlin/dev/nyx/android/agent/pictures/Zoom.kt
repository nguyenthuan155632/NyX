package dev.nyx.android.agent.pictures

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size

/** How a picture is enlarged and moved, from the middle of the [view]. Pure, so that it can be tested by itself. */
data class Zoom(val scale: Float = 1f, val moved: Offset = Offset.Zero) {
    val isOn: Boolean get() = scale > 1.01f

    /** What is under [at], counted from the middle of the view, stays under the fingers. */
    fun by(factor: Float, at: Offset, pan: Offset, picture: Size, view: Size): Zoom {
        val next = (scale * factor).coerceIn(1f, MOST)
        return Zoom(next, at + pan - (at - moved) * (next / scale)).within(picture, view)
    }

    /** A double tap: closer to [at], or back to all of it. */
    fun toggled(at: Offset, picture: Size, view: Size): Zoom =
        if (isOn) Zoom() else by(DOUBLE_TAP, at, Offset.Zero, picture, view)

    /** The edges of the picture never leave a gap that the view could fill. */
    private fun within(picture: Size, view: Size): Zoom {
        val x = ((picture.width * scale - view.width) / 2).coerceAtLeast(0f)
        val y = ((picture.height * scale - view.height) / 2).coerceAtLeast(0f)
        return copy(moved = Offset(moved.x.coerceIn(-x, x), moved.y.coerceIn(-y, y)))
    }

    companion object {
        const val MOST = 6f
        const val DOUBLE_TAP = 2.5f
    }
}

/** The size of a picture of [aspect] when all of it is in [view]. */
fun fitted(aspect: Float, view: Size): Size =
    if (view.width / view.height > aspect) Size(view.height * aspect, view.height) else Size(view.width, view.width / aspect)
