package dev.nyx.android.settings

import androidx.annotation.FontRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.R
import dev.nyx.android.design.CardShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType
import dev.nyx.android.design.TerminalColors

private val RobotoMono = FontFamily(Font(R.font.roboto_mono))
private val NoMarkLeftBehind = FontFamily(
    Font(R.font.no_mark_left_behind, FontWeight.Normal),
    Font(R.font.no_mark_left_behind_bold, FontWeight.Bold),
)

/** The file of the font, for what draws its letters itself. */
val TerminalFont.file: Int
    @FontRes get() = when (this) {
        TerminalFont.RobotoMono -> R.font.roboto_mono
        TerminalFont.NoMarkLeftBehind -> R.font.no_mark_left_behind
        TerminalFont.JetBrainsMono, TerminalFont.SameAsMac -> R.font.jetbrains_mono
    }

/** The file of the bold letters. Null when [file] has all weights. */
val TerminalFont.boldFile: Int?
    @FontRes get() = if (this == TerminalFont.NoMarkLeftBehind) R.font.no_mark_left_behind_bold else null

/** The family to draw a terminal with. The Mac's own font is not known to the phone yet, so it is JetBrains Mono. */
fun TerminalFont.family(): FontFamily = when (this) {
    TerminalFont.RobotoMono -> RobotoMono
    TerminalFont.NoMarkLeftBehind -> NoMarkLeftBehind
    TerminalFont.JetBrainsMono, TerminalFont.SameAsMac -> checkNotNull(NyxType.path.fontFamily)
}

/** A line of a terminal is this many times as high as its text. */
const val TerminalLineHeight = 1.52f

/** A piece of a terminal, drawn with [text] as it will be. */
@Composable
internal fun TerminalPreview(text: TerminalText) {
    val what = stringResource(R.string.settings_preview)
    val colours = TerminalColors.of(text.colours.isDark(Nyx.colors.isDark))
    Box(
        Modifier
            .fillMaxWidth()
            .height(214.dp)
            .clip(CardShape)
            .background(colours.background)
            .border(1.dp, colours.edge, CardShape)
            .padding(horizontal = 15.dp, vertical = 13.dp)
            .clearAndSetSemantics { contentDescription = what },
    ) {
        Text(
            sample(colours),
            style = NyxType.path.copy(
                fontFamily = text.font.family(),
                fontSize = text.size.sp,
                lineHeight = (text.size * TerminalLineHeight).sp,
            ),
            color = colours.foreground,
            softWrap = false,
            overflow = TextOverflow.Clip,
        )
    }
}

private fun sample(c: TerminalColors): AnnotatedString = buildAnnotatedString {
    fun put(text: String, color: Color = c.foreground) = withStyle(SpanStyle(color)) { append(text) }
    fun result(mark: String, markColor: Color, file: String, count: String, time: String, timeColor: Color = c.brightBlack) {
        put(" $mark ", markColor)
        put("$file ")
        put("($count)", c.brightBlack)
        put("${time.padStart(32 - file.length - count.length)}\n", timeColor)
    }
    put("~/code/api-server", c.blue)
    put(" on ")
    put("fix/login-timeout\n", c.magenta)
    put("❯ ", c.green)
    put("pnpm test auth\n")
    result("✓", c.green, "session.test.ts", "12", "240ms")
    result("✓", c.green, "token.test.ts", "8", "118ms")
    result("✗", c.red, "timeout.test.ts", "5", "402ms", c.yellow)
    put("   × refreshes before expiry\n", c.red)
    put("     expected ")
    put("200", c.green)
    put(", got ")
    put("401\n", c.red)
    put("     at timeout.test.ts:48:22", c.brightBlack)
}
