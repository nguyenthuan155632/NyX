package dev.nyx.android.design.themes

import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.NyxColors
import dev.nyx.android.design.NyxPalette
import dev.nyx.android.design.TerminalColors

/** A laundromat after midnight: teal dark, one orange lamp. Here a [NyxColors.bad] is the brightest thing there is, not a red one. */
val LastWashPalette = NyxPalette(
    colors = NyxColors(
        background = Color(0xFF0C1A1C),
        card = Color(0xFF13272A),
        sunken = Color(0xFF1B3438),
        line = Color(0xFF2C4A4F),
        ink = Color(0xFFD6F0EC),
        muted = Color(0xFF8FB3B0),
        accent = Color(0xFFFF8A3C),
        onAccent = Color(0xFF2A1200),
        tint = Color(0xFF43240F),
        onTint = Color(0xFFFFC59B),
        said = Color(0xFF1C383C),
        good = Color(0xFF5B9F9B),
        busy = Color(0xFF84E2D6),
        running = Color(0xFF2ABDB1),
        bad = Color(0xFFF7FFFE),
        seatA = Color(0xFFEC7F8E),
        seatB = Color(0xFF3FD0C4),
        isDark = true,
        goodSoft = Color(0xFF112E2D),
        busySoft = Color(0xFF1F4745),
        runningSoft = Color(0xFF0E3635),
        badSoft = Color(0xFF020708),
        addedLine = Color(0xFF0E302E),
        removedLine = Color(0xFF050C0D),
        scrim = Color(0xB3000809),
    ),
    terminal = TerminalColors(
        background = Color(0xFF081315),
        foreground = Color(0xFFD6F0EC),
        selection = Color(0xFF1F4A4D),
        cursor = Color(0xFFFF8A3C),
        edge = Color(0xFF1B3438),
        ansi = listOf(
            Color(0xFF29474B), Color(0xFFEC7F8E), Color(0xFF5FD3A0), Color(0xFFD8D585),
            Color(0xFF6FB3DA), Color(0xFFB7A5DC), Color(0xFF3FD0C4), Color(0xFFB5D3CF),
            Color(0xFF86A7A4), Color(0xFFFFA3AE), Color(0xFF8CEBBF), Color(0xFFEFECA6),
            Color(0xFF9BD0F0), Color(0xFFD2C4F2), Color(0xFF8FEFE2), Color(0xFFF7FFFE),
        ),
        isDark = true,
    ),
)
