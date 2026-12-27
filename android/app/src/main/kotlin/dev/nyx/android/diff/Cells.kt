package dev.nyx.android.diff

import dev.nyx.android.R
import dev.nyx.android.words.Words

// Lines of code as cells of a monospace font. Everything here is pure, so a row knows its height before it is drawn.

private const val TAB = 4

/** What is shown of one very long line, as in a minified file. */
const val MAX_LETTERS = 2_000

/** The text as it is drawn: tabs as spaces, nothing that has no picture, and an end. */
fun shownText(text: String, words: Words): String {
    val cut = text.length > MAX_LETTERS
    val end = if (cut && text[MAX_LETTERS - 1].isHighSurrogate()) MAX_LETTERS - 1 else MAX_LETTERS
    val shown = if (cut) text.substring(0, end) else text.removeSuffix("\r")
    if (!cut && shown.none { it < ' ' || it == '\u007F' }) return shown
    return buildString {
        for (letter in shown) {
            when {
                letter == '\t' -> repeat(TAB - length % TAB) { append(' ') }
                letter < ' ' || letter == '\u007F' -> append('·')
                else -> append(letter)
            }
        }
        if (cut) append(" … ").append((text.length - end).let { words.plural(R.plurals.diff_more_letters, it, it) })
    }
}

/** How many cells the letter takes: two for the wide ones of East Asia and pictures, none for marks on a letter. */
fun cellsOf(codePoint: Int): Int = when {
    codePoint < 0x300 -> 1
    Character.getType(codePoint).toByte() in Marks -> 0
    codePoint in 0x1100..0x115F || codePoint in 0x2E80..0xA4CF || codePoint in 0xAC00..0xD7A3 ||
        codePoint in 0xF900..0xFAFF || codePoint in 0xFE30..0xFE6F || codePoint in 0xFF00..0xFF60 ||
        codePoint in 0x1F300..0x1FAFF || codePoint in 0x20000..0x3FFFD -> 2
    else -> 1
}

private val Marks = setOf(Character.NON_SPACING_MARK, Character.ENCLOSING_MARK, Character.FORMAT)

fun cellsOf(text: String): Int {
    var cells = 0
    var i = 0
    while (i < text.length) {
        val letter = text.codePointAt(i)
        cells += cellsOf(letter)
        i += Character.charCount(letter)
    }
    return cells
}

/**
 * Where [text] goes on in a new row when a row has [columns] cells. It breaks after a space, and inside of a word
 * only when that is longer than a row. Spaces at the end of a row may reach over its edge.
 */
fun breaksOf(text: String, columns: Int): List<Int> {
    if (columns < 1 || text.length <= columns && cellsOf(text) <= columns) return emptyList()
    val breaks = mutableListOf<Int>()
    val firstWord = text.indexOfFirst { it != ' ' }
    var row = 0
    var cells = 0
    var afterSpace = -1
    var i = 0
    while (i < text.length) {
        val letter = text.codePointAt(i)
        val width = cellsOf(letter)
        if (letter != ' '.code && cells + width > columns && i > row) {
            val at = if (afterSpace > row && afterSpace > firstWord) afterSpace else i
            breaks += at
            cells = cellsOf(text.substring(at, i))
            row = at
        }
        cells += width
        i += Character.charCount(letter)
        if (letter == ' '.code) afterSpace = i
    }
    return breaks
}
