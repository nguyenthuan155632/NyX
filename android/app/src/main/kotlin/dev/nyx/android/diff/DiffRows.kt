package dev.nyx.android.diff

import androidx.compose.runtime.Immutable
import dev.nyx.android.R
import dev.nyx.android.link.DiffLine
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.Finding
import dev.nyx.android.link.Hunk
import dev.nyx.android.words.Words

/** What a diff looks like from top to bottom. */
sealed interface DiffRow {
    data class Head(val title: String) : DiffRow

    @Immutable
    data class Line(
        val kind: DiffLine.Kind,
        /** Of the side the line is on: the old number of a removed line, otherwise the new one. */
        val number: Int?,
        val text: String,
        val spans: List<Span>,
        val marked: Boolean,
    ) : DiffRow

    /** Room after a hunk. */
    data object Gap : DiffRow

    /** Lines that are left out, where nothing says which. */
    data object Skipped : DiffRow

    /** Room for what is said of the lines above. */
    data class Inset(val id: String) : DiffRow

    data class Notice(val text: String) : DiffRow
}

/** Lines that something is said of. */
data class Mark(val id: String, val side: Finding.Side, val start: Int, val end: Int) {
    fun has(line: DiffLine): Boolean = when (side) {
        Finding.Side.Old -> line.old != null && line.old in start..end
        Finding.Side.New -> line.new != null && line.new in start..end
    }
}

/** A mark of the finding's lines. */
fun Finding.mark() = Mark(id, side, start, end)

/** With at most so many lines after a mark, what is said of it comes after the whole hunk. */
private const val TAIL = 3

fun diffRows(diff: FileDiff, words: Words, marks: List<Mark> = emptyList()): List<DiffRow> = buildList {
    val language = languageOf(diff.path)
    // What is said of lines in two hunks comes once, where the lines end.
    val last = marks.associate { mark -> mark.id to diff.hunks.indexOfLast { hunk -> hunk.lines.any(mark::has) } }
    diff.hunks.forEachIndexed { index, hunk ->
        add(DiffRow.Head(hunkTitle(hunk, words)))
        addAll(lineRows(hunk, language, words, marks, marks.filter { last[it.id] == index }))
        if (this.last() !is DiffRow.Inset && index < diff.hunks.lastIndex) add(DiffRow.Gap)
    }
    if (diff.truncated) add(DiffRow.Notice(words.text(R.string.diff_cut)))
}

private fun lineRows(
    hunk: Hunk,
    language: Language?,
    words: Words,
    marks: List<Mark>,
    ending: List<Mark>,
): List<DiffRow> {
    val insets = ending.groupBy { mark ->
        val end = hunk.lines.indexOfLast(mark::has)
        if (hunk.lines.lastIndex - end <= TAIL) hunk.lines.lastIndex else end
    }
    // The two sides are two texts: a comment that a removed line opens is not open in the added ones.
    var old: Stretch? = null
    var new: Stretch? = null
    return buildList {
        hunk.lines.forEachIndexed { index, line ->
            val text = shownText(line.text, words)
            val removed = line.kind == DiffLine.Kind.Removed
            val coloured = language?.colour(text, if (removed) old else new)
            if (line.kind != DiffLine.Kind.Added) old = coloured?.open
            if (!removed) new = coloured?.open
            add(
                DiffRow.Line(
                    line.kind,
                    if (removed) line.old else line.new,
                    text,
                    coloured?.spans.orEmpty(),
                    marks.any { it.has(line) },
                ),
            )
            insets[index]?.forEach { add(DiffRow.Inset(it.id)) }
        }
    }
}

/** "Line 28, startRefresh". */
fun hunkTitle(hunk: Hunk, words: Words): String {
    val line = if (hunk.lines.isNotEmpty() && hunk.lines.all { it.new == null }) hunk.oldStart else hunk.newStart
    return listOfNotNull(words.text(R.string.diff_line, line.coerceAtLeast(1)), hunk.section?.let(::sectionName)).joinToString()
}

private val Named = Regex("""\b(?:fn|fun|func|function|def|class|struct|enum|trait|impl|interface|object)\s+([\w$.]+)""")
private val Called = Regex("""([\w$]+)\s*\(""")

/** The name in a line such as `export function startRefresh(token) {`, or the line when it has none. */
fun sectionName(section: String): String? {
    val line = section.trim()
    val name = Named.find(line) ?: Called.find(line)
    return (name?.groupValues?.get(1) ?: line).ifEmpty { null }
}
