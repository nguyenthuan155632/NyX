package dev.nyx.android.agent.steps

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.AgentType
import dev.nyx.android.agent.addedLine
import dev.nyx.android.agent.removedLine
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.EditLine
import dev.nyx.android.words.plural

private const val MOST_LINES = 120

/** The lines of an edit, looking as they do in the Git panel. Long lines wrap. */
@Composable
fun DiffBlock(lines: List<EditLine>, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    val shape = RoundedCornerShape(10.dp)
    Column(
        modifier.fillMaxWidth().clip(shape).background(colors.background).border(1.dp, colors.line, shape)
            .padding(vertical = 6.dp),
    ) {
        for (line in lines.take(MOST_LINES)) DiffRow(line)
        val more = lines.size - MOST_LINES
        if (more > 0) Note("$more more ${plural(more, "line", "lines")}")
    }
}

@Composable
private fun DiffRow(line: EditLine) {
    val colors = Nyx.colors
    if (line.kind == EditLine.Kind.Gap) return Note("⋯")
    val (fill, sign, signColor) = when (line.kind) {
        EditLine.Kind.Added -> Triple(addedLine, "+", colors.good)
        EditLine.Kind.Removed -> Triple(removedLine, "−", colors.bad)
        else -> Triple(Color.Transparent, "", colors.muted)
    }
    Row(Modifier.fillMaxWidth().background(fill).padding(end = 12.dp)) {
        Text(
            line.number?.toString().orEmpty(),
            Modifier.width(38.dp).padding(end = 6.dp),
            style = AgentType.diffNumber,
            color = colors.muted,
            textAlign = TextAlign.End,
            maxLines = 1,
        )
        Text(sign, Modifier.width(14.dp), style = AgentType.diff, color = signColor)
        Text(line.text, Modifier.weight(1f), style = AgentType.diff)
    }
}

@Composable
private fun Note(text: String) =
    Text(text, Modifier.padding(start = 38.dp), style = NyxType.path, color = Nyx.colors.muted)
