package dev.nyx.android.terminal

/** A cell by the number of its line and its column. */
data class Spot(val line: Long, val col: Int) : Comparable<Spot> {
    override fun compareTo(other: Spot): Int = compareValuesBy(this, other, Spot::line, Spot::col)
}

/** From [start] up to but without [end], through the lines between them. */
data class Selection(val start: Spot, val end: Spot) {
    val lines: LongRange get() = start.line..end.line

    /** The selected columns of a line that has [cells] cells with text, or null. */
    fun columns(line: Long, cells: Int): IntRange? {
        if (line !in lines) return null
        val from = if (line == start.line) start.col else 0
        val to = if (line == end.line) minOf(end.col, maxOf(cells, from)) else maxOf(cells, from)
        // An empty line inside the selection still shows that it belongs to it.
        val shown = if (to == from && line != end.line) from + 1 else to
        return if (shown > from) from until shown else null
    }

    /** Moves one of the ends to the cell at [spot]. The two may cross, and at least one cell stays selected. */
    fun moved(handle: Handle, spot: Spot): Pair<Selection, Handle> = when (handle) {
        Handle.Start ->
            if (spot < end) Selection(spot, end) to Handle.Start else Selection(end.before(), spot.after()) to Handle.End
        Handle.End ->
            if (spot >= start) Selection(start, spot.after()) to Handle.End else Selection(spot, start.after()) to Handle.Start
    }

    enum class Handle { Start, End }
}

private fun Spot.after() = copy(col = col + 1)

private fun Spot.before() = copy(col = (col - 1).coerceAtLeast(0))

/** From the word at [anchor] to the one at [spot], in either direction. */
fun wordsBetween(anchor: Selection, spot: Selection) =
    Selection(minOf(anchor.start, spot.start), maxOf(anchor.end, spot.end))

/** The word at a place: letters and what belongs to paths and options. Elsewhere, the single cell. */
fun wordAt(spot: Spot, pieces: List<Piece>): Selection {
    fun isWord(col: Int): Boolean {
        val text = pieces.text(col, col + 1)
        return text.isNotEmpty() && text.all { it.isLetterOrDigit() || it in WORD_MARKS || it.isSurrogate() }
    }
    var from = spot.col
    var to = spot.col + 1
    if (isWord(spot.col)) {
        while (from > 0 && isWord(from - 1)) from--
        while (isWord(to)) to++
    }
    return Selection(Spot(spot.line, from), Spot(spot.line, to))
}

private const val WORD_MARKS = "_-./~@%+=#"

/** A line as the selection reads it. */
class ReadLine(val pieces: List<Piece>, val wrapped: Boolean)

/** The selected text. Lines that only wrapped are joined, and the blank ends of the others are dropped. */
fun Selection.text(line: (Long) -> ReadLine?): String = buildString {
    for (number in lines) {
        val read = line(number)
        val pieces = read?.pieces.orEmpty()
        val from = if (number == start.line) start.col else 0
        val to = if (number == end.line) end.col else Int.MAX_VALUE
        val text = pieces.text(from, to)
        val joined = read?.wrapped == true
        append(if (joined) text else text.trimEnd())
        if (number != end.line && !joined) append('\n')
    }
}
