package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp

/** The colours of code. They are those of the terminal set that goes with the theme. */
@Immutable
class SyntaxColors(val keyword: Color, val function: Color, val number: Color, val comment: Color) {
    companion object {
        fun of(terminal: TerminalColors) =
            SyntaxColors(terminal.magenta, terminal.blue, terminal.yellow, terminal.brightBlack)

        val current: SyntaxColors
            @Composable @ReadOnlyComposable get() = of(TerminalColors.of(Nyx.colors.isDark))
    }
}

enum class DiffKind { Same, Added, Removed }

/** A piece of a diff on a card, under a line that says where it is. */
@Composable
fun DiffCard(place: String, modifier: Modifier = Modifier, lines: @Composable ColumnScope.() -> Unit) {
    val colors = Nyx.colors
    Column(
        modifier
            .fillMaxWidth()
            .clip(FieldShape)
            .background(colors.card)
            .border(1.dp, colors.line, FieldShape)
            .padding(1.dp),
    ) {
        DiffPlace(place)
        lines()
    }
}

/** The line between two pieces of a diff: "Line 28, startRefresh". */
@Composable
fun DiffPlace(text: String, modifier: Modifier = Modifier) = Text(
    text,
    modifier.fillMaxWidth().background(Nyx.colors.sunken).padding(horizontal = 16.dp, vertical = 7.dp),
    style = NyxType.path,
    color = Nyx.colors.muted,
    maxLines = 1,
    overflow = TextOverflow.Ellipsis,
)

/**
 * One line of a diff. [marked] lines belong to a finding: a bar at the edge and a soft number. With [wrap] a long
 * line goes on below; without it the line keeps its length, and the caller lets it scroll sideways.
 */
@Composable
fun DiffLine(
    kind: DiffKind,
    number: Int?,
    code: AnnotatedString,
    modifier: Modifier = Modifier,
    marked: Boolean = false,
    wrap: Boolean = true,
) {
    val colors = Nyx.colors
    val fill = when (kind) {
        DiffKind.Same -> Color.Transparent
        DiffKind.Added -> colors.addedLine
        DiffKind.Removed -> colors.removedLine
    }
    val bar = colors.accent
    Row(
        modifier.then(if (wrap) Modifier.fillMaxWidth() else Modifier).height(IntrinsicSize.Min).background(fill),
    ) {
        Box(
            Modifier
                .width(38.dp)
                .fillMaxHeight()
                .background(if (marked) colors.tint else Color.Transparent)
                .drawBehind { if (marked) drawRect(bar, size = Size(3.dp.toPx(), size.height)) }
                .padding(end = 6.dp),
        ) {
            Text(
                number?.toString().orEmpty(),
                Modifier.fillMaxWidth(),
                style = NyxType.diffNumber,
                color = if (marked) colors.onTint else colors.muted,
                textAlign = TextAlign.End,
                maxLines = 1,
            )
        }
        Text(
            when (kind) {
                DiffKind.Same -> ""
                DiffKind.Added -> "+"
                DiffKind.Removed -> "−"
            },
            Modifier.width(14.dp),
            style = NyxType.diffSign,
            color = if (kind == DiffKind.Added) colors.good else colors.bad,
        )
        Text(
            code,
            (if (wrap) Modifier.weight(1f) else Modifier).padding(end = 12.dp),
            style = NyxType.diff,
            color = colors.ink,
            softWrap = wrap,
        )
    }
}
