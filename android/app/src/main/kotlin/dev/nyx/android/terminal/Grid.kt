package dev.nyx.android.terminal

import kotlin.math.floor
import kotlin.math.roundToInt

/** The sizes the text can have, in the unit the design calls pt. */
object TextSizes {
    const val DEFAULT = 12.5f
    private const val SMALLEST = 7f
    private const val LARGEST = 24f

    /** To half steps, within what can be read. */
    fun snap(size: Float): Float = ((size * 2).roundToInt() / 2f).coerceIn(SMALLEST, LARGEST)

    fun pinched(start: Float, zoom: Float): Float = snap(start * zoom)

    /** 12.5 has lines of 19 and 13.5 has lines of 21. */
    fun lineHeight(size: Float): Int = (size * 1.54f).roundToInt()

    fun label(size: Float): String = (if (size % 1f == 0f) "${size.toInt()}" else "$size") + " pt"
}

/** The cells of the terminal on the view, in pixels. */
data class Grid(val cellWidth: Float, val cellHeight: Float, val sidePadding: Float, val endPadding: Float) {
    /** How many columns and rows a view has room for. */
    fun fit(width: Int, height: Int): Fit = Fit(
        cols = floor((width - 2 * sidePadding) / cellWidth + 0.001f).toInt().coerceAtLeast(2),
        rows = floor((height - 2 * endPadding) / cellHeight + 0.001f).toInt().coerceAtLeast(1),
    )

    fun x(col: Int): Float = sidePadding + col * cellWidth
}

data class Fit(val cols: Int, val rows: Int)

/**
 * Where the lines are on a view of [height] pixels.
 *
 * [scroll] is how far the text is pulled down from its rest, where the newest output shows. [used] is the number
 * of rows of the screen that have something on them: when they do not all fit, the last ones are shown.
 */
data class Viewport(
    val grid: Grid,
    val height: Int,
    val top: Long,
    val historySize: Int,
    val used: Int,
    val scroll: Float,
) {
    private val rest: Float
        get() = minOf(grid.endPadding, height - grid.endPadding - used * grid.cellHeight)

    /** The top edge of a line. */
    fun y(line: Long): Float = rest + (line - top) * grid.cellHeight + scroll

    fun lineAt(y: Float): Long = top + floor((y - rest - scroll) / grid.cellHeight).toLong()

    val maxScroll: Float
        get() = (historySize * grid.cellHeight + grid.endPadding - rest).coerceAtLeast(0f)

    val oldest: Long get() = top - historySize

    /** The lines that show, also in part. */
    val visible: LongRange
        get() = maxOf(oldest, lineAt(0f))..minOf(top + used - 1, lineAt(height - 1f))
}

/**
 * The scroll after the screen went from line [oldTop] to [newTop]. At the bottom the view follows the output;
 * further up, or with something selected ([hold]), the text being read stays where it is.
 */
fun follow(scroll: Float, oldTop: Long, newTop: Long, cellHeight: Float, hold: Boolean): Float =
    if (scroll <= 0f && !hold) 0f else (scroll + (newTop - oldTop) * cellHeight).coerceAtLeast(0f)
