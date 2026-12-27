package dev.nyx.android.agent.pictures

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.center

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

    /** What is left of [pan] once the edge of the picture is reached. */
    fun beyond(pan: Offset, picture: Size, view: Size): Offset = moved + pan - copy(moved = moved + pan).within(picture, view).moved

    /**
     * The place of the picture that is under [at], counted from the corner of the view: 0 to 1 from the left and
     * from the top. Null beside the picture.
     */
    fun placeOf(at: Offset, picture: Size, view: Size): Offset? {
        val inside = (at - view.center - moved) / scale
        val place = Offset(inside.x / picture.width + 0.5f, inside.y / picture.height + 0.5f)
        return place.takeIf { it.x in 0f..1f && it.y in 0f..1f }
    }

    /** Where in the view that [place] is, the other way round. */
    fun viewOf(place: Offset, picture: Size, view: Size): Offset =
        view.center + moved + Offset((place.x - 0.5f) * picture.width, (place.y - 0.5f) * picture.height) * scale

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
