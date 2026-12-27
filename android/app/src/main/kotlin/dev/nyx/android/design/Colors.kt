package dev.nyx.android.design

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color

/** The colour tokens. Screens name a token, never a colour. */
@Immutable
data class NyxColors(
    val background: Color,
    val card: Color,
    /** A recessed area: the picture on the pairing screens, a cell of a layout miniature, a disabled button. */
    val sunken: Color,
    val line: Color,
    val ink: Color,
    val muted: Color,
    val accent: Color,
    val onAccent: Color,
    /** The soft form of the accent: a secondary button, the selected destination. */
    val tint: Color,
    val onTint: Color,
    val good: Color,
    val busy: Color,
    val running: Color,
    val bad: Color,
    val isDark: Boolean,
)

val LightColors = NyxColors(
    background = Color(0xFFF8F4EC),
    card = Color(0xFFFFFDF8),
    sunken = Color(0xFFF0EADF),
    line = Color(0xFFE2DACB),
    ink = Color(0xFF2B2622),
    muted = Color(0xFF6A6058),
    accent = Color(0xFFA94A2A),
    onAccent = Color(0xFFFFFFFF),
    tint = Color(0xFFF6E1D6),
    onTint = Color(0xFF7E3218),
    good = Color(0xFF4C6638),
    busy = Color(0xFF7F5510),
    running = Color(0xFF456079),
    bad = Color(0xFF9E322B),
    isDark = false,
)

val DarkColors = NyxColors(
    background = Color(0xFF1C1916),
    card = Color(0xFF26221E),
    sunken = Color(0xFF302B26),
    line = Color(0xFF3F3932),
    ink = Color(0xFFF1EADF),
    muted = Color(0xFFB5AA9C),
    accent = Color(0xFFE2906C),
    onAccent = Color(0xFF2A140A),
    tint = Color(0xFF4A2C1F),
    onTint = Color(0xFFF6C4AC),
    good = Color(0xFFA9C08D),
    busy = Color(0xFFE0B565),
    running = Color(0xFF9DB5D0),
    bad = Color(0xFFEC9A8E),
    isDark = true,
)

/** The camera view is dark in both themes. */
object ViewfinderColors {
    val frame = Color(0xFF2D2823)
    val ink = Color(0xFFF1EADF)
    val muted = Color(0xFFB5AA9C)
    val corners = Color(0xFFE2906C)
}
