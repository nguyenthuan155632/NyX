package dev.nyx.android.design

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color

/**
 * The colours of a terminal, apart from those of the app: a terminal is dark by default, in the light theme too,
 * and the user can choose. [ansi] has the sixteen colours in the order of their numbers, the bright ones from 8.
 */
@Immutable
data class TerminalColors(
    val background: Color,
    val foreground: Color,
    val selection: Color,
    val cursor: Color,
    /** The edge of a card or a swatch on the terminal background. */
    val edge: Color,
    val ansi: List<Color>,
    val isDark: Boolean,
) {
    init {
        require(ansi.size == 16) { "A terminal has 16 colours, not ${ansi.size}" }
    }

    /** In the dark set for backgrounds only: it has too little contrast for text. */
    val black: Color get() = ansi[0]
    val red: Color get() = ansi[1]
    val green: Color get() = ansi[2]
    val yellow: Color get() = ansi[3]
    val blue: Color get() = ansi[4]
    val magenta: Color get() = ansi[5]
    val cyan: Color get() = ansi[6]
    val white: Color get() = ansi[7]
    val brightBlack: Color get() = ansi[8]
    val brightRed: Color get() = ansi[9]
    val brightGreen: Color get() = ansi[10]
    val brightYellow: Color get() = ansi[11]
    val brightBlue: Color get() = ansi[12]
    val brightMagenta: Color get() = ansi[13]
    val brightCyan: Color get() = ansi[14]
    val brightWhite: Color get() = ansi[15]

    companion object {
        val Dark = TerminalColors(
            background = Color(0xFF171411),
            foreground = Color(0xFFE9E0D3),
            selection = Color(0xFF5A3A2B),
            cursor = Color(0xFFE2906C),
            edge = Color(0xFF332D27),
            ansi = listOf(
                Color(0xFF4A433B), Color(0xFFE27D6C), Color(0xFFA3BC82), Color(0xFFDDB56A),
                Color(0xFF8FB0D2), Color(0xFFC79BC0), Color(0xFF86BDB4), Color(0xFFD8CFC2),
                Color(0xFFA2978A), Color(0xFFF09C8C), Color(0xFFBBD29B), Color(0xFFEDCB88),
                Color(0xFFABC8E6), Color(0xFFDBB5D4), Color(0xFFA3D4CB), Color(0xFFFAF4EA),
            ),
            isDark = true,
        )

        val Light = TerminalColors(
            background = Color(0xFFFCF9F2),
            foreground = Color(0xFF332D28),
            selection = Color(0xFFF3D3C3),
            cursor = Color(0xFFA94A2A),
            edge = Color(0xFFE2DACB),
            ansi = listOf(
                Color(0xFF332D28), Color(0xFFA8352B), Color(0xFF4A682D), Color(0xFF7D560D),
                Color(0xFF2F5F8F), Color(0xFF84467C), Color(0xFF22655F), Color(0xFF766B5E),
                Color(0xFF6B6157), Color(0xFFB93E32), Color(0xFF547430), Color(0xFF8A6012),
                Color(0xFF3A6FA3), Color(0xFF965589), Color(0xFF2B756E), Color(0xFF1F1A17),
            ),
            isDark = false,
        )

        /** The set that goes with a theme, for a terminal that follows it. */
        fun of(dark: Boolean): TerminalColors = if (dark) Dark else Light
    }
}
