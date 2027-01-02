package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** Near black with the signal colours of a screen in a dark room, and a pink accent that none of them has. */
val RadarPalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFF0B100E),
        card = Color(0xFF151C19),
        sunken = Color(0xFF1F2824),
        line = Color(0xFF323D38),
        ink = Color(0xFFEAF2ED),
        muted = Color(0xFF98A69F),
        accent = Color(0xFFF583E8),
        onAccent = Color(0xFF2B0427),
        tint = Color(0xFF471A42),
        onTint = Color(0xFFFFC4F6),
        said = Color(0xFF212B26),
        good = Color(0xFFAFD4B4),
        busy = Color(0xFFF5D93A),
        running = Color(0xFF33CF58),
        bad = Color(0xFFF4473C),
        seatA = Color(0xFFFF8A80),
        seatB = Color(0xFF55CFC9),
        isDark = true,
        goodSoft = Color(0xFF2C3B30),
        busySoft = Color(0xFF40390F),
        runningSoft = Color(0xFF0E371A),
        badSoft = Color(0xFF390C0A),
        addedLine = Color(0xFF12331B),
        removedLine = Color(0xFF360F0D),
        scrim = Color(0xB3000000),
    ),
    terminal = TerminalColors(
        background = Color(0xFF080C0A),
        foreground = Color(0xFFE4EDE7),
        selection = Color(0xFF3D2A3B),
        cursor = Color(0xFFF583E8),
        edge = Color(0xFF1F2824),
        ansi = listOf(
            Color(0xFF2C3832), Color(0xFFF4584D), Color(0xFF35C05A), Color(0xFFF2D43A),
            Color(0xFF6BA8F0), Color(0xFFE07AD6), Color(0xFF55CFC9), Color(0xFFC6D1CA),
            Color(0xFF93A29A), Color(0xFFFF8A80), Color(0xFF7FE096), Color(0xFFFFE97A),
            Color(0xFF9CC7FF), Color(0xFFF9A8F0), Color(0xFF8EEBE5), Color(0xFFFFFFFF),
        ),
        isDark = true,
    ),
)
