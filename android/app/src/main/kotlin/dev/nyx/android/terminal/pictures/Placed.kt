package dev.nyx.android.terminal.pictures

import dev.nyx.android.link.TermLeftOut
import dev.nyx.android.link.TermPicture

/** Some cells, by the numbers of their lines. */
data class Cells(val line: Long, val col: Int, val rows: Int, val cols: Int)

/**
 * A picture where it is in the terminal, by the number of the line its [box] begins in. That number stays, wherever
 * the text has gone to since: what is told of the same picture with other lines is equal to this.
 */
data class Placed(
    val id: String,
    val box: Cells,
    val width: Int,
    val height: Int,
    val z: Int,
    val fill: Boolean,
    /** The only cells where it shows. */
    val clip: Cells?,
) {
    val shown: Cells get() = clip ?: box
}

/** [placed] as it shows in one line. What has a higher [order] in the same line is drawn over it. */
class Slice(val placed: Placed, val order: Int)

/** From this cell on there are [count] more pictures than the Mac told of. */
data class LeftOut(val count: Int, val line: Long, val col: Int)

fun TermLeftOut.at(first: Long) = LeftOut(count, first + row, col)

/** A picture with the lines from [first] to [last] of it that are known to show it. */
data class Inlaid(val placed: Placed, val first: Long, val last: Long)

private fun TermPicture.placed(first: Long) = Placed(
    id,
    Cells(first + row, col, rows, cols),
    width,
    height,
    z,
    fill,
    clip?.let { Cells(first + it.row, it.col, it.rows, it.cols) },
)

/** What each of the [count] lines from number [first] on shows of [pictures], which were told with them. */
fun slices(pictures: List<TermPicture>, first: Long, count: Int): Map<Long, List<Slice>> {
    if (pictures.isEmpty()) return emptyMap()
    val lines = HashMap<Long, MutableList<Slice>>()
    pictures.forEachIndexed { order, picture ->
        if (picture.width <= 0 || picture.height <= 0) return@forEachIndexed
        val placed = picture.placed(first)
        val shown = placed.shown
        for (line in maxOf(shown.line, first) until minOf(shown.line + shown.rows, first + count)) {
            lines.getOrPut(line) { mutableListOf() } += Slice(placed, order)
        }
    }
    return lines
}

/** The pictures in [lines], put together from what [at] says of each line, in the order in which they are drawn. */
fun inlaidIn(lines: LongRange, at: (Long) -> List<Slice>): List<Inlaid> {
    class Span(val first: Long, var last: Long, var order: Int)
    val spans = LinkedHashMap<Placed, Span>()
    for (line in lines) {
        for (slice in at(line)) {
            val span = spans.getOrPut(slice.placed) { Span(line, line, slice.order) }
            span.last = line
            span.order = minOf(span.order, slice.order)
        }
    }
    return spans.entries.sortedWith(compareBy({ it.key.z }, { it.value.order })).map { (placed, span) -> Inlaid(placed, span.first, span.last) }
}
