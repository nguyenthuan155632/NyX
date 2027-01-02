package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** A river bed at low water: greys, and one warm spot for what waits. A problem has a paler form of it. */
val LowWaterPalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFF17191B),
        card = Color(0xFF222527),
        sunken = Color(0xFF2B2E31),
        line = Color(0xFF34383B),
        ink = Color(0xFFE9EAEA),
        muted = Color(0xFF9B9FA2),
        accent = Color(0xFFE8915A),
        onAccent = Color(0xFF24110A),
        tint = Color(0xFF34383B),
        onTint = Color(0xFFE9EAEA),
        said = Color(0xFF2D3033),
        good = Color(0xFF9B9FA2),
        busy = Color(0xFFC9CDD0),
        running = Color(0xFF9B9FA2),
        bad = Color(0xFFF0A77C),
        seatA = Color(0xFFE5937B),
        seatB = Color(0xFFCFC096),
        isDark = true,
        goodSoft = Color(0xFF313436),
        busySoft = Color(0xFF36393B),
        runningSoft = Color(0xFF313436),
        badSoft = Color(0xFF3B3531),
        addedLine = Color(0xFF2B2D2F),
        removedLine = Color(0xFF3A302B),
        scrim = Color(0xB3060708),
    ),
    terminal = TerminalColors(
        background = Color(0xFF111315),
        foreground = Color(0xFFE9EAEA),
        selection = Color(0xFF3F3731),
        cursor = Color(0xFFE8915A),
        edge = Color(0xFF2B2F31),
        ansi = listOf(
            Color(0xFF3A3E41), Color(0xFFE5937B), Color(0xFF9DB3A1), Color(0xFFCFC096),
            Color(0xFF98AABA), Color(0xFFB3A4B3), Color(0xFF98B1B2), Color(0xFFC9CDD0),
            Color(0xFF999DA0), Color(0xFFF2B09C), Color(0xFFB8CBBB), Color(0xFFE2D6B3),
            Color(0xFFB5C4D1), Color(0xFFCABDCA), Color(0xFFB5CACB), Color(0xFFFFFFFF),
        ),
        isDark = true,
    ),
)
