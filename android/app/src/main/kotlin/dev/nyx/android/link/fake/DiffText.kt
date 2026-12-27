package dev.nyx.android.link.fake

import dev.nyx.android.link.DiffLine
import dev.nyx.android.link.DiffLine.Kind
import dev.nyx.android.link.Hunk

private val Head = Regex("""@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@ ?(.*)""")

/** Reads the hunks of a unified diff, to write the samples in the form everybody knows. */
fun hunksOf(diff: String): List<Hunk> {
    val hunks = mutableListOf<Hunk>()
    for (line in diff.trimIndent().lines()) {
        val head = Head.matchEntire(line)
        if (head != null) {
            val (old, new, section) = head.destructured
            hunks += Hunk(old.toInt(), new.toInt(), section.ifEmpty { null }, emptyList())
            continue
        }
        val hunk = hunks.removeLastOrNull() ?: continue
        hunks += hunk.copy(lines = hunk.lines + hunk.next(line))
    }
    return hunks
}

private fun Hunk.next(line: String): DiffLine {
    val old = oldStart + lines.count { it.old != null }
    val new = newStart + lines.count { it.new != null }
    val text = line.drop(1)
    return when (line.firstOrNull()) {
        '+' -> DiffLine(Kind.Added, null, new, text)
        '-' -> DiffLine(Kind.Removed, old, null, text)
        else -> DiffLine(Kind.Context, old, new, text)
    }
}
