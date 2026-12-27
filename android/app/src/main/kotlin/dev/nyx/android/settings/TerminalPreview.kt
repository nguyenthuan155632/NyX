package dev.nyx.android.settings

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
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.Font
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import dev.nyx.android.R
import dev.nyx.android.design.CardShape
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

/** The few colours the sample needs, from the terminal colours of the design. */
private class SampleColours(
    val paper: Color,
    val edge: Color,
    val text: Color,
    val red: Color,
    val green: Color,
    val yellow: Color,
    val blue: Color,
    val magenta: Color,
    val faint: Color,
)

private val DarkSample = SampleColours(
    Color(0xFF171411), Color(0xFF332D27), Color(0xFFE9E0D3), Color(0xFFE27D6C), Color(0xFFA3BC82),
    Color(0xFFDDB56A), Color(0xFF8FB0D2), Color(0xFFC79BC0), Color(0xFFA2978A),
)

private val LightSample = SampleColours(
    Color(0xFFFCF9F2), Color(0xFFE2DACB), Color(0xFF332D28), Color(0xFFA8352B), Color(0xFF4A682D),
    Color(0xFF7D560D), Color(0xFF2F5F8F), Color(0xFF84467C), Color(0xFF6B6157),
)

private val RobotoMono = FontFamily(Font(R.font.roboto_mono))

/** The family to draw a terminal with. The Mac's own font is not known to the phone yet, so it is JetBrains Mono. */
fun TerminalFont.family(): FontFamily = when (this) {
    TerminalFont.RobotoMono -> RobotoMono
    TerminalFont.JetBrainsMono, TerminalFont.SameAsMac -> checkNotNull(NyxType.path.fontFamily)
}

/** A line of a terminal is this many times as high as its text. */
const val TerminalLineHeight = 1.52f

/** A piece of a terminal, drawn with [text] as it will be. */
@Composable
internal fun TerminalPreview(text: TerminalText) {
    val colours = if (text.colours.isDark(Nyx.colors.isDark)) DarkSample else LightSample
    Box(
        Modifier
            .fillMaxWidth()
            .height(214.dp)
            .clip(CardShape)
            .background(colours.paper)
            .border(1.dp, colours.edge, CardShape)
            .padding(horizontal = 15.dp, vertical = 13.dp)
            .clearAndSetSemantics { contentDescription = "How the terminal will look" },
    ) {
        Text(
            sample(colours),
            style = NyxType.path.copy(
                fontFamily = text.font.family(),
                fontSize = text.size.sp,
                lineHeight = (text.size * TerminalLineHeight).sp,
            ),
            color = colours.text,
            softWrap = false,
            overflow = TextOverflow.Clip,
        )
    }
}

private fun sample(c: SampleColours): AnnotatedString = buildAnnotatedString {
    fun put(text: String, color: Color = c.text) = withStyle(SpanStyle(color)) { append(text) }
    fun result(mark: String, markColor: Color, file: String, count: String, time: String, timeColor: Color = c.faint) {
        put(" $mark ", markColor)
        put("$file ")
        put("($count)", c.faint)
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
    put("     at timeout.test.ts:48:22", c.faint)
}
