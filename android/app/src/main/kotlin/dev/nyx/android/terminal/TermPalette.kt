package dev.nyx.android.terminal

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.TerminalColors
import dev.nyx.android.link.TermColor
import dev.nyx.android.settings.TerminalColours

/** What each colour of a terminal is used for, from the [colors] of the design. */
@Immutable
class TermPalette(private val colors: TerminalColors) {
    val background: Color get() = colors.background
    val text: Color get() = colors.foreground
    val selection: Color get() = colors.selection
    val cursor: Color get() = colors.cursor

    /** For words of the app itself on the terminal background, quieter than [text]. */
    val quiet: Color get() = colors.white

    /** The plainest of the quiet colours. */
    val faint: Color get() = colors.brightBlack

    /** The bars in place of lines that have not arrived. */
    val placeholder: Color get() = colors.edge

    fun foreground(color: TermColor): Color = resolve(color) ?: text

    /** Null for the default, which needs no painting. */
    fun fill(color: TermColor): Color? = resolve(color)

    private fun resolve(color: TermColor): Color? = when (color) {
        TermColor.Default -> null
        is TermColor.Ansi -> colors.ansi.getOrNull(color.index)
        is TermColor.Rgb -> Color(0xFF000000 or (color.value.toLong() and 0xFFFFFF))
    }
}

val DarkTerminal = TermPalette(TerminalColors.Dark)
private val LightTerminal = TermPalette(TerminalColors.Light)

@Composable
fun palette(choice: TerminalColours): TermPalette =
    if (choice.isDark(Nyx.colors.isDark)) DarkTerminal else LightTerminal
