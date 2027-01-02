package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** The foil of a ticket on a dark hibiscus ground: lavender for what waits, and the states in the colours that it turns to in the light. */
val FoilPalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFF140A10),
        card = Color(0xFF21121A),
        sunken = Color(0xFF2E1B25),
        line = Color(0xFF3A2430),
        ink = Color(0xFFF6ECEF),
        muted = Color(0xFFB39AA4),
        accent = Color(0xFFC9A2FF),
        onAccent = Color(0xFF16071C),
        tint = Color(0xFF33203F),
        onTint = Color(0xFFE3CCFF),
        said = Color(0xFF301D27),
        good = Color(0xFF8ED6B0),
        busy = Color(0xFFF1C27D),
        running = Color(0xFF8FB7FF),
        bad = Color(0xFFFF7A7A),
        seatA = Color(0xFFF1C27D),
        seatB = Color(0xFF8ED6B0),
        isDark = true,
        goodSoft = Color(0xFF312F30),
        busySoft = Color(0xFF402C29),
        runningSoft = Color(0xFF322B3C),
        badSoft = Color(0xFF422228),
        addedLine = Color(0xFF262928),
        removedLine = Color(0xFF3A1C21),
        scrim = Color(0xB3080306),
    ),
    terminal = TerminalColors(
        background = Color(0xFF0E060B),
        foreground = Color(0xFFF6ECEF),
        selection = Color(0xFF43294F),
        cursor = Color(0xFFC9A2FF),
        edge = Color(0xFF2D1A25),
        ansi = listOf(
            Color(0xFF412B37), Color(0xFFFF7A7A), Color(0xFF8ED6B0), Color(0xFFF1C27D),
            Color(0xFF8FB7FF), Color(0xFFDDA0F0), Color(0xFF86D3DC), Color(0xFFD6C5CC),
            Color(0xFFA68D98), Color(0xFFFF9F9F), Color(0xFFAEE8C8), Color(0xFFFFD9A3),
            Color(0xFFB3CEFF), Color(0xFFEBC0FA), Color(0xFFABE8EE), Color(0xFFFFF8FA),
        ),
        isDark = true,
    ),
)
