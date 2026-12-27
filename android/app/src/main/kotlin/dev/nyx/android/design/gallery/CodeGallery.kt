package dev.nyx.android.design.gallery

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.FieldShape
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuestionShape
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.diff.DiffLines
import dev.nyx.android.diff.Mark
import dev.nyx.android.diff.diffRows
import dev.nyx.android.link.DiffLine
import dev.nyx.android.link.DiffLine.Kind
import dev.nyx.android.link.FileDiff
import dev.nyx.android.link.Finding
import dev.nyx.android.link.Hunk
import dev.nyx.android.words.rememberWords

/** Pieces of code with their colours; a piece without one has the colour of text. */
private fun code(vararg pieces: Pair<String, Color?>): AnnotatedString = buildAnnotatedString {
    for ((text, color) in pieces) {
        if (color == null) append(text) else withStyle(SpanStyle(color)) { append(text) }
    }
}

/** As a diff comes from the Mac. */
private val Sample = FileDiff(
    "refresh.ts",
    listOf(
        Hunk(
            28,
            28,
            "export function startRefresh(token) {",
            listOf(
                DiffLine(Kind.Context, 28, 28, "export function startRefresh(token) {"),
                DiffLine(Kind.Removed, 29, null, "  const ttl = 15 * 60_000"),
                DiffLine(Kind.Removed, 30, null, "  setTimeout(refresh, ttl)"),
                DiffLine(Kind.Added, null, 29, "  // count from when the token was issued"),
                DiffLine(Kind.Added, null, 30, "  const age = clock.now() - token.issuedAt"),
                DiffLine(Kind.Added, null, 31, "  const left = token.lifetime - age - SAFETY_MARGIN"),
                DiffLine(Kind.Added, null, 32, "  setTimeout(refresh, Math.max(left, 0))"),
            ),
        ),
    ),
)

@Composable
internal fun DiffGallery() = BoardPart {
    val colors = Nyx.colors
    val words = rememberWords()
    DiffLines(
        remember(words) { diffRows(Sample, words, listOf(Mark("finding", Finding.Side.New, 31, 32))) },
        Modifier.fillMaxWidth().clip(FieldShape).background(colors.card).border(1.dp, colors.line, FieldShape),
    )
}

private val AnsiNames = listOf("Black", "Red", "Green", "Yellow", "Blue", "Magenta", "Cyan", "White")

/** One half of the board of the terminal colours. */
@Composable
internal fun TerminalGallery(terminal: TerminalColors) = Column(
    Modifier
        .fillMaxWidth()
        .background(terminal.background, QuestionShape)
        .border(1.dp, terminal.edge, QuestionShape)
        .padding(horizontal = 29.dp, vertical = 27.dp),
    verticalArrangement = Arrangement.spacedBy(12.dp),
) {
    for (index in 0 until 8) {
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp)) {
            Swatch(terminal, index, AnsiNames[index], Modifier.weight(1f))
            Swatch(terminal, index + 8, "Bright ${AnsiNames[index].lowercase()}", Modifier.weight(1f))
        }
    }
    Text(
        code(
            "~/code/api-server" to terminal.blue, " on " to null, "fix/login-timeout\n" to terminal.magenta,
            "❯" to terminal.green, " pnpm test auth\n" to null,
            " ✗" to terminal.red, " timeout.test.ts " to null, "(5)  " to terminal.brightBlack, "402ms" to terminal.yellow,
        ),
        style = NyxType.diff,
        color = terminal.foreground,
    )
    Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
        Text("selection", Modifier.background(terminal.selection), terminal.foreground, style = NyxType.diff)
        Box(Modifier.size(8.dp, 20.dp).background(terminal.cursor))
    }
}

@Composable
private fun Swatch(terminal: TerminalColors, index: Int, name: String, modifier: Modifier) = Row(
    modifier,
    horizontalArrangement = Arrangement.spacedBy(12.dp),
    verticalAlignment = Alignment.CenterVertically,
) {
    Box(Modifier.size(40.dp).background(terminal.ansi[index], KeyShape).border(1.dp, terminal.edge, KeyShape))
    Text(name, style = NyxType.label, color = terminal.foreground)
}

@BoardPreview @Composable private fun Diffs() = Board { DiffGallery() }

@BoardPreview @Composable private fun TerminalDark() = Board { TerminalGallery(TerminalColors.Dark) }

@BoardPreview @Composable private fun TerminalLight() = Board { TerminalGallery(TerminalColors.Light) }
