package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** Washed cotton in the open air: a pale green ground, ink blue text, a red peg for what waits. */
val ClotheslinePalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFFDCE3D6),
        card = Color(0xFFEEF2EA),
        sunken = Color(0xFFCBD5C6),
        line = Color(0xFFAEBBAA),
        ink = Color(0xFF1F2A3A),
        muted = Color(0xFF505C65),
        accent = Color(0xFFC3222B),
        onAccent = Color(0xFFFFFFFF),
        tint = Color(0xFFFADFD9),
        onTint = Color(0xFF7C1019),
        said = Color(0xFFD0D9DC),
        good = Color(0xFF2C6A5C),
        busy = Color(0xFF73510F),
        running = Color(0xFF294970),
        bad = Color(0xFF4F2039),
        seatA = Color(0xFFA82A33),
        seatB = Color(0xFF2A6266),
        isDark = false,
        goodSoft = Color(0xFFCDE4DA),
        busySoft = Color(0xFFF4E6BD),
        runningSoft = Color(0xFFCFDCEA),
        badSoft = Color(0xFFE3CFDA),
        addedLine = Color(0xFFCFE5D6),
        removedLine = Color(0xFFEAD6DF),
        scrim = Color(0x801F2A3A),
    ),
    terminal = TerminalColors(
        background = Color(0xFFF3F6EF),
        foreground = Color(0xFF1F2A3A),
        selection = Color(0xFFF0CFC8),
        cursor = Color(0xFFC3222B),
        edge = Color(0xFFAEBBAA),
        ansi = listOf(
            Color(0xFF1F2A3A), Color(0xFFA82A33), Color(0xFF356440), Color(0xFF74510C),
            Color(0xFF34557C), Color(0xFF713F66), Color(0xFF2A6266), Color(0xFF5B6770),
            Color(0xFF515D66), Color(0xFFBE3A40), Color(0xFF477550), Color(0xFF85601A),
            Color(0xFF446890), Color(0xFF864F79), Color(0xFF39747A), Color(0xFF121A26),
        ),
        isDark = false,
    ),
)
