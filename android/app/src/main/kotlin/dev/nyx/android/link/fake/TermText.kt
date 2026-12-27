package dev.nyx.android.link.fake

import dev.nyx.android.link.TermColor
import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermRun

private val Marks = mapOf('r' to 1, 'g' to 2, 'y' to 3, 'b' to 4, 'm' to 5, 'c' to 6, 'k' to 8, 'B' to 12)

/**
 * A line of sample output. `{g:text}` is green, and so on: r g y b m c are the normal colours, k is bright black
 * and B is bright blue.
 */
fun term(source: String): TermLine {
    val runs = mutableListOf<TermRun>()
    var at = 0
    for (mark in Regex("""\{([rgybmckB]):([^}]*)\}""").findAll(source)) {
        if (mark.range.first > at) runs += TermRun(source.substring(at, mark.range.first))
        runs += TermRun(mark.groupValues[2], TermColor.Ansi(Marks.getValue(mark.groupValues[1].single())))
        at = mark.range.last + 1
    }
    if (at < source.length) runs += TermRun(source.substring(at))
    return TermLine(runs)
}

/** Breaks a line into rows of at most [cols] cells. The sample text has one cell for each character. */
fun TermLine.wrap(cols: Int): List<TermLine> {
    if (runs.sumOf { it.text.length } <= cols) return listOf(this)
    val rows = mutableListOf<TermLine>()
    var row = mutableListOf<TermRun>()
    var room = cols
    for (run in runs) {
        var text = run.text
        while (text.isNotEmpty()) {
            if (room == 0) {
                rows += TermLine(row, wrapped = true)
                row = mutableListOf()
                room = cols
            }
            val part = text.take(room)
            row += run.copy(text = part)
            room -= part.length
            text = text.drop(part.length)
        }
    }
    return rows + TermLine(row)
}
