package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** Dusk, when one shift hands over to the next: a violet ground, and the last of the sun for what waits. */
val ShiftPalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFF2A1A30),
        card = Color(0xFF36243D),
        sunken = Color(0xFF422E4A),
        line = Color(0xFF4E3957),
        ink = Color(0xFFF4F1F6),
        muted = Color(0xFFC0AFC6),
        accent = Color(0xFFFF9E6B),
        onAccent = Color(0xFF1B1020),
        tint = Color(0xFF4E3957),
        onTint = Color(0xFFF4F1F6),
        said = Color(0xFF44314D),
        good = Color(0xFFA7DCC0),
        busy = Color(0xFFF4D58A),
        running = Color(0xFFA9C6F5),
        bad = Color(0xFFFF8FA3),
        seatA = Color(0xFFF4D58A),
        seatB = Color(0xFF9EDBE0),
        isDark = true,
        goodSoft = Color(0xFF474051),
        busySoft = Color(0xFF523F49),
        runningSoft = Color(0xFF473C59),
        badSoft = Color(0xFF54344C),
        addedLine = Color(0xFF3D3746),
        removedLine = Color(0xFF4C2D42),
        scrim = Color(0xB3110814),
    ),
    terminal = TerminalColors(
        background = Color(0xFF211326),
        foreground = Color(0xFFF4F1F6),
        selection = Color(0xFF573C5F),
        cursor = Color(0xFFFF9E6B),
        edge = Color(0xFF41304A),
        ansi = listOf(
            Color(0xFF523E5B), Color(0xFFFF8FA3), Color(0xFFA7DCC0), Color(0xFFF4D58A),
            Color(0xFFA9C6F5), Color(0xFFDDB0EE), Color(0xFF9EDBE0), Color(0xFFD8CCDD),
            Color(0xFFB3A1BA), Color(0xFFFFB3C0), Color(0xFFC5ECD6), Color(0xFFFBE6B3),
            Color(0xFFC8DBFA), Color(0xFFEDCFF7), Color(0xFFC2ECEF), Color(0xFFFFFFFF),
        ),
        isDark = true,
    ),
)
