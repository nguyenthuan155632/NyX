package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** One amber phosphor on black. What is brighter matters more, up to a problem, which is nearly white. */
val CandlePalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFF070503),
        card = Color(0xFF140D05),
        sunken = Color(0xFF23170A),
        line = Color(0xFF3A2810),
        ink = Color(0xFFFFC56B),
        muted = Color(0xFFA87935),
        accent = Color(0xFFFFB84D),
        onAccent = Color(0xFF1A0D00),
        tint = Color(0xFF3A2810),
        onTint = Color(0xFFFFC56B),
        said = Color(0xFF2B1D0C),
        good = Color(0xFFA87935),
        busy = Color(0xFFFFC56B),
        running = Color(0xFFA87935),
        bad = Color(0xFFFFF1D6),
        seatA = Color(0xFFF0884A),
        seatB = Color(0xFFD3C06A),
        isDark = true,
        goodSoft = Color(0xFF23180A),
        busySoft = Color(0xFF2C1F0F),
        runningSoft = Color(0xFF23180A),
        badSoft = Color(0xFF2C241A),
        addedLine = Color(0xFF1F160A),
        removedLine = Color(0xFF201D18),
        scrim = Color(0xB3000000),
    ),
    terminal = TerminalColors(
        background = Color(0xFF040201),
        foreground = Color(0xFFFFC56B),
        selection = Color(0xFF4A3210),
        cursor = Color(0xFFFFB84D),
        edge = Color(0xFF2A1C0A),
        ansi = listOf(
            Color(0xFF4A3415), Color(0xFFF0884A), Color(0xFFB5A046), Color(0xFFFFC247),
            Color(0xFFB58A55), Color(0xFFC98A5C), Color(0xFFB39C6C), Color(0xFFE0B070),
            Color(0xFFA87C3F), Color(0xFFFFAA78), Color(0xFFD3C06A), Color(0xFFFFDA85),
            Color(0xFFD2A873), Color(0xFFE5AB80), Color(0xFFD2BD8E), Color(0xFFFFF1D6),
        ),
        isDark = true,
    ),
)
