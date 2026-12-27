package dev.nyx.android.diff

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import dev.nyx.android.design.Glyph
import dev.nyx.android.design.GlyphIcon
import dev.nyx.android.design.Nyx
import dev.nyx.android.design.NyxType

/** The heights of a button: beside other things, alone, and the main one of a page. */
enum class PillSize(val height: Dp, val style: TextStyle) {
    Small(48.dp, DiffType.buttonSmall),
    Medium(52.dp, NyxType.button),
    Large(56.dp, DiffType.buttonLarge),
}

enum class PillLook { Primary, Tinted, Outlined, Quiet }

private class PillColors(val fill: Color, val text: Color, val border: Color = Color.Transparent)

@Composable
private fun PillLook.colors(enabled: Boolean): PillColors {
    val c = Nyx.colors
    if (!enabled) return PillColors(c.sunken, c.muted)
    return when (this) {
        PillLook.Primary -> PillColors(c.accent, c.onAccent)
        PillLook.Tinted -> PillColors(c.tint, c.onTint)
        PillLook.Outlined -> PillColors(Color.Transparent, c.ink, c.muted)
        PillLook.Quiet -> PillColors(c.sunken, c.ink)
    }
}

@Composable
fun Pill(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    look: PillLook = PillLook.Primary,
    size: PillSize = PillSize.Medium,
    enabled: Boolean = true,
    glyph: Glyph? = null,
    padding: Dp = 20.dp,
) {
    val colors = look.colors(enabled)
    val shape = RoundedCornerShape(size.height / 2)
    Row(
        modifier
            .heightIn(min = size.height)
            .clip(shape)
            .background(colors.fill)
            .border(1.dp, colors.border, shape)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .padding(PaddingValues(horizontal = padding, vertical = 6.dp)),
        horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        if (glyph != null) GlyphIcon(glyph, 20.dp, colors.text)
        Text(text, style = size.style, color = colors.text, textAlign = TextAlign.Center)
    }
}

@Composable
fun RoundButton(
    glyph: Glyph,
    description: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    size: Dp = 48.dp,
    icon: Dp = 23.dp,
    fill: Color = Color.Transparent,
    color: Color = Nyx.colors.ink,
    enabled: Boolean = true,
) {
    Box(
        modifier
            .size(size)
            .clip(CircleShape)
            .background(fill)
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) { GlyphIcon(glyph, icon, color) }
}

/** A word on a soft ground, such as how bad a finding is. */
@Composable
fun Chip(text: String, ground: Color, color: Color, modifier: Modifier = Modifier) {
    Box(
        modifier
            .heightIn(min = 24.dp)
            .background(ground, RoundedCornerShape(8.dp))
            .padding(horizontal = 9.dp, vertical = 4.dp),
        contentAlignment = Alignment.Center,
    ) { Text(text, style = DiffType.chip, color = color, maxLines = 1) }
}

/** One of a few, in a row that scrolls when it is longer than the screen. */
@Composable
fun <T> FilterRow(options: List<Pair<T, String>>, selected: T, modifier: Modifier = Modifier, onSelect: (T) -> Unit) {
    val colors = Nyx.colors
    Row(
        modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 16.dp).selectableGroup(),
        horizontalArrangement = Arrangement.spacedBy(8.dp),
    ) {
        for ((value, label) in options) {
            val on = value == selected
            val shape = RoundedCornerShape(16.dp)
            Box(
                Modifier
                    .heightIn(min = 48.dp)
                    .clip(shape)
                    .background(if (on) colors.tint else Color.Transparent)
                    .border(1.dp, if (on) colors.tint else colors.line, shape)
                    .selectable(on, role = Role.Tab) { onSelect(value) }
                    .padding(horizontal = 14.dp),
                contentAlignment = Alignment.Center,
            ) { Text(label, style = NyxType.label, color = if (on) colors.onTint else colors.muted) }
        }
    }
}

/** Whether long lines wrap or scroll. */
@Composable
fun WrapSwitch(wrap: Boolean, onWrap: (Boolean) -> Unit, modifier: Modifier = Modifier) {
    val colors = Nyx.colors
    Row(
        modifier.background(colors.sunken, RoundedCornerShape(16.dp)).padding(4.dp).selectableGroup(),
    ) {
        for ((value, label) in listOf(true to "Wrap", false to "Scroll")) {
            val on = value == wrap
            val shape = RoundedCornerShape(12.dp)
            Box(
                Modifier
                    .heightIn(min = 40.dp)
                    .clip(shape)
                    .background(if (on) colors.card else Color.Transparent)
                    .border(1.dp, if (on) colors.line else Color.Transparent, shape)
                    .selectable(on, role = Role.RadioButton) { onWrap(value) }
                    .padding(horizontal = 16.dp),
                contentAlignment = Alignment.Center,
            ) { Text(label, style = NyxType.label, color = if (on) colors.ink else colors.muted) }
        }
    }
}
