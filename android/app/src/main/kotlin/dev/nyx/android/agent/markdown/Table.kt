package dev.nyx.android.agent.markdown

import dev.nyx.android.agent.markdown.Block.Cell
import dev.nyx.android.agent.markdown.Block.Side

private val Dashes = Regex(""":?-+:?""")

/** Reads the table that begins with the first of [lines], and how many of them it takes. Null when there is none. */
internal fun readTable(lines: List<String>): Pair<Block.Table, Int>? {
    if (lines.size < 2 || '|' !in lines[0] || '|' !in lines[1]) return null
    val sides = cellsOf(lines[1]).map { if (Dashes.matches(it)) sideOf(it) else return null }
    val header = cellsOf(lines[0])
    if (header.size != sides.size) return null

    fun row(cells: List<String>) = sides.mapIndexed { at, side -> Cell(parseInline(cells.getOrElse(at) { "" }), side) }
    val rows = lines.drop(2).takeWhile { it.isNotBlank() && '|' in it }.map { row(cellsOf(it)) }
    return Block.Table(row(header), rows) to rows.size + 2
}

private fun sideOf(dashes: String) = when {
    !dashes.endsWith(":") -> Side.Start
    dashes.startsWith(":") -> Side.Middle
    else -> Side.End
}

/** What stands between the bars. A bar inside code, or behind a backslash, is a letter. */
internal fun cellsOf(line: String): List<String> {
    val cells = mutableListOf(StringBuilder())
    var code = false
    val text = line.trim().removePrefix("|")
    var at = 0
    while (at < text.length) {
        val char = text[at]
        when {
            char == '\\' && text.getOrNull(at + 1) == '|' -> {
                cells.last().append('|')
                at++
            }
            char == '|' && !code -> cells += StringBuilder()
            else -> {
                if (char == '`') code = !code
                cells.last().append(char)
            }
        }
        at++
    }
    // The bar at the end closes the last cell; it does not begin another.
    if (cells.size > 1 && cells.last().isBlank()) cells.removeAt(cells.lastIndex)
    return cells.map { it.toString().trim() }
}
