package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** The grey floor of a warehouse. The states stand on plates in full colour, dark letters on them. */
val AislePalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFFD9D8D3),
        card = Color(0xFFEAE9E5),
        sunken = Color(0xFFC6C5BF),
        line = Color(0xFFA3A29B),
        ink = Color(0xFF121417),
        muted = Color(0xFF4C4E50),
        accent = Color(0xFF1F5FBF),
        onAccent = Color(0xFFFFFFFF),
        tint = Color(0xFFD6E3F7),
        onTint = Color(0xFF0E3672),
        said = Color(0xFFCBD3DE),
        good = Color(0xFF0A683A),
        busy = Color(0xFF614400),
        running = Color(0xFF1A1D21),
        bad = Color(0xFF720A13),
        seatA = Color(0xFFA8141D),
        seatB = Color(0xFF0A6638),
        isDark = false,
        goodSoft = Color(0xFF93E3B2),
        busySoft = Color(0xFFFFCB05),
        runningSoft = Color(0xFFFFFFFF),
        badSoft = Color(0xFFFF9A90),
        addedLine = Color(0xFFBFE3C8),
        removedLine = Color(0xFFF3C6C1),
        scrim = Color(0x8C121417),
    ),
    terminal = TerminalColors(
        background = Color(0xFFEFEEEA),
        foreground = Color(0xFF121417),
        selection = Color(0xFFBFD2F0),
        cursor = Color(0xFF1F5FBF),
        edge = Color(0xFFA3A29B),
        ansi = listOf(
            Color(0xFF121417), Color(0xFFA8141D), Color(0xFF0A6638), Color(0xFF6A4B00),
            Color(0xFF1A54AB), Color(0xFF7A2C86), Color(0xFF0B6070), Color(0xFF5A5C5E),
            Color(0xFF55585A), Color(0xFFBF1E27), Color(0xFF127543), Color(0xFF7D5A00),
            Color(0xFF2A68C6), Color(0xFF923D9E), Color(0xFF14707F), Color(0xFF000000),
        ),
        isDark = false,
    ),
)
