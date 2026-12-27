package dev.nyx.android.design

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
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
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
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

    /** An action like any other, without a colour of its own. */
    Neutral,

    /** Takes something away: unpair, discard. */
    Danger,

    /** The second and last tap on something that cannot be undone. */
    Grave,

    /** Text only, in the size of a button. */
    Text,
}

enum class ButtonSize(internal val height: Dp, internal val radius: Dp) {
    /** In the bar over a workspace. */
    Small(48.dp, 24.dp),
    Regular(52.dp, 26.dp),

    /** The main button of a sheet, and an answer where there is little height. */
    Main(56.dp, 28.dp),

    /** The answer to an agent: Approve once, Deny. */
    Answer(60.dp, 30.dp),
}

private val ButtonSize.style: TextStyle
    get() = when (this) {
        ButtonSize.Small -> NyxType.buttonSmall
        ButtonSize.Regular -> NyxType.button
        ButtonSize.Main, ButtonSize.Answer -> NyxType.buttonLarge
    }

private class ButtonColors(val fill: Color, val text: Color, val border: Color = Color.Transparent)

@Composable
private fun ButtonLook.colors(enabled: Boolean): ButtonColors {
    val c = Nyx.colors
    if (!enabled && this != ButtonLook.OnAccent) {
        return ButtonColors(if (this == ButtonLook.Text) Color.Transparent else c.sunken, c.muted)
    }
    return when (this) {
        ButtonLook.Primary -> ButtonColors(c.accent, c.onAccent)
        ButtonLook.Tinted -> ButtonColors(c.tint, c.onTint)
        ButtonLook.Outlined -> ButtonColors(Color.Transparent, c.ink, c.muted)
        ButtonLook.OnAccent ->
            if (enabled) ButtonColors(c.onAccent, c.accent) else ButtonColors(c.onAccent.copy(alpha = 0.5f), c.accent)
        ButtonLook.OnAccentOutlined -> ButtonColors(Color.Transparent, c.onAccent, c.onAccent)
        ButtonLook.OnViewfinder -> ButtonColors(Color.Transparent, ViewfinderColors.ink, ViewfinderColors.muted)
        ButtonLook.Neutral -> ButtonColors(c.sunken, c.ink)
        ButtonLook.Danger -> ButtonColors(c.badSoft, c.bad)
        ButtonLook.Grave -> ButtonColors(c.bad, c.background)
        ButtonLook.Text -> ButtonColors(Color.Transparent, c.onTint)
    }
}

/** [inset] is the room beside the words, for a button that shares a narrow row. */
@Composable
fun NyxButton(
    text: String,
    onClick: () -> Unit,
    modifier: Modifier = Modifier,
    look: ButtonLook = ButtonLook.Primary,
    size: ButtonSize = ButtonSize.Regular,
    enabled: Boolean = true,
    glyph: Glyph? = null,
    inset: Dp = 20.dp,
) {
    val colors = look.colors(enabled)
    val shape = RoundedCornerShape(size.radius)
    CompositionLocalProvider(LocalContentColor provides colors.text) {
        Row(
            modifier
                .heightIn(min = size.height)
                .clip(shape)
                .background(colors.fill)
                .border(1.dp, colors.border, shape)
                .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
                .padding(horizontal = inset, vertical = 8.dp),
            horizontalArrangement = Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally),
            verticalAlignment = Alignment.CenterVertically,
        ) {
            if (glyph != null) GlyphIcon(glyph, 20.dp, colors.text)
            Text(text, style = size.style, textAlign = TextAlign.Center)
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
    disabledColor: Color = Nyx.colors.muted,
) {
    val shown = if (enabled) color else disabledColor
    CompositionLocalProvider(LocalContentColor provides shown) {
        Row(
            modifier
                .heightIn(min = 48.dp)
                .clip(KeyShape)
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
fun GlyphButton(glyph: Glyph, description: String, onClick: () -> Unit, modifier: Modifier = Modifier) =
    RoundButton(glyph, description, onClick, modifier)

/** Where a [LeadingButton] stands: how wide it is, and how far its sign is from its middle. */
enum class Leading(val width: Dp, val aside: Dp) { Alone(48.dp, 0.dp), First(40.dp, 4.dp), Second(40.dp, (-6).dp) }

/**
 * A button before the text of a [ReplyField]. Two of them are a pair to the eye, their signs 30 dp apart, so a sign stands
 * to one side of what can be tapped: that is as wide as a finger needs, and none lies over the other. The first sign is
 * as far from the edge of the field as the one that sends.
 */
@Composable
fun LeadingButton(glyph: Glyph, description: String, onClick: () -> Unit, modifier: Modifier = Modifier, place: Leading = Leading.Alone, enabled: Boolean = true) {
    Box(
        modifier
            .size(place.width, 48.dp)
            .clip(RoundedCornerShape(20.dp))
            .clickable(enabled = enabled, role = Role.Button, onClick = onClick)
            .semantics { contentDescription = description },
        contentAlignment = Alignment.Center,
    ) { GlyphIcon(glyph, 23.dp, Nyx.colors.muted, Modifier.offset(x = place.aside)) }
}

/** An icon to tap on, plain or on a round plate of colour [fill]. */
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
