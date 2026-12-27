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
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.DiffCard
import dev.nyx.android.design.DiffKind
import dev.nyx.android.design.DiffLine
import dev.nyx.android.design.KeyShape
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.QuestionShape
import dev.nyx.android.design.SyntaxColors
import dev.nyx.android.design.TerminalColors

/** Pieces of code with their colours; a piece without one has the colour of text. */
private fun code(vararg pieces: Pair<String, Color?>): AnnotatedString = buildAnnotatedString {
    for ((text, color) in pieces) {
        if (color == null) append(text) else withStyle(SpanStyle(color)) { append(text) }
    }
}

@Composable
internal fun DiffGallery() = BoardPart {
    val syntax = SyntaxColors.current
    val keyword = syntax.keyword
    val function = syntax.function
    val number = syntax.number
    DiffCard("Line 28, startRefresh") {
        DiffLine(
            DiffKind.Same,
            28,
            code("export" to keyword, " " to null, "function" to keyword, " " to null, "startRefresh" to function, "(token) {" to null),
        )
        DiffLine(
            DiffKind.Removed,
            29,
            code("  " to null, "const" to keyword, " ttl = " to null, "15" to number, " * " to null, "60_000" to number),
        )
        DiffLine(DiffKind.Removed, 30, code("  " to null, "setTimeout" to function, "(refresh, ttl)" to null))
        DiffLine(DiffKind.Added, 29, code("  " to null, "// count from when the token was issued" to syntax.comment))
        DiffLine(
            DiffKind.Added,
            30,
            code("  " to null, "const" to keyword, " age = clock." to null, "now" to function, "() - token.issuedAt" to null),
        )
        DiffLine(
            DiffKind.Added,
            31,
            code("  " to null, "const" to keyword, " left = token.lifetime - age - SAFETY_MARGIN" to null),
            marked = true,
        )
        DiffLine(
            DiffKind.Added,
            32,
            code("  " to null, "setTimeout" to function, "(refresh, Math." to null, "max" to function, "(left, " to null, "0" to number, "))" to null),
            marked = true,
        )
    }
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
