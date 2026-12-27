package dev.nyx.android.diff

import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.Orientation
import androidx.compose.foundation.gestures.rememberScrollableState
import androidx.compose.foundation.gestures.scrollable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.rememberTextMeasurer
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.link.FileDiff
import dev.nyx.android.words.rememberWords
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** From so many lines on, a diff is coloured beside the main thread. */
private const val LARGE = 400

/** The rows of [diff], or null for the moment that a large one takes. */
@Composable
fun rememberDiffRows(diff: FileDiff, marks: List<Mark> = emptyList()): List<DiffRow>? {
    val large = diff.hunks.sumOf { it.lines.size } >= LARGE
    val words = rememberWords()
    if (!large) return remember(diff, marks, words) { diffRows(diff, words, marks) }
    return produceState<List<DiffRow>?>(null, diff, marks) {
        value = withContext(Dispatchers.Default) { diffRows(diff, words, marks) }
    }.value
}

/** The place of a diff that scrolls sideways, in pixels. */
class SidewaysState {
    var offset by mutableFloatStateOf(0f)
        private set
    private var reach = 0f

    /** A smaller reach, as after turning the phone, takes the lines back into view. */
    fun limit(reach: Float) {
        this.reach = reach
        if (offset > reach) offset = reach
    }

    /** Moves by [delta] as far as it goes, and returns how far that was. */
    fun drag(delta: Float): Float {
        val next = (offset - delta).coerceIn(0f, reach)
        return (offset - next).also { offset = next }
    }
}

/**
 * A unified diff. With [wrap] a long line goes on in the next row, otherwise all lines move sideways together
 * beside their numbers. [inset] draws what is said of the lines above it.
 */
@Composable
fun DiffView(
    rows: List<DiffRow>,
    wrap: Boolean,
    modifier: Modifier = Modifier,
    code: TextStyle = DiffType.code,
    list: LazyListState = rememberLazyListState(),
    bottom: Dp = 0.dp,
    inset: @Composable (id: String) -> Unit = {},
) {
    val metrics = rememberCodeMetrics(rows, code)
    val sideways = remember(rows) { SidewaysState() }
    val widest = remember(rows) { rows.maxOfOrNull { if (it is DiffRow.Line) cellsOf(it.text) else 0 } ?: 0 }

    BoxWithConstraints(modifier.background(Nyx.colors.card)) {
        val density = LocalDensity.current
        val room = with(density) { (maxWidth - metrics.gutter).toPx() }
        val end = with(density) { CodeEnd.toPx() }
        val columns = if (wrap) ((room - end) / metrics.cell).toInt().coerceAtLeast(1) else 0
        val reach = if (wrap) 0f else (widest * metrics.cell + end - room).coerceAtLeast(0f)
        SideEffect { sideways.limit(reach) }

        LazyColumn(
            Modifier
                .fillMaxSize()
                .scrollable(rememberScrollableState(sideways::drag), Orientation.Horizontal, enabled = !wrap),
            state = list,
            contentPadding = PaddingValues(bottom = bottom),
        ) {
            itemsIndexed(rows, contentType = { _, row -> row::class }) { _, row ->
                RowOf(row, metrics, columns, sideways, inset)
            }
        }
        if (reach > 0f) SidewaysBar(sideways, room, reach)
    }
}

/** A few rows inside something that scrolls itself. Long lines wrap. */
@Composable
fun DiffLines(rows: List<DiffRow>, modifier: Modifier = Modifier, code: TextStyle = DiffType.code) {
    val metrics = rememberCodeMetrics(rows, code)
    val still = remember { SidewaysState() }
    BoxWithConstraints(modifier) {
        val room = with(LocalDensity.current) { (maxWidth - metrics.gutter - CodeEnd).toPx() }
        val columns = (room / metrics.cell).toInt().coerceAtLeast(1)
        Column { for (row in rows) RowOf(row, metrics, columns, still) {} }
    }
}

@Composable
private fun RowOf(
    row: DiffRow,
    metrics: CodeMetrics,
    columns: Int,
    sideways: SidewaysState,
    inset: @Composable (id: String) -> Unit,
) = when (row) {
    is DiffRow.Head -> HunkHead(row.title)
    is DiffRow.Line -> CodeLine(row, metrics, columns, sideways)
    is DiffRow.Inset -> inset(row.id)
    is DiffRow.Notice -> Text(row.text, Modifier.padding(16.dp), style = NyxType.small, color = Nyx.colors.muted)
    DiffRow.Gap -> Spacer(Modifier.height(10.dp))
    DiffRow.Skipped ->
        Text("⋯", Modifier.padding(start = metrics.gutter), style = NyxType.path, color = Nyx.colors.muted)
}

/** What a letter and a line number take. */
class CodeMetrics(val style: TextStyle, val cell: Float, val numbers: Dp) {
    val gutter: Dp get() = numbers + SignWidth
}

@Composable
private fun rememberCodeMetrics(rows: List<DiffRow>, code: TextStyle): CodeMetrics {
    val measurer = rememberTextMeasurer()
    val density = LocalDensity.current
    return remember(rows, code, density) {
        // One letter alone is rounded to a whole pixel.
        val cell = measurer.measure("0".repeat(100), code).size.width / 100f
        val digits = rows.maxOfOrNull { ((it as? DiffRow.Line)?.number ?: 0).toString().length } ?: 0
        val number = measurer.measure("0".repeat(digits.coerceAtLeast(1)), DiffType.lineNumber).size.width
        val numbers = with(density) { number.toDp() } + NumberEnd + 4.dp
        CodeMetrics(code, cell, maxOf(numbers, 38.dp))
    }
}

@Composable
private fun HunkHead(title: String) {
    Text(
        title,
        Modifier
            .fillMaxWidth()
            .background(Nyx.colors.sunken)
            .padding(horizontal = 16.dp, vertical = 7.dp)
            .semantics { heading() },
        style = NyxType.path,
        color = Nyx.colors.muted,
        maxLines = 1,
        overflow = TextOverflow.Ellipsis,
    )
}

/** How far to the side the lines are, and how much of them is in view. */
@Composable
private fun BoxScope.SidewaysBar(sideways: SidewaysState, room: Float, reach: Float) {
    val colors = Nyx.colors
    Box(
        Modifier
            .align(Alignment.BottomCenter)
            .fillMaxWidth()
            .padding(start = 60.dp, end = 20.dp, bottom = 8.dp)
            .height(5.dp)
            .background(colors.sunken, RoundedCornerShape(3.dp))
            .clipToBounds()
            .drawBehind {
                val all = room + reach
                drawRoundRect(
                    colors.muted,
                    Offset(size.width * sideways.offset / all, 0f),
                    Size(size.width * room / all, size.height),
                    CornerRadius(size.height / 2),
                )
            },
    )
}
