package dev.nyx.android.terminal

import dev.nyx.android.link.TermLine
import dev.nyx.android.link.TermRun
import java.text.BreakIterator

/**
 * Text that is drawn at one place: characters of one cell each that the font has at exactly that width, or a
 * single character ([single]) that takes [cells] cells whatever width its font gives it.
 */
class Piece(val text: String, val col: Int, val cells: Int, val run: TermRun, val single: Boolean) {
    val end: Int get() = col + cells
}

/** Places the characters of a line on the cells. */
fun TermLine.pieces(): List<Piece> {
    val pieces = mutableListOf<Piece>()
    var col = 0
    for (run in runs) {
        val simple = StringBuilder()
        fun flush() {
            if (simple.isEmpty()) return
            pieces += Piece(simple.toString(), col - simple.length, simple.length, run, single = false)
            simple.clear()
        }
        for (character in run.clusters()) {
            if (!run.wide && character.length == 1 && character[0].isSimple()) {
                simple.append(character)
                col++
            } else {
                flush()
                val cells = if (run.wide) 2 else 1
                pieces += Piece(character, col, cells, run, single = true)
                col += cells
            }
        }
        flush()
    }
    return pieces
}

/** What a reader sees as one character: letters with their marks, joined emoji. */
private fun TermRun.clusters(): List<String> {
    if (text.all { it.isSimple() }) return text.map(Char::toString)
    val breaks = BreakIterator.getCharacterInstance()
    breaks.setText(text)
    return buildList {
        var start = breaks.first()
        var end = breaks.next()
        while (end != BreakIterator.DONE) {
            add(text.substring(start, end))
            start = end
            end = breaks.next()
        }
    }
}

/** Latin, with the letters of Vietnamese. What a font lacks of them is drawn one by one, see [TermFont.hasAll]. */
private fun Char.isSimple() = this in ' '..'~' || this in '\u00A0'..'\u024F' || this in '\u1EA0'..'\u1EF9'

/** The text in the cells from [from] up to [to]. */
fun List<Piece>.text(from: Int, to: Int): String = buildString {
    for (piece in this@text) {
        if (piece.end <= from || piece.col >= to) continue
        if (piece.single) {
            append(piece.text)
        } else {
            append(piece.text, maxOf(0, from - piece.col), minOf(piece.cells, to - piece.col))
        }
    }
}

/** The number of cells up to the last one that is not blank. */
fun List<Piece>.usedCells(): Int {
    val last = lastOrNull { it.text.isNotBlank() } ?: return 0
    return if (last.single) last.end else last.col + last.text.trimEnd().length
}
