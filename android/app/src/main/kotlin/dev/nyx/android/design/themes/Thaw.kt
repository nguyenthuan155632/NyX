package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** Colour is temperature here: hot is what waits, warm is at work, lukewarm runs, and what is finished is frozen. */
val ThawPalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFF0F141A),
        card = Color(0xFF161D26),
        sunken = Color(0xFF1F2834),
        line = Color(0xFF283443),
        ink = Color(0xFFEEF3F8),
        muted = Color(0xFF93A3B5),
        accent = Color(0xFFFF6B3D),
        onAccent = Color(0xFF250B02),
        tint = Color(0xFF283443),
        onTint = Color(0xFFEEF3F8),
        said = Color(0xFF212B37),
        good = Color(0xFF9BD3F5),
        busy = Color(0xFFF2B24A),
        running = Color(0xFFC9C2A0),
        bad = Color(0xFFFF8A9A),
        seatA = Color(0xFFFF8474),
        seatB = Color(0xFF8ECFB4),
        isDark = true,
        goodSoft = Color(0xFF2A3845),
        busySoft = Color(0xFF37332B),
        runningSoft = Color(0xFF313638),
        badSoft = Color(0xFF392D37),
        addedLine = Color(0xFF24313B),
        removedLine = Color(0xFF35272E),
        scrim = Color(0xB304070A),
    ),
    terminal = TerminalColors(
        background = Color(0xFF0A0E13),
        foreground = Color(0xFFEEF3F8),
        selection = Color(0xFF2C4156),
        cursor = Color(0xFFFF6B3D),
        edge = Color(0xFF222C39),
        ansi = listOf(
            Color(0xFF33414F), Color(0xFFFF8474), Color(0xFF8ECFB4), Color(0xFFF2B24A),
            Color(0xFF7FB4EA), Color(0xFFC6A6DC), Color(0xFF9BD3F5), Color(0xFFC6D1DC),
            Color(0xFF8B9BAD), Color(0xFFFFAA9E), Color(0xFFB2E4CF), Color(0xFFFFD088),
            Color(0xFFA9CFF7), Color(0xFFDDC5EE), Color(0xFFC4E6FB), Color(0xFFFFFFFF),
        ),
        isDark = true,
    ),
)
