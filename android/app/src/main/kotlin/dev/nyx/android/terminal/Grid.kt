package dev.nyx.android.terminal

import dev.nyx.android.settings.TerminalLineHeight
import dev.nyx.android.settings.TerminalText
import kotlin.math.floor
import kotlin.math.roundToInt

/** The sizes two fingers can give the text: those of the settings. */
object TextSizes {
    /** To half steps, within what can be read. */
    fun snap(size: Float, smallest: Float = TerminalText.Smallest): Float =
        ((size * 2).roundToInt() / 2f).coerceIn(smallest, TerminalText.Largest)

    fun pinched(start: Float, zoom: Float, smallest: Float = TerminalText.Smallest): Float = snap(start * zoom, smallest)

    /** 12.5 has lines of 19 and 13.5 has lines of 21. */
    fun lineHeight(size: Float): Int = (size * TerminalLineHeight).roundToInt()
}

/** The cells of the terminal on the view, in pixels. */
data class Grid(val cellWidth: Float, val cellHeight: Float, val sidePadding: Float, val topPadding: Float) {
    /** How many columns and rows a view has room for. */
    fun fit(width: Int, height: Int): Fit = Fit(
        cols = floor((width - 2 * sidePadding) / cellWidth + 0.001f).toInt().coerceAtLeast(2),
        rows = floor((height - topPadding) / cellHeight + 0.001f).toInt().coerceAtLeast(1),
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
    /** How far the lines are moved to the left, when they are longer than the view is wide. */
    val pan: Float = 0f,
    /** Every row of the screen is used, so what is above it belongs to the same output. */
    val full: Boolean = false,
) {
    /**
     * Where the screen begins while nothing is scrolled. A full screen that is lower than the view stands at the
     * bottom, with the history above it. One that was cleared stays at the top.
     */
    private val rest: Float
        get() {
            val above = if (full) historySize * grid.cellHeight else 0f
            return minOf(grid.topPadding + above, height - used * grid.cellHeight)
        }

    /** The left edge of a column. */
    fun x(col: Int): Float = grid.x(col) - pan

    /** The top edge of a line. */
    fun y(line: Long): Float = rest + (line - top) * grid.cellHeight + scroll

    fun lineAt(y: Float): Long = top + floor((y - rest - scroll) / grid.cellHeight).toLong()

    val maxScroll: Float
        get() = (historySize * grid.cellHeight + grid.topPadding - rest).coerceAtLeast(0f)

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
