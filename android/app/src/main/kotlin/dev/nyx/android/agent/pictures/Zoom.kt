package dev.nyx.android.agent.pictures

import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.geometry.center

/**
 * How a picture is enlarged and moved, from the middle of the [view]. One that is lower than the view stands in its
 * middle, or with [atTop] at its top. Pure, so that it can be tested by itself.
 */
data class Zoom(val scale: Float = 1f, val moved: Offset = Offset.Zero, val atTop: Boolean = false) {
    val isOn: Boolean get() = scale > 1.01f

    /** What is under [at], counted from the middle of the view, stays under the fingers. */
    fun by(factor: Float, at: Offset, pan: Offset, picture: Size, view: Size): Zoom {
        val next = (scale * factor).coerceIn(1f, MOST)
        return copy(scale = next, moved = at + pan - (at - moved) * (next / scale)).within(picture, view)
    }

    /** A double tap: closer to [at], or back to all of it. */
    fun toggled(at: Offset, picture: Size, view: Size): Zoom =
        if (isOn) Zoom(atTop = atTop).within(picture, view) else by(DOUBLE_TAP, at, Offset.Zero, picture, view)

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

    /**
     * The view was [from] and is [to] now. A keyboard or a notice only takes from its height, and what was brought closer
     * stays where it is. When the phone was turned that makes no sense any more.
     */
    fun resized(from: Size, to: Size): Zoom =
        if (from.width != to.width) Zoom(atTop = atTop) else copy(moved = moved + Offset(0f, (from.height - to.height) / 2))

    /** The edges of the picture never leave a gap that the view could fill. */
    fun within(picture: Size, view: Size): Zoom {
        val x = ((picture.width * scale - view.width) / 2).coerceAtLeast(0f)
        val y = (picture.height * scale - view.height) / 2
        val down = if (y >= 0) moved.y.coerceIn(-y, y) else if (atTop) y else 0f
        return copy(moved = Offset(moved.x.coerceIn(-x, x), down))
    }

    companion object {
        const val MOST = 6f
        const val DOUBLE_TAP = 2.5f
    }
}

/** The size of a picture of [aspect] when all of it is in [view]. */
fun fitted(aspect: Float, view: Size): Size =
    if (view.width / view.height > aspect) Size(view.height * aspect, view.height) else Size(view.width, view.width / aspect)
