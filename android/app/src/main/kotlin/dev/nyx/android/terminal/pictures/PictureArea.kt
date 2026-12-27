package dev.nyx.android.terminal.pictures

import dev.nyx.android.terminal.Viewport
import kotlin.math.ceil
import kotlin.math.max
import kotlin.math.min
import kotlin.math.roundToInt

/**
 * Where a picture is on the view, in pixels and on whole ones, before the text is moved to the left. It is
 * worked out anew for each frame, so one of these is used over and over.
 */
class PictureArea {
    var left = 0f
        private set
    var top = 0f
        private set
    var right = 0f
        private set
    var bottom = 0f
        private set

    /** The cells where it shows. */
    var fromX = 0f
        private set
    var fromY = 0f
        private set
    var toX = 0f
        private set
    var toY = 0f
        private set

    /** Whether some of the picture is outside those cells. */
    val isCut: Boolean get() = left < fromX || top < fromY || right > toX || bottom > toY

    /**
     * Finds the place of [one] in a [view] that is [width] pixels wide and has lines of [cols] columns. False when
     * nothing of it is in view.
     */
    fun find(one: Inlaid, view: Viewport, width: Int, cols: Int): Boolean {
        val placed = one.placed
        val shown = placed.shown
        fromY = y(view, one.first)
        toY = y(view, one.last + 1)
        fromX = x(view, max(shown.col, 0))
        toX = x(view, min(shown.col + shown.cols, cols))
        val box = placed.box
        left = x(view, box.col)
        right = x(view, box.col + box.cols)
        top = y(view, box.line)
        bottom = y(view, box.line + box.rows)
        if (!placed.fill) keepShape(placed.width.toFloat() / placed.height)
        return max(top, fromY) < min(bottom, toY) && max(left, fromX) < min(right, toX) &&
            max(top, fromY) < view.height && min(bottom, toY) > 0 &&
            max(left, fromX) - view.pan < width && min(right, toX) - view.pan > 0
    }

    /** As large as fits into the box, and in the middle of it. */
    private fun keepShape(aspect: Float) {
        val wide = right - left
        val high = bottom - top
        if (wide > high * aspect) {
            val now = (high * aspect).roundToInt().coerceAtLeast(1)
            left += ((wide - now) / 2).roundToInt()
            right = left + now
        } else {
            val now = (wide / aspect).roundToInt().coerceAtLeast(1)
            top += ((high - now) / 2).roundToInt()
            bottom = top + now
        }
    }

    fun has(x: Float, y: Float): Boolean = x >= max(left, fromX) && x < min(right, toX) && y >= max(top, fromY) && y < min(bottom, toY)

    /** How many pixels its longest side needs, to be sharp here: never more than the picture has. */
    fun side(placed: Placed): Int {
        val scale = max((right - left) / placed.width, (bottom - top) / placed.height)
        val longest = max(placed.width, placed.height)
        if (scale >= 1f) return min(longest, MOST_SIDE)
        // In steps, so that places of nearly the same size share a picture.
        return min(ceil(scale * longest / STEP).toInt() * STEP, min(longest, MOST_SIDE))
    }

    /** On the same whole pixels as the lines and what is behind their cells. */
    private fun y(view: Viewport, line: Long): Float = view.y(line).roundToInt().toFloat()
    private fun x(view: Viewport, col: Int): Float = view.grid.x(col).roundToInt().toFloat()

    private companion object {
        const val STEP = 64
        const val MOST_SIDE = 2048
    }
}
