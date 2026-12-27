package dev.nyx.android.diff

import androidx.compose.runtime.Composable
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.ui.graphics.Color
import dev.nyx.android.design.Nyx

/** The colours of code, and the soft grounds of what is good, busy, running or bad. */
@Immutable
data class DiffColors(
    val added: Color,
    val removed: Color,
    val keyword: Color,
    val call: Color,
    val text: Color,
    val number: Color,
    val comment: Color,
    val softGood: Color,
    val softBusy: Color,
    val softRunning: Color,
    val softBad: Color,
    val scrim: Color,
) {
    fun of(token: Token): Color = when (token) {
        Token.Keyword -> keyword
        Token.Call -> call
        Token.Text -> text
        Token.Number -> number
        Token.Comment -> comment
    }
}

private val Light = DiffColors(
    added = Color(0xFFE3EBD5),
    removed = Color(0xFFF7DFD9),
    keyword = Color(0xFF84467C),
    call = Color(0xFF2F5F8F),
    text = Color(0xFF4A682D),
    number = Color(0xFF7D560D),
    comment = Color(0xFF6B6157),
    softGood = Color(0xFFE4EAD8),
    softBusy = Color(0xFFF5E7C8),
    softRunning = Color(0xFFE1E8EE),
    softBad = Color(0xFFF6DEDA),
    scrim = Color(0x6B2B2622),
)

private val Dark = DiffColors(
    added = Color(0xFF28311F),
    removed = Color(0xFF3C2622),
    keyword = Color(0xFFC79BC0),
    call = Color(0xFF8FB0D2),
    text = Color(0xFFA3BC82),
    number = Color(0xFFDDB56A),
    comment = Color(0xFFA2978A),
    softGood = Color(0xFF2F3826),
    softBusy = Color(0xFF40331B),
    softRunning = Color(0xFF28323D),
    softBad = Color(0xFF472824),
    scrim = Color(0x8C000000),
)

/** What a program printed stands on the ground of a terminal, which is dark in both themes. */
object PrintedColors {
    val ground = Color(0xFF171411)
    val ink = Color(0xFFE9E0D3)
    val muted = Color(0xFFA2978A)
    val error = Color(0xFFE27D6C)
}

val diffColors: DiffColors
    @Composable @ReadOnlyComposable get() = if (Nyx.colors.isDark) Dark else Light
