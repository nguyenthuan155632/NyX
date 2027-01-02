package dev.nyx.android.design

import androidx.compose.runtime.Immutable
import androidx.compose.ui.graphics.Color

/**
 * The colour tokens. Screens name a token, never a colour.
 *
 * The design boards call some of them by other names; the second half of the class has those names. One name
 * means two things: what the board calls "Tint" is [sunken] here, and [tint] is what it calls "Accent, soft".
 */
@Immutable
data class NyxColors(
    /** Every screen. */
    val background: Color,
    /** Cards, sheets, keys, fields. */
    val card: Color,
    /** A recessed area: the key row, the track of a choice, a cell of a layout miniature, a disabled button. */
    val sunken: Color,
    /** Dividers and the edges of cards. */
    val line: Color,
    val ink: Color,
    /** Paths, times, outlines. */
    val muted: Color,
    /** An agent that waits, the main button. */
    val accent: Color,
    val onAccent: Color,
    /** The soft form of the accent: a secondary button, the selected destination. */
    val tint: Color,
    val onTint: Color,
    /** Behind what the person said: the accent, as thin as it gets, and in the dark a plain grey. */
    val said: Color,
    /** Finished, added. */
    val good: Color,
    /** An agent at work, a finding of medium weight. */
    val busy: Color,
    /** A command that runs, a finding of low weight. */
    val running: Color,
    /** Errors, removed, a finding of high weight. */
    val bad: Color,
    /** What one seat of a Council says and holds, and what the other does: a line, a bar, a name. */
    val seatA: Color,
    val seatB: Color,
    val isDark: Boolean,
    // The soft forms: the fill of a chip, a tag or a banner whose text has the strong colour.
    val goodSoft: Color,
    val busySoft: Color,
    val runningSoft: Color,
    val badSoft: Color,
    /** The background of an added and of a removed line of a diff. */
    val addedLine: Color,
    val removedLine: Color,
    /** Over the screen, behind a sheet. */
    val scrim: Color,
) {
    // The names on the boards.
    val accentSoft: Color get() = tint
    val onAccentSoft: Color get() = onTint
    val finished: Color get() = good
    val finishedSoft: Color get() = goodSoft
    val working: Color get() = busy
    val workingSoft: Color get() = busySoft
    val problem: Color get() = bad
    val problemSoft: Color get() = badSoft
}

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
    said = Color(0xFFF7E6DB),
    good = Color(0xFF4C6638),
    busy = Color(0xFF7F5510),
    running = Color(0xFF456079),
    bad = Color(0xFF9E322B),
    seatA = Color(0xFFA8472A),
    seatB = Color(0xFF0B6B58),
    isDark = false,
    goodSoft = Color(0xFFE4EAD8),
    busySoft = Color(0xFFF5E7C8),
    runningSoft = Color(0xFFE1E8EE),
    badSoft = Color(0xFFF6DEDA),
    addedLine = Color(0xFFE3EBD5),
    removedLine = Color(0xFFF7DFD9),
    scrim = Color(0xFF2B2622).copy(alpha = 0.42f),
)

val DarkColors = NyxColors(
    background = Color(0xFF141414),
    card = Color(0xFF212121),
    sunken = Color(0xFF2B2B2B),
    line = Color(0xFF3A3A3A),
    ink = Color(0xFFFFFFFF),
    muted = Color(0xFFA6A6A6),
    accent = Color(0xFFE2906C),
    onAccent = Color(0xFF2A140A),
    tint = Color(0xFF4A2C1F),
    onTint = Color(0xFFF6C4AC),
    said = Color(0xFF2A2A2A),
    good = Color(0xFFA9C08D),
    busy = Color(0xFFE0B565),
    running = Color(0xFF9DB5D0),
    bad = Color(0xFFEC9A8E),
    seatA = Color(0xFFF2A184),
    seatB = Color(0xFF4FD1B0),
    isDark = true,
    goodSoft = Color(0xFF2F3826),
    busySoft = Color(0xFF40331B),
    runningSoft = Color(0xFF28323D),
    badSoft = Color(0xFF472824),
    addedLine = Color(0xFF28311F),
    removedLine = Color(0xFF3C2622),
    scrim = Color(0xFF000000).copy(alpha = 0.55f),
)

/** Behind a picture that has the screen for itself, dark in both themes as well. */
object PictureColors {
    val ground = Color(0xFF0B0B0B)
    val frame = Color(0xFF2B2B2B)
    val ink = Color(0xFFFFFFFF)
    val muted = Color(0xFFA6A6A6)
    val accent = Color(0xFFF6C4AC)
}

/** The camera view is dark in both themes. */
object ViewfinderColors {
    val frame = Color(0xFF2B2B2B)
    val ink = Color(0xFFFFFFFF)
    val muted = Color(0xFFA6A6A6)
    val corners = Color(0xFFE2906C)
}
