package dev.nyx.android.terminal

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.Density
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Glyphs
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

/** An outlined button on the background of the terminal, which may be dark in a light app. */
@Composable
fun TerminalButton(text: String, palette: TermPalette, onClick: () -> Unit) {
    val shape = RoundedCornerShape(26.dp)
    Box(
        Modifier
            .heightIn(min = 52.dp)
            .clip(shape)
            .border(1.dp, palette.faint, shape)
            .clickable(role = Role.Button, onClick = onClick)
            .padding(horizontal = 20.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, style = NyxType.button, color = palette.text) }
}

/** Keys and chips share the width of the screen, so they grow with the font size only as far as they fit. */
@Composable
fun FittingText(content: @Composable () -> Unit) {
    val density = LocalDensity.current
    CompositionLocalProvider(
        LocalDensity provides Density(density.density, density.fontScale.coerceAtMost(1.25f)),
        content = content,
    )
}

/** The text size while two fingers change it, and how many columns the pane will have. */
@Composable
fun SizeIndicator(size: Float, columns: Int, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    Row(
        modifier
            .height(44.dp)
            .background(colors.card, CircleShape)
            .border(1.dp, colors.line, CircleShape)
            .padding(horizontal = 19.dp),
        horizontalArrangement = Arrangement.spacedBy(10.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        GlyphIcon(Glyphs.Letters, 20.dp, colors.onTint)
        Text(TextSizes.label(size), style = TerminalType.indicator)
        Text("$columns columns", style = TerminalType.note, color = colors.muted)
    }
}

/** Leads back to the newest output. Shown while the terminal is scrolled up. */
@Composable
fun ToBottomButton(onClick: () -> Unit, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    Box(
        modifier
            .size(48.dp)
            .clip(CircleShape)
            .background(colors.card)
            .border(1.dp, colors.line, CircleShape)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = "Jump to the bottom" },
        contentAlignment = Alignment.Center,
    ) { GlyphIcon(Glyphs.ToBottom, 22.dp, colors.ink) }
}
