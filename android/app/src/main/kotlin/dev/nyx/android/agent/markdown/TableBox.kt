package dev.nyx.android.agent.markdown

import androidx.compose.foundation.border
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import dev.nyx.android.agent.AgentType
import dev.nyx.android.design.FieldShape
import dev.nyx.android.design.Nyx

/** The widest a column gets before its words wrap. */
private val WidestColumn = 240.dp

/** A table with columns as wide as their words. It scrolls sideways inside its own frame. */
@Composable
internal fun TableBox(table: Block.Table, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    val rows = listOf(table.header) + table.rows
    val columns = table.header.size
    val widest = with(LocalDensity.current) { WidestColumn.roundToPx() }
    val lines = remember(table) { mutableListOf<Int>() }
    Layout(
        content = {
            rows.forEachIndexed { index, row ->
                for (cell in row) {
                    val style = if (index == 0) AgentType.table.copy(fontWeight = FontWeight.SemiBold) else AgentType.table
                    Words(cell.spans, style, colors.ink, Modifier.padding(horizontal = 14.dp, vertical = 10.dp))
                }
            }
        },
        modifier = modifier
            .clip(FieldShape)
            .border(1.dp, colors.line, FieldShape)
            .horizontalScroll(rememberScrollState())
            .drawBehind {
                for (y in lines) drawLine(colors.line, Offset(0f, y.toFloat()), Offset(size.width, y.toFloat()), 1.dp.toPx())
            },
    ) { cells, _ ->
        val placed = cells.map { it.measure(Constraints(maxWidth = widest)) }.chunked(columns)
        val widths = List(columns) { column -> placed.maxOf { it[column].width } }
        val heights = placed.map { row -> row.maxOf { it.height } }
        lines.clear()
        heights.dropLast(1).runningReduce(Int::plus).let(lines::addAll)
        layout(widths.sum(), heights.sum()) {
            var y = 0
            placed.forEachIndexed { index, row ->
                var x = 0
                row.forEachIndexed { column, cell ->
                    val room = widths[column] - cell.width
                    val moved = when (table.header[column].side) {
                        Block.Side.Start -> 0
                        Block.Side.Middle -> room / 2
                        Block.Side.End -> room
                    }
                    cell.place(x + moved, y)
                    x += widths[column]
                }
                y += heights[index]
            }
        }
    }
}
