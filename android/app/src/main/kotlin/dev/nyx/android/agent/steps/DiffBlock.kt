package dev.nyx.android.agent.steps

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.diff.DiffLines
import dev.nyx.android.diff.DiffRow
import dev.nyx.android.diff.Language
import dev.nyx.android.diff.Stretch
import dev.nyx.android.diff.colour
import dev.nyx.android.diff.languageOf
import dev.nyx.android.diff.shownText
import dev.nyx.android.link.DiffLine
import dev.nyx.android.link.EditLine
import dev.nyx.android.words.plural

private const val MOST_LINES = 120

/** The lines of an edit, as the Git panel draws them. [file] says how to colour them. */
@Composable
fun DiffBlock(lines: List<EditLine>, file: String, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(10.dp)
    DiffLines(
        remember(lines, file) { editRows(lines, languageOf(file)) },
        modifier.fillMaxWidth().clip(shape).background(colors.background).border(1.dp, colors.line, shape)
            .padding(vertical = 6.dp),
    )
}

internal fun editRows(lines: List<EditLine>, language: Language?): List<DiffRow> = buildList {
    // The two sides are two texts, as in a whole diff.
    var old: Stretch? = null
    var new: Stretch? = null
    for (line in lines.take(MOST_LINES)) {
        val kind = when (line.kind) {
            EditLine.Kind.Same -> DiffLine.Kind.Context
            EditLine.Kind.Added -> DiffLine.Kind.Added
            EditLine.Kind.Removed -> DiffLine.Kind.Removed
            EditLine.Kind.Gap -> {
                old = null
                new = null
                add(DiffRow.Skipped)
                continue
            }
        }
        val text = shownText(line.text)
        val coloured = language?.colour(text, if (kind == DiffLine.Kind.Removed) old else new)
        if (kind != DiffLine.Kind.Added) old = coloured?.open
        if (kind != DiffLine.Kind.Removed) new = coloured?.open
        add(DiffRow.Line(kind, line.number, text, coloured?.spans.orEmpty(), marked = false))
    }
    val more = lines.size - MOST_LINES
    if (more > 0) add(DiffRow.Notice("$more more ${plural(more, "line", "lines")}"))
}
