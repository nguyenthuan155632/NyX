package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LocalContentColor
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp

enum class ButtonLook {
    /** The one main action of a screen. */
    Primary,
    Tinted,
    Outlined,

    /** On an accent coloured card. */
    OnAccent,
    OnAccentOutlined,

    /** Over the dark camera view. */
    OnViewfinder,
}

private class ButtonColors(val fill: Color, val text: Color, val border: Color = Color.Transparent)

@Composable
private fun ButtonLook.colors(enabled: Boolean): ButtonColors {
    val c = Nyx.colors
    if (!enabled && this != ButtonLook.OnAccent) return ButtonColors(c.sunken, c.muted)
    return when (this) {
        ButtonLook.Primary -> ButtonColors(c.accent, c.onAccent)
        ButtonLook.Tinted -> ButtonColors(c.tint, c.onTint)
        ButtonLook.Outlined -> ButtonColors(Color.Transparent, c.ink, c.muted)
        ButtonLook.OnAccent ->
            if (enabled) ButtonColors(c.onAccent, c.accent) else ButtonColors(c.onAccent.copy(alpha = 0.5f), c.accent)
        ButtonLook.OnAccentOutlined -> ButtonColors(Color.Transparent, c.onAccent, c.onAccent)
        ButtonLook.OnViewfinder -> ButtonColors(Color.Transparent, ViewfinderColors.ink, ViewfinderColors.muted)
    }
}

private val ButtonShape = RoundedCornerShape(26.dp)

@Composable
fun NyxButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    look: ButtonLook = ButtonLook.Primary,
    enabled: Boolean = true,
    glyph: Glyph? = null,
) {
    val colors = look.colors(enabled)
    CompositionLocalProvider(LocalContentColor provides colors.text) {
        Row(
            modifier
                .heightIn(min = 52.dp)
                .clip(ButtonShape)
                .background(colors.fill)
                .border(1.dp, colors.border, ButtonShape)
                .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
                .padding(horizontal = 20.dp, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (glyph != null) GlyphIcon(glyph, 20.dp, colors.text)
            Text(text, style = NyxType.button, textAlign = TextAlign.Center)
        }
    }
}

/** A quiet action: text only, with the touch height of a button. */
@Composable
fun QuietButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    enabled: Boolean = true,
    color: Color = Nyx.colors.onTint,
    glyph: Glyph? = null,
) {
    val shown = if (enabled) color else Nyx.colors.muted
    CompositionLocalProvider(LocalContentColor provides shown) {
        Row(
            modifier
                .heightIn(min = 48.dp)
                .clip(RoundedCornerShape(12.dp))
                .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
                .padding(horizontal = 4.dp),
            horizontalArrangement = Arrangement.spacedBy(5.dp, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (glyph != null) GlyphIcon(glyph, 18.dp, shown)
            Text(text, style = NyxType.label, textAlign = TextAlign.Center)
        }
    }
}

@Composable
fun GlyphButton(glyph: Glyph, description: String, onClick: () -> Unit, modifier: Modifier = Modifier) {
    Box(
        modifier
            .size(48.dp)
            .clip(CircleShape)
            .clickable(role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) { GlyphIcon(glyph, 23.dp, Nyx.colors.ink) }
}
