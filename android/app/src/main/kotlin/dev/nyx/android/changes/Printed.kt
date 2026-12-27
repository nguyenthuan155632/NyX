package dev.nyx.android.changes

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import dev.nyx.android.design.TerminalColors

private val Bad = Regex("""\b(error|fatal|failed|rejected)\b""", RegexOption.IGNORE_CASE)
private val Placed = Regex("""^\s*\d+:\d+\s+(.+)$""")

/** What git or a hook printed, with the words that tell what is wrong in red and a linter's remarks dim. */
fun printed(words: String): AnnotatedString = buildAnnotatedString {
    fun paint(range: IntRange, color: Color, from: Int) =
        addStyle(SpanStyle(color), from + range.first, from + range.last + 1)

    words.trimEnd().lines().forEachIndexed { index, line ->
        if (index > 0) append('\n')
        val from = length
        append(line)
        val remark = Placed.find(line)?.groups?.get(1)
        if (remark != null) paint(remark.range, TerminalColors.Dark.brightBlack, from)
        Bad.find(line)?.let { if (remark == null) paint(it.range, TerminalColors.Dark.red, from) }
    }
}
