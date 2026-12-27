package dev.nyx.android.diff

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.wrapContentWidth
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import dev.nyx.android.R
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.design.described
import dev.nyx.android.link.DiffLine.Kind

internal val SignWidth = 14.dp
internal val NumberEnd = 6.dp
internal val CodeEnd = 12.dp

/** One line with its number and sign. [columns] is how many letters a row takes, or 0 without wrapping. */
@Composable
internal fun CodeLine(line: DiffRow.Line, metrics: CodeMetrics, columns: Int, sideways: SidewaysState) {
    val colors = Nyx.colors
    val code = TerminalColors.of(colors.isDark)
    val ground = when (line.kind) {
        Kind.Added -> colors.addedLine
        Kind.Removed -> colors.removedLine
        Kind.Context -> Color.Transparent
    }
    val shown = remember(line, columns, code) { codeText(line, columns, code) }
    Row(
        Modifier
            .fillMaxWidth()
            .drawBehind {
                drawRect(ground)
                if (line.marked) drawRect(colors.tint, size = Size(metrics.numbers.toPx(), size.height))
                if (line.marked) drawRect(colors.accent, size = Size(3.dp.toPx(), size.height))
            }
            .semantics(mergeDescendants = true) {},
    ) {
        Text(
            line.number?.toString().orEmpty(),
            Modifier.width(metrics.numbers).padding(end = NumberEnd),
            style = DiffType.lineNumber.copy(lineHeight = metrics.style.lineHeight),
            color = if (line.marked) colors.onTint else colors.muted,
            textAlign = TextAlign.End,
            maxLines = 1,
        )
        Sign(line.kind, metrics)
        Box(Modifier.weight(1f).clipToBounds()) {
            Text(
                shown,
                Modifier
                    .wrapContentWidth(Alignment.Start, unbounded = true)
                    .graphicsLayer { translationX = -sideways.offset },
                style = metrics.style,
                color = colors.ink,
                softWrap = false,
            )
        }
    }
}

@Composable
private fun Sign(kind: Kind, metrics: CodeMetrics) {
    val (sign, meaning, color) = when (kind) {
        Kind.Added -> Triple("+", R.string.diff_added, Nyx.colors.good)
        Kind.Removed -> Triple("−", R.string.diff_removed, Nyx.colors.bad)
        Kind.Context -> Triple("", null, Nyx.colors.muted)
    }
    Text(
        sign,
        Modifier.width(SignWidth).then(
            if (meaning == null) Modifier else Modifier.described(stringResource(meaning)),
        ),
        style = metrics.style.copy(fontWeight = FontWeight.SemiBold),
        color = color,
        maxLines = 1,
    )
}

/** The text of the line with its colours, broken into rows of [columns] cells. */
private fun codeText(line: DiffRow.Line, columns: Int, colors: TerminalColors): AnnotatedString {
    val spans = line.spans.map { AnnotatedString.Range(SpanStyle(colors.of(it.token)), it.start, it.end) }
    val whole = AnnotatedString(line.text, spans)
    val breaks = if (columns > 0) breaksOf(line.text, columns) else emptyList()
    if (breaks.isEmpty()) return whole
    return AnnotatedString.Builder().apply {
        (listOf(0) + breaks).zip(breaks + line.text.length).forEachIndexed { index, (from, to) ->
            if (index > 0) append('\n')
            append(whole.subSequence(from, to))
        }
    }.toAnnotatedString()
}

/** The colours of code are those of the terminal that goes with the theme. */
internal fun TerminalColors.of(token: Token): Color = when (token) {
    Token.Keyword -> magenta
    Token.Call -> blue
    Token.Text -> green
    Token.Number -> yellow
    Token.Comment -> brightBlack
}
