package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** The colours of NyX on the Mac. Its terminal is the one the Mac starts with, but for the grey, which is lighter here: comments in a diff have it. */
val MacPalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFF0A0E1C),
        card = Color(0xFF121830),
        sunken = Color(0xFF1C2233),
        line = Color(0xFF26324F),
        ink = Color(0xFFDDE3F0),
        muted = Color(0xFF8E98B0),
        accent = Color(0xFF6FE3B6),
        onAccent = Color(0xFF06231A),
        tint = Color(0xFF163A33),
        onTint = Color(0xFF93F0CB),
        said = Color(0xFF1E2843),
        good = Color(0xFF7FE3E0),
        busy = Color(0xFFFFC46B),
        running = Color(0xFF7FB0FF),
        bad = Color(0xFFFF8B7A),
        seatA = Color(0xFFFF8B7A),
        seatB = Color(0xFF7FE3E0),
        isDark = true,
        goodSoft = Color(0xFF22364A),
        busySoft = Color(0xFF363239),
        runningSoft = Color(0xFF222F4F),
        badSoft = Color(0xFF36293B),
        addedLine = Color(0xFF1C2E39),
        removedLine = Color(0xFF31222B),
        scrim = Color(0xB304060E),
    ),
    terminal = TerminalColors(
        background = Color(0xFF0A0E1C),
        foreground = Color(0xFFDDE3F0),
        selection = Color(0xFF26324F),
        cursor = Color(0xFF6FE3B6),
        edge = Color(0xFF1C2233),
        ansi = listOf(
            Color(0xFF1C2233), Color(0xFFFF8B7A), Color(0xFF6FE3B6), Color(0xFFFFC46B),
            Color(0xFF7FB0FF), Color(0xFFD9A6FF), Color(0xFF7FE3E0), Color(0xFFC5CCDB),
            Color(0xFF8A93A8), Color(0xFFFFA99C), Color(0xFF93F0CB), Color(0xFFFFD591),
            Color(0xFFA8C9FF), Color(0xFFE7C4FF), Color(0xFFA6F0EE), Color(0xFFECEFF8),
        ),
        isDark = true,
    ),
)
