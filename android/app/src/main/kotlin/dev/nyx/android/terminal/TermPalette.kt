package dev.nyx.android.terminal

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.Nyx
import dev.nyx.android.link.TermColor

/** The colours inside the terminal, tuned to be read on its background. */
@Immutable
class TermPalette(
    val background: Color,
    val text: Color,
    val selection: Color,
    val cursor: Color,
    /** For words of the app itself on the terminal background, quieter than [text]. */
    val quiet: Color,
    /** The bars in place of lines that have not arrived. */
    val placeholder: Color,
    private val ansi: List<Color>,
) {
    /** The plainest of the quiet colours: bright black. */
    val faint: Color get() = ansi[8]

    fun foreground(color: TermColor): Color = resolve(color) ?: text

    /** Null for the default, which needs no painting. */
    fun fill(color: TermColor): Color? = resolve(color)

    private fun resolve(color: TermColor): Color? = when (color) {
        TermColor.Default -> null
        is TermColor.Ansi -> ansi.getOrNull(color.index)
        is TermColor.Rgb -> Color(0xFF000000 or (color.value.toLong() and 0xFFFFFF))
    }
}

private fun colors(vararg values: Long) = values.map { Color(0xFF000000 or it) }

val DarkTerminal = TermPalette(
    background = Color(0xFF171411),
    text = Color(0xFFE9E0D3),
    selection = Color(0xFF5A3A2B),
    cursor = Color(0xFFE2906C),
    quiet = Color(0xFFD8CFC2),
    placeholder = Color(0xFF332D27),
    ansi = colors(
        0x4A433B, 0xE27D6C, 0xA3BC82, 0xDDB56A, 0x8FB0D2, 0xC79BC0, 0x86BDB4, 0xD8CFC2,
        0xA2978A, 0xF09C8C, 0xBBD29B, 0xEDCB88, 0xABC8E6, 0xDBB5D4, 0xA3D4CB, 0xFAF4EA,
    ),
)

val LightTerminal = TermPalette(
    background = Color(0xFFFCF9F2),
    text = Color(0xFF332D28),
    selection = Color(0xFFF3D3C3),
    cursor = Color(0xFFA94A2A),
    quiet = Color(0xFF766B5E),
    placeholder = Color(0xFFE2DACB),
    ansi = colors(
        0x332D28, 0xA8352B, 0x4A682D, 0x7D560D, 0x2F5F8F, 0x84467C, 0x22655F, 0x766B5E,
        0x6B6157, 0xB93E32, 0x547430, 0x8A6012, 0x3A6FA3, 0x965589, 0x2B756E, 0x1F1A17,
    ),
)

/** The terminal follows the theme of the app unless the user keeps it dark. */
@Composable
fun palette(choice: TerminalColors): TermPalette = when (choice) {
    TerminalColors.LikeTheApp -> if (Nyx.colors.isDark) DarkTerminal else LightTerminal
    TerminalColors.AlwaysDark -> DarkTerminal
}
