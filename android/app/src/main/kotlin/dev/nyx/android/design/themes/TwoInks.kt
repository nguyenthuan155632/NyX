package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** A linocut: paper, black and one fluorescent ink, with no tints between them. Only what waits and what went wrong have a colour. */
val TwoInksPalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFFF4F7FA),
        card = Color(0xFFFFFFFF),
        sunken = Color(0xFFE7ECF0),
        line = Color(0xFF0B0B0B),
        ink = Color(0xFF0B0B0B),
        muted = Color(0xFF5A5A5A),
        accent = Color(0xFFE12958),
        onAccent = Color(0xFF050505),
        tint = Color(0xFFD9DEE3),
        onTint = Color(0xFF0B0B0B),
        said = Color(0xFFE3E8ED),
        good = Color(0xFF0B0B0B),
        busy = Color(0xFF0B0B0B),
        running = Color(0xFF0B0B0B),
        bad = Color(0xFFD0124A),
        seatA = Color(0xFFB8103F),
        seatB = Color(0xFF2C5141),
        isDark = false,
        goodSoft = Color(0xFFE0E5EA),
        busySoft = Color(0xFFE0E5EA),
        runningSoft = Color(0xFFE0E5EA),
        badSoft = Color(0xFFE9EDF1),
        addedLine = Color(0xFFE4E8EC),
        removedLine = Color(0xFFFDE8ED),
        scrim = Color(0x8C0B0B0B),
    ),
    terminal = TerminalColors(
        background = Color(0xFFFBFCFD),
        foreground = Color(0xFF0B0B0B),
        selection = Color(0xFFFFC9D5),
        cursor = Color(0xFFE12958),
        edge = Color(0xFF0B0B0B),
        ansi = listOf(
            Color(0xFF0B0B0B), Color(0xFFB8103F), Color(0xFF2C5141), Color(0xFF5F4E1E),
            Color(0xFF2E4560), Color(0xFF86204F), Color(0xFF2B5058), Color(0xFF5A5A5A),
            Color(0xFF666666), Color(0xFFD0124A), Color(0xFF3D6654), Color(0xFF745F28),
            Color(0xFF42597A), Color(0xFFA02D61), Color(0xFF3C6670), Color(0xFF000000),
        ),
        isDark = false,
    ),
)
