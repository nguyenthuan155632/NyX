package dev.nyx.android.agent.steps

/** A run of command output in one look. [colour] counts from 0 to 15, as in a terminal. */
data class Run(val text: String, val colour: Int? = null, val bold: Boolean = false, val dim: Boolean = false)

/** Everything that begins with Escape: colours, moves of the cursor, titles and links. */
private val Escape = Regex("\u001b(?:\\[([0-?]*)[ -/]*([@-~])|][^\u0007\u001b]*(?:\u0007|\u001b\\\\)?|[@-Z\\\\^_])")

/** Reads the 16 colours, bold and dim out of command output, and leaves out what only a terminal can do. */
fun parseAnsi(text: String): List<Run> {
    val runs = mutableListOf<Run>()
    var look = Run("")
    var from = 0

    fun add(until: Int) {
        val part = text.substring(from, until).filter { it == '\n' || it == '\t' || it >= ' ' }
        if (part.isNotEmpty()) runs += look.copy(text = part)
    }

    for (match in Escape.findAll(text)) {
        add(match.range.first)
        from = match.range.last + 1
        if (match.groupValues[2] == "m") look = look.after(match.groupValues[1])
    }
    add(text.length)
    return runs
}

private fun Run.after(codes: String): Run {
    var look = this
    val numbers = codes.split(';', ':').map { it.toIntOrNull() ?: 0 }
    var at = 0
    while (at < numbers.size) {
        when (val code = numbers[at]) {
            0 -> look = Run(text)
            1 -> look = look.copy(bold = true)
            2 -> look = look.copy(dim = true)
            22 -> look = look.copy(bold = false, dim = false)
            in 30..37 -> look = look.copy(colour = code - 30)
            // One of 256 colours, or any colour at all: only the first 16 are known here.
            38, 48 -> {
                val palette = numbers.getOrNull(at + 1) == 5
                if (code == 38) look = look.copy(colour = numbers.getOrNull(at + 2)?.takeIf { palette && it < 16 })
                at += if (palette) 2 else 4
            }
            39 -> look = look.copy(colour = null)
            in 90..97 -> look = look.copy(colour = code - 90 + 8)
        }
        at++
    }
    return look
}

/** The last [most] lines, and how many were left out before them. */
fun lastLines(text: String, most: Int): Pair<String, Int> {
    val lines = text.trimEnd('\n').lines()
    val hidden = (lines.size - most).coerceAtLeast(0)
    return lines.drop(hidden).joinToString("\n") to hidden
}
