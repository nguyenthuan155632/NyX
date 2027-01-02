package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** A blackboard with the teams on it, in chalk. The chalks are warm ones: there is no blue and no green among the states. */
val TeamsPalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFF1F2623),
        card = Color(0xFF28302C),
        sunken = Color(0xFF323A36),
        line = Color(0xFF3B4540),
        ink = Color(0xFFF1EDE4),
        muted = Color(0xFFA9A79C),
        accent = Color(0xFFF2A58E),
        onAccent = Color(0xFF2A1610),
        tint = Color(0xFF3B4540),
        onTint = Color(0xFFF1EDE4),
        said = Color(0xFF333D38),
        good = Color(0xFFD9D2BF),
        busy = Color(0xFFF0D584),
        running = Color(0xFFF1EDE4),
        bad = Color(0xFFFF9C8A),
        seatA = Color(0xFFF59683),
        seatB = Color(0xFFF0D584),
        isDark = true,
        goodSoft = Color(0xFF434842),
        busySoft = Color(0xFF4A4433),
        runningSoft = Color(0xFF464C48),
        badSoft = Color(0xFF48403A),
        addedLine = Color(0xFF3B3A34),
        removedLine = Color(0xFF433933),
        scrim = Color(0xB30A0E0C),
    ),
    terminal = TerminalColors(
        background = Color(0xFF181E1B),
        foreground = Color(0xFFF1EDE4),
        selection = Color(0xFF4A4038),
        cursor = Color(0xFFF2A58E),
        edge = Color(0xFF323B36),
        ansi = listOf(
            Color(0xFF3F4A45), Color(0xFFF59683), Color(0xFFA9C7A2), Color(0xFFF0D584),
            Color(0xFF9DB6CC), Color(0xFFD6AEC0), Color(0xFF9CC4BD), Color(0xFFD2CEC3),
            Color(0xFFABAA9F), Color(0xFFFFB5A6), Color(0xFFC3DBBC), Color(0xFFF8E5A8),
            Color(0xFFB9CDDF), Color(0xFFE6C8D5), Color(0xFFB9DAD4), Color(0xFFFFFCF4),
        ),
        isDark = true,
    ),
)
